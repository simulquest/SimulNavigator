//! Bloqueur de publicités natif, phases 0-1 : blocage réseau + cosmétique document-start.
//!
//! Décision par le moteur Brave `adblock` (épinglé, voir Cargo.toml), interception
//! WebView2 via `WebResourceRequested` : quand une requête est bloquée, on pose une
//! réponse synthétique (`SetResponse`) — WebView2 n'expose pas d'annulation de requête.
//! Listes EasyList/EasyPrivacy/Liste FR et listes uBlock officielles (dont
//! Quick fixes/Unbreak et uBO Lite pour Spotify) téléchargées en arrière-plan
//! (ETag + cache), moteur compilé hors thread UI puis basculé via un canal drainé
//! par un timer. Cosmétique document-start, masquage générique, procédural et
//! scriptlets (voir docs/adblock.md). Script vaft Twitch (MIT) téléchargé et
//! injecté document-start sur twitch.tv pour neutraliser les pubs SSAI.
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    rc::Rc,
    sync::mpsc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use adblock::{
    Engine,
    cosmetic_filter_cache::UrlSpecificResources,
    lists::{FilterSet, ParseOptions, RuleTypes},
    request::Request,
    resources::PermissionMask,
};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use serde::{Deserialize, Serialize};
use webview2_com::{
    AddScriptToExecuteOnDocumentCreatedCompletedHandler,
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_BALANCED, COREWEBVIEW2_WEB_RESOURCE_CONTEXT,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
        ICoreWebView2, ICoreWebView2_13, ICoreWebView2_22, ICoreWebView2Profile3,
    },
    WebResourceRequestedEventHandler, take_pwstr,
};
use windows::{
    Win32::UI::Shell::SHCreateMemStream,
    core::{HSTRING, Interface, PWSTR},
};
use wry::{WebView, WebViewExtWindows};

use crate::BrowserWindow;

/// Fichier du moteur sérialisé ; le numéro de version est celui du crate `adblock`
/// (format binaire incompatible entre versions du crate : invalider à chaque bump).
/// `v2` : invalidé au passage réseau-seul → réseau + cosmétique (phase 1).
/// `v3` : règles personnalisées éventuellement intégrées au moteur (phase 2).
/// `v4` : uBlock filters en permission « trusted » (scriptlets YouTube).
/// `v5` : Quick fixes/Unbreak de confiance par défaut + conditionnels uBO prétraités.
/// `v6` : ressources scriptlets Brave valides + globale `scriptletGlobals` injectée.
/// `v7` : uBO Lite (scriptlets Spotify) dans les listes par défaut.
const ENGINE_CACHE_FILE: &str = "engine-adblock-0.14.0-v7.dat";
const META_FILE: &str = "meta.json";
const MAX_LIST_BYTES: u64 = 16 * 1024 * 1024;
const USER_AGENT: &str = "SimulNavigator/0.1 (listes de filtrage)";

#[derive(Clone)]
struct ListDef {
    id: String,
    title: String,
    file: String,
    url: String,
}

/// Catalogue intégré : (id, titre, fichier cache, URL). Les listes personnalisées
/// (phase 2) sont ajoutées dynamiquement par `selected_lists`.
const CATALOG: &[(&str, &str, &str, &str)] = &[
    (
        "easylist",
        "EasyList",
        "easylist.txt",
        "https://easylist-downloads.adblockplus.org/easylist.txt",
    ),
    (
        "easyprivacy",
        "EasyPrivacy",
        "easyprivacy.txt",
        "https://easylist-downloads.adblockplus.org/easyprivacy.txt",
    ),
    (
        "liste_fr",
        "Liste FR",
        "liste_fr.txt",
        "https://easylist-downloads.adblockplus.org/liste_fr.txt",
    ),
    (
        "ubo_filters",
        "uBlock filters",
        "ubo-filters.txt",
        "https://ublockorigin.github.io/uAssets/filters/filters.txt",
    ),
    // Correctifs de compatibilité uBO (dont les règles YouTube actuelles).
    (
        "ubo_quick",
        "uBlock Quick fixes",
        "ubo-quick-fixes.txt",
        "https://ublockorigin.github.io/uAssets/filters/quick-fixes.txt",
    ),
    (
        "ubo_unbreak",
        "uBlock Unbreak",
        "ubo-unbreak.txt",
        "https://ublockorigin.github.io/uAssets/filters/unbreak.txt",
    ),
    // Règles et scriptlets Spotify du projet uBlock (liste uBO Lite).
    (
        "ubo_lite",
        "uBlock Lite",
        "ubo-lite.txt",
        "https://ublockorigin.github.io/uAssets/filters/ubol-filters.txt",
    ),
];

/// Ressources scriptlets/`$redirect` pré-générées du dépôt Brave `adblock-rust`
/// (même version que le crate, MPL-2.0), téléchargées à l'exécution comme les
/// listes (jamais embarquées dans le binaire). Sans ce fichier, toutes les règles
/// `+js(...)` (dont celles de YouTube) sont silencieusement inertes.
const RESOURCES_URL: &str =
    "https://raw.githubusercontent.com/brave/adblock-rust/v0.14.0/data/brave/brave-resources.json";
const RESOURCES_FILE: &str = "resources.json";
const MAX_RESOURCES_BYTES: u64 = 10 * 1024 * 1024;

/// Script vaft de TwitchAdSolutions (fork maintenu Helli24, MIT) : neutralise les
/// pubs Twitch insérées côté serveur (SSAI) en basculant sur un flux sans pub
/// pendant les coupures. Téléchargé à l'exécution comme les listes, jamais embarqué.
const TWITCH_SCRIPT_URL: &str =
    "https://raw.githubusercontent.com/Helli24/TwitchAdSolutions/master/vaft/vaft-ublock-origin.js";
const TWITCH_SCRIPT_FILE: &str = "twitch-vaft.js";
const MAX_TWITCH_SCRIPT_BYTES: u64 = 2 * 1024 * 1024;
const MIN_TWITCH_SCRIPT_BYTES: usize = 20_000;

/// Filet hors-ligne du tout premier lancement (avant le premier téléchargement réussi)
/// ou si toutes les listes sont injoignables sans cache : domaines publicitaires évidents.
const FALLBACK_LIST: &str = "\
! SimulNavigator — mini-liste intégrée de secours (réseau uniquement)\n\
||doubleclick.net^\n\
||google-analytics.com^\n\
||googlesyndication.com^\n\
||googleadservices.com^\n\
||amazon-adsystem.com^\n\
||adsrvr.org^\n\
||adnxs.com^\n\
||criteo.com^\n\
||outbrain.com^\n\
||taboola.com^\n\
||moatads.com^\n\
||pubmatic.com^\n\
||rubiconproject.com^\n\
||scorecardresearch.com^\n\
||quantserve.com^\n\
||smartadserver.com^\n\
||yieldmo.com^\n\
||cm.g.doubleclick.net^\n";

#[derive(Clone, Default)]
pub struct Config {
    pub enabled: bool,
    pub aggressive: bool,
    pub allowlist: Vec<String>,
    pub lists: Vec<String>,
    pub custom_lists: Vec<String>,
    pub custom_rules: Vec<String>,
}

const DEFAULT_LIST_IDS: &[&str] = &[
    "easylist",
    "easyprivacy",
    "liste_fr",
    "ubo_filters",
    "ubo_quick",
    "ubo_unbreak",
    "ubo_lite",
];

/// Listes uBlock officielles autorisées à injecter les scriptlets `trusted-*`
/// (permission bit 1 des ressources, comme le catalogue de confiance de Brave).
const TRUSTED_LIST_IDS: &[&str] = &["ubo_filters", "ubo_quick", "ubo_unbreak", "ubo_lite"];

fn is_trusted_list(id: &str) -> bool {
    TRUSTED_LIST_IDS.contains(&id)
}

impl Config {
    pub fn from_preferences(prefs: &crate::preferences::Preferences) -> Self {
        // Migration install existante : les préférences enregistrées avant
        // l'ajout des listes uBlock de confiance les reçoivent (scriptlets
        // YouTube, Spotify et règles associées).
        let mut lists = prefs.adblock_lists.clone();
        if !lists.is_empty() {
            for id in TRUSTED_LIST_IDS {
                if !lists.iter().any(|existing| existing == id) {
                    lists.push((*id).into());
                }
            }
        }
        Self {
            enabled: prefs.adblock_enabled,
            aggressive: prefs.adblock_aggressive,
            allowlist: prefs.adblock_allowlist.clone(),
            lists,
            custom_lists: prefs.adblock_custom_lists.clone(),
            custom_rules: prefs.adblock_custom_rules.clone(),
        }
    }
}

#[derive(Clone)]
struct ListStatus {
    title: String,
    rules: usize,
    updated_unix: u64,
}

#[derive(Clone, Default)]
struct StatusData {
    lists: Vec<ListStatus>,
    total_rules: usize,
    updated_unix: u64,
    warnings: Vec<String>,
    fallback: bool,
    resources_count: usize,
}

enum Msg {
    Ready {
        engine: Box<Engine>,
        status: StatusData,
    },
    Failed {
        status: StatusData,
    },
    Done,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct ListMeta {
    etag: Option<String>,
    last_modified: Option<String>,
    updated_unix: u64,
    rules: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Verdict {
    Block,
    Redirect { body: Vec<u8>, mime: String },
}

/// Mapping `COREWEBVIEW2_WEB_RESOURCE_CONTEXT` → type attendu par `adblock::Request`.
/// Le document principal est exclu avant (dans `decide`) : un `Document` restant est
/// une sous-frame, donc `subdocument`. Fetch (8) et EventSource (10) arrivent en fait
/// sous `XmlHttpRequest` (7) côté WebView2.
fn request_type(ctx: i32) -> &'static str {
    match ctx {
        1 => "subdocument",
        2 => "stylesheet",
        3 => "image",
        4 => "media",
        5 => "font",
        6 => "script",
        7 | 8 | 10 => "xmlhttprequest",
        11 => "websocket",
        14 => "ping",
        _ => "other",
    }
}

pub(crate) fn host_of(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_default()
}

fn is_youtube_host(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    host == "youtube.com"
        || host.ends_with(".youtube.com")
        || host == "youtube-nocookie.com"
        || host.ends_with(".youtube-nocookie.com")
}

fn is_twitch_host(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    host == "twitch.tv" || host.ends_with(".twitch.tv")
}

/// Retire l'en-tête de ressource uBO (`nom mime`) et valide le script vaft.
fn sanitize_twitch_script(text: &str) -> Option<String> {
    let body = match text.split_once('\n') {
        Some((first, rest)) if first.trim_start().starts_with("twitch-videoad.js") => rest,
        _ => text,
    };
    if body.len() < MIN_TWITCH_SCRIPT_BYTES
        || body.len() > MAX_TWITCH_SCRIPT_BYTES as usize
        || !body.contains("twitchAdSolutionsVersion")
        || !body.contains("twitch.tv")
    {
        return None;
    }
    Some(body.to_owned())
}

fn load_twitch_script(directory: &Path) -> Option<String> {
    let text = fs::read_to_string(directory.join(TWITCH_SCRIPT_FILE)).ok()?;
    sanitize_twitch_script(&text)
}

fn normalize_entry(entry: &str) -> String {
    let mut text = entry.trim().to_ascii_lowercase();
    if let Some(pos) = text.find("://") {
        text = text[pos + 3..].to_owned();
    }
    text = text.split('/').next().unwrap_or_default().to_owned();
    text = text
        .strip_prefix("*.")
        .or_else(|| text.strip_prefix('.'))
        .unwrap_or(&text)
        .to_owned();
    text.trim_end_matches('.').to_owned()
}

/// Un site est en allowlist si son hôte égale l'entrée ou est un de ses sous-domaines.
fn allowlisted(top_url: &str, entries: &[String]) -> bool {
    if entries.is_empty() {
        return false;
    }
    let host = host_of(top_url).to_ascii_lowercase();
    if host.is_empty() {
        return false;
    }
    entries.iter().any(|entry| {
        let entry = normalize_entry(entry);
        if entry.is_empty() {
            return false;
        }
        if host == entry {
            return true;
        }
        host.len() > entry.len()
            && host.ends_with(entry.as_str())
            && host.as_bytes()[host.len() - entry.len() - 1] == b'.'
    })
}

pub(crate) fn url_allowlisted(url: &str, entries: &[String]) -> bool {
    allowlisted(url, entries)
}

/// Bascule l'hôte (préfixe `www.` retiré) dans l'allowlist ; retourne `true` si le
/// site est désormais autorisé (bloqueur suspendu pour lui). Les entrées liées
/// (parenté/sous-domaine dans un sens ou l'autre) sont retirées ensemble.
pub(crate) fn toggle_allowlist(entries: &mut Vec<String>, host: &str) -> bool {
    let host = host.trim().to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host).to_owned();
    if host.is_empty() {
        return false;
    }
    let related = |entry: &String| {
        let entry = normalize_entry(entry);
        !entry.is_empty()
            && (entry == host
                || host.ends_with(&format!(".{entry}"))
                || entry.ends_with(&format!(".{host}")))
    };
    if entries.iter().any(&related) {
        entries.retain(|entry| !related(entry));
        false
    } else {
        entries.push(host);
        true
    }
}

/// Interpréteur procédural minimal (phase 2) : opérateurs `has-text`,
/// `matches-attr`, `matches-css`, `min-text-length`, `upward`, `xpath` appliqués
/// en chaîne à partir du sélecteur CSS initial ; actions hide/remove/style/
/// remove-attr/remove-class. Chaque filtre est isolé dans un try/catch.
const PROCEDURAL_JS: &str = r##"
function __saText(el){try{return el.innerText||el.textContent||'';}catch(e){return '';}}
function __saApplyAction(el,action){
  try{
    if(!action){el.style.setProperty('display','none','important');return;}
    var t=action.type||action;
    if(t==='remove'){if(el.parentNode)el.parentNode.removeChild(el);}
    else if(t==='style'){var st=String(action.arg||'');el.style.cssText=(el.style.cssText?el.style.cssText+';':'')+st;}
    else if(t==='remove-attr'){el.removeAttribute(String(action.arg).toLowerCase());}
    else if(t==='remove-class'){el.classList.remove(String(action.arg));}
  }catch(e){}
}
function __saEvalFilter(f){
  try{
    var ops=f.selector||[];if(!ops.length)return;
    var current=null;
    for(var oi=0;oi<ops.length;oi++){
      var op=ops[oi];var type=op.type;var arg=op.arg;
      if(type==='css-selector'){current=Array.prototype.slice.call(document.querySelectorAll(arg));}
      else if(!current){return;}
      else if(type==='has-text'){
        var needle=String(arg||'');
        current=current.filter(function(el){return __saText(el).indexOf(needle)!==-1;});
      }else if(type==='min-text-length'){
        var n=parseInt(arg,10)||0;
        current=current.filter(function(el){return __saText(el).trim().length>=n;});
      }else if(type==='matches-attr'){
        var ci=String(arg).indexOf(',');var nm=(ci<0?String(arg):String(arg).slice(0,ci)).trim();
        var val=ci<0?null:String(arg).slice(ci+1).trim();
        current=current.filter(function(el){var v=el.getAttribute(nm);return v!==null&&(val===null||v===val);});
      }else if(type==='matches-css'){
        var ci2=String(arg).indexOf(',');if(ci2<0)return;
        var prop=String(arg).slice(0,ci2).trim();var val2=String(arg).slice(ci2+1).trim();
        current=current.filter(function(el){try{return getComputedStyle(el).getPropertyValue(prop)===val2;}catch(e){return false;}});
      }else if(type==='upward'){
        var up=parseInt(arg,10)||1;var seen=[];var next=[];
        current.forEach(function(el){var nd=el;for(var k=0;k<up&&nd;k++)nd=nd.parentElement||nd.parentNode;if(nd&&nd.nodeType===1&&seen.indexOf(nd)===-1){seen.push(nd);next.push(nd);}});
        current=next;
      }else if(type==='xpath'){
        if(!document.evaluate)return;
        var snap=document.evaluate(String(arg),document,null,XPathResult.ORDERED_NODE_SNAPSHOT_TYPE,null);
        var nodes=[];for(var xi=0;xi<snap.snapshotLength;xi++){var xn=snap.snapshotItem(xi);if(xn&&xn.nodeType===1)nodes.push(xn);}
        current=nodes;
      }else if(type==='matches-path'||type==='matches-css-before'||type==='matches-css-after'){
        continue;
      }else{return;}
    }
    if(current)current.forEach(function(el){__saApplyAction(el,f.action);});
  }catch(e){}
}
function __saRunProcedural(){
  var acts=window.__simulAdblockProcedural||[];
  for(var i=0;i<acts.length;i++){try{__saEvalFilter(JSON.parse(acts[i]));}catch(e){}}
}
var __saProcTimer=0;
window.__saScheduleProcedural=function(){
  if(__saProcTimer)return;
  __saProcTimer=setTimeout(function(){__saProcTimer=0;__saRunProcedural();},150);
};
if(document.readyState==='loading'){document.addEventListener('DOMContentLoaded',function(){__saRunProcedural();});}
else{__saRunProcedural();}
"##;

/// Observateur de masquage générique (phase 2) : collecte classes/ids nouveaux
/// (lots dédupliqués, debounce 120 ms) et les envoie à l'hôte via `window.ipc`
/// (préfixe `SA1:`) ; l'hôte répond par une feuille de style injectée.
/// `__saReset` est rappelé par l'hôte quand un vrai moteur remplace le secours.
const GENERIC_OBSERVER_JS: &str = r##"
var __saCls={},__saIds={},__saPendC=[],__saPendI=[],__saSched=false;
function __saOffer(el){
  try{
    if(el.id&&el.id.indexOf('simul-adblock')!==0&&!__saIds[el.id]){__saIds[el.id]=1;__saPendI.push(el.id);}
    if(el.classList){for(var k=0;k<el.classList.length;k++){var c=el.classList[k];if(!__saCls[c]){__saCls[c]=1;__saPendC.push(c);}}}
  }catch(e){}
}
function __saCollect(node){
  try{
    if(!node||node.nodeType!==1)return;
    __saOffer(node);
    if(node.querySelectorAll){var list=node.querySelectorAll('[class],[id]');for(var i=0;i<list.length;i++)__saOffer(list[i]);}
  }catch(e){}
}
function __saFlush(retries){
  if(!window.ipc){if((retries||0)<20)setTimeout(function(){__saFlush((retries||0)+1);},500);return;}
  if(!__saPendC.length&&!__saPendI.length)return;
  var msg='SA1:'+JSON.stringify({c:__saPendC,i:__saPendI});
  __saPendC=[];__saPendI=[];
  try{window.ipc.postMessage(msg);}catch(e){}
}
function __saQueue(){if(!__saSched){__saSched=true;setTimeout(function(){__saSched=false;__saFlush(0);},120);}}
window.__saReset=function(){
  __saCls={};__saIds={};
  try{var init=document.querySelectorAll('[class],[id]');for(var j=0;j<init.length;j++)__saOffer(init[j]);}catch(e){}
  __saQueue();
};
new MutationObserver(function(muts){
  for(var m=0;m<muts.length;m++){
    var mu=muts[m];
    if(mu.type==='childList'){for(var a=0;a<mu.addedNodes.length;a++)__saCollect(mu.addedNodes[a]);}
    else if(mu.type==='attributes'){__saOffer(mu.target);}
  }
  __saQueue();
  if(window.__saScheduleProcedural)window.__saScheduleProcedural();
}).observe(document,{childList:true,subtree:true,attributes:true,attributeFilter:['class','id']});
try{var __saInit=document.querySelectorAll('[class],[id]');for(var __j=0;__j<__saInit.length;__j++)__saOffer(__saInit[__j]);__saQueue();}catch(e){}
"##;

/// Script document-start d'un hôte : CSS de masquage précoce, interpréteur
/// procédural, observateur générique (sauf `$generichide`), scriptlets éventuels
/// (`injected_script`, alimenté par les ressources, phase 2) et script spécifique
/// d'hôte (vaft Twitch pour les pubs SSAI).
fn document_start_script(
    host: &str,
    res: &UrlSpecificResources,
    extra_script: Option<&str>,
) -> String {
    let css: String = res
        .hide_selectors
        .iter()
        .map(|selector| format!("{selector}{{display:none!important}}\n"))
        .collect();
    fn encode<T: Serialize>(value: &T) -> String {
        serde_json::to_string(value).unwrap_or_else(|_| "null".into())
    }
    let procedural = if res.procedural_actions.is_empty() {
        String::new()
    } else {
        format!(
            "window.__simulAdblockProcedural={};{}",
            encode(&res.procedural_actions),
            PROCEDURAL_JS
        )
    };
    let generic = if res.generichide {
        ""
    } else {
        GENERIC_OBSERVER_JS
    };
    let extra = extra_script.unwrap_or_default();
    format!(
        "(function(){{if(location.hostname!=={}||window.__simulAdblock)return;\
Object.defineProperty(window,'__simulAdblock',{{value:1}});\
var css={};\
if(css){{var add=function(){{if(document.getElementById('simul-adblock-early-hide'))return;\
var s=document.createElement('style');s.id='simul-adblock-early-hide';s.textContent=css;\
(document.head||document.documentElement).appendChild(s);}};\
if(document.documentElement)add();\
else new MutationObserver(function(m,o){{if(document.documentElement){{o.disconnect();add();}}}}).observe(document,{{childList:true}});}}\
{}\
{}\
try{{\nvar scriptletGlobals={{}};\n{}\n{}\n}}catch(e){{}}}})();",
        encode(&host),
        encode(&css),
        procedural,
        generic,
        res.injected_script,
        extra,
    )
}

fn hash_script(script: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    script.hash(&mut hasher);
    hasher.finish()
}

struct DocEntry {
    owner: usize,
    host: String,
    hash: u64,
    generation: u64,
    id: Option<String>,
}

/// Sélecteur d'élément manuel (phase 2) : survol = cadre rouge, clic = envoi du
/// sélecteur CSS construit à l'hôte (`SA1P:`), Échap = annulation (`SA1X:`).
const PICKER_JS: &str = r##"
(function(){
if(window.__simulPicker)return;window.__simulPicker=true;
var prev=null,prevOutline='';
function esc(x){try{return window.CSS&&CSS.escape?CSS.escape(x):x;}catch(e){return x;}}
function outline(el,on){try{if(on){prevOutline=el.style.outline;el.style.outline='2px solid #e5534b';}else if(prev){prev.style.outline=prevOutline;}}catch(e){}}
function selOf(el){
  if(el.id&&/^[A-Za-z][\w-]*$/.test(el.id))return '#'+esc(el.id);
  var parts=[],n=el;
  while(n&&n.nodeType===1&&n.tagName!=='BODY'){
    var s=n.tagName.toLowerCase();
    if(n.id&&/^[A-Za-z][\w-]*$/.test(n.id)){parts.unshift('#'+esc(n.id));break;}
    var p=n.parentElement;
    if(p){
      var count=0,idx=0,seen=0;
      for(var k=0;k<p.children.length;k++){if(p.children[k].tagName===n.tagName){seen++;if(p.children[k]===n)idx=seen;count++;}}
      if(count>1)s+=':nth-of-type('+idx+')';
    }
    parts.unshift(s);n=n.parentElement;
  }
  return parts.join(' > ');
}
function cleanup(){try{if(prev)outline(prev,false);}catch(e){}document.removeEventListener('mouseover',over,true);document.removeEventListener('click',click,true);document.removeEventListener('keydown',key,true);window.__simulPicker=false;}
function over(e){if(prev&&prev!==e.target)outline(prev,false);prev=e.target;outline(prev,true);}
function key(e){if(e.key==='Escape'){cleanup();try{if(window.ipc)window.ipc.postMessage('SA1X:');}catch(err){}}}
function click(e){
  e.preventDefault();e.stopPropagation();
  var s='';try{s=selOf(e.target);}catch(err){}
  cleanup();
  try{if(window.ipc)window.ipc.postMessage('SA1P:'+JSON.stringify({selector:s,host:location.hostname}));}catch(err){}
}
document.addEventListener('mouseover',over,true);
document.addEventListener('click',click,true);
document.addEventListener('keydown',key,true);
})();
"##;

#[derive(Deserialize)]
struct GenericBatch {
    #[serde(default)]
    c: Vec<String>,
    #[serde(default)]
    i: Vec<String>,
}

fn valid_token(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= 80
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        && token != "simul-adblock-generic"
        && token != "simul-adblock-early-hide"
}

fn parse_generic_batch(rest: &str) -> Option<(Vec<String>, Vec<String>)> {
    if rest.len() > 16_384 {
        return None;
    }
    let batch: GenericBatch = serde_json::from_str(rest).ok()?;
    if batch.c.len() + batch.i.len() > 256 {
        return None;
    }
    Some((
        batch.c.into_iter().filter(|t| valid_token(t)).collect(),
        batch.i.into_iter().filter(|t| valid_token(t)).collect(),
    ))
}

/// Valide une règle cosmétique manuelle et la formate (`hôte##sélecteur`).
pub(crate) fn validate_cosmetic_rule(host: &str, selector: &str) -> Option<String> {
    let host = host.trim().to_ascii_lowercase();
    let selector = selector.trim();
    let host_ok = !host.is_empty()
        && host.len() <= 253
        && !host.starts_with('.')
        && !host.ends_with('.')
        && !host.contains("..")
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.');
    let selector_ok = !selector.is_empty()
        && selector.len() <= 500
        && !selector.contains(['\n', '\r'])
        && !selector.contains("##");
    if host_ok && selector_ok {
        Some(format!("{host}##{selector}"))
    } else {
        None
    }
}

pub(crate) enum IpcAction {
    None,
    Pick { host: String, selector: String },
    PickerCancel,
}

fn remove_doc_script(core: &ICoreWebView2, id: &Option<String>) {
    if let Some(id) = id {
        // SAFETY: contrôleur appartenant au thread UI, comme les autres appels COM.
        unsafe {
            let _ = core.RemoveScriptToExecuteOnDocumentCreated(&HSTRING::from(id.as_str()));
        }
    }
}

fn complete_doc_script_registration(
    weak: &std::rc::Weak<Adblock>,
    core: &ICoreWebView2,
    owner: usize,
    generation: u64,
    success: bool,
    id: String,
) {
    if success {
        match weak.upgrade() {
            Some(me) => {
                let mut entries = me.doc_scripts.borrow_mut();
                match entries
                    .iter_mut()
                    .find(|entry| entry.owner == owner && entry.generation == generation)
                {
                    Some(entry) => entry.id = Some(id),
                    None => remove_doc_script(core, &Some(id)),
                }
            }
            None => remove_doc_script(core, &Some(id)),
        }
    } else if let Some(me) = weak.upgrade() {
        me.doc_scripts
            .borrow_mut()
            .retain(|entry| !(entry.owner == owner && entry.generation == generation));
    }
}

/// Décode un `data:<mime>[;base64],<corps>` (ressource `$redirect` du moteur).
fn decode_data_url(url: &str) -> Option<(String, Vec<u8>)> {
    let rest = url.strip_prefix("data:")?;
    let (meta, body) = rest.split_once(',')?;
    let mime = meta.split(';').next().unwrap_or_default();
    let bytes = if meta.ends_with(";base64") {
        BASE64.decode(body).ok()?
    } else {
        body.as_bytes().to_vec()
    };
    Some((
        if mime.is_empty() {
            "text/plain".into()
        } else {
            mime.to_owned()
        },
        bytes,
    ))
}

fn source_info(url: &str) -> Option<(String, String)> {
    adblock::url_parser::parse_url(url)
        .map(|parsed| (parsed.hostname().to_owned(), parsed.domain().to_owned()))
}

/// Décision pure (testable sans COM) : `None` = laisser passer.
#[cfg(test)]
fn decide(
    engine: &Engine,
    aggressive: bool,
    top_url: &str,
    uri: &str,
    ctx: i32,
    method: &str,
) -> Option<Verdict> {
    let source = source_info(top_url);
    decide_preparsed(
        engine,
        aggressive,
        top_url,
        source.as_ref(),
        uri,
        ctx,
        method,
    )
}

/// Variante optimisée pour l'interception réseau : l'hôte et le domaine de la
/// page (résolution de suffixe public) sont calculés une fois par navigation au
/// lieu d'être re-parsés pour chaque ressource de la page.
fn decide_preparsed(
    engine: &Engine,
    aggressive: bool,
    top_url: &str,
    source: Option<&(String, String)>,
    uri: &str,
    ctx: i32,
    method: &str,
) -> Option<Verdict> {
    if !top_url.starts_with("http") || uri == top_url {
        return None; // jamais le document principal de la page courante
    }
    let parsed = adblock::url_parser::parse_url(uri)?;
    let (source_hostname, third_party) = match source {
        Some((hostname, domain)) => (hostname.as_str(), domain != parsed.domain()),
        None => ("", true),
    };
    let request = Request::new_preparsed(
        &parsed.url,
        parsed.hostname(),
        source_hostname,
        request_type(ctx),
        third_party,
        method,
    );
    let result = engine.check_network_request(&request);
    if !result.should_block() {
        return None;
    }
    // Mode Standard (défaut, modèle Brave) : en first-party, ne bloquer que les
    // règles `important` ; le mode Renforcé bloque tout ce que les listes désignent.
    if !aggressive && !third_party && !result.important {
        return None;
    }
    if let Some(redirect) = &result.redirect
        && let Some((mime, body)) = decode_data_url(redirect)
    {
        return Some(Verdict::Redirect { body, mime });
    }
    Some(Verdict::Block)
}

/// Une navigation de document vers `url` est-elle désignée par les listes
/// (règles `$document`/domaine, même grille tiers/important que `decide`) ?
fn document_rule_blocked(engine: &Engine, aggressive: bool, source_url: &str, url: &str) -> bool {
    let Ok(request) = Request::new(url, source_url, "document", "get") else {
        return false;
    };
    let third_party = request.is_third_party;
    let result = engine.check_network_request(&request);
    result.should_block() && (result.important || third_party || aggressive)
}

/// Chaîne de redirections par script : au-delà de 6 sauts en 5 s, on coupe court
/// (les sites de streaming enchaînent les pages pub avant le contenu).
fn velocity_blocked(count: u32, elapsed: Duration) -> bool {
    count >= 6 && elapsed <= Duration::from_secs(5)
}

fn count_filter_lines(text: &str) -> usize {
    text.lines()
        .filter(|line| {
            let line = line.trim();
            !line.is_empty() && !line.starts_with('!') && !line.starts_with('[')
        })
        .count()
}

/// Environnement uBO pour WebView2 desktop (Chromium, sans filtrage HTML ni MV3).
/// Une variable inconnue est considérée fausse : on ne veut pas activer une branche
/// spécifique à un autre moteur ou une capacité que le crate `adblock` n'offre pas.
fn ubo_env_flag(name: &str) -> bool {
    matches!(name, "env_chromium" | "env_windows")
}

struct UboConditionParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl UboConditionParser<'_> {
    fn skip_spaces(&mut self) {
        while self
            .bytes
            .get(self.pos)
            .is_some_and(|b| b.is_ascii_whitespace())
        {
            self.pos += 1;
        }
    }

    fn parse_or(&mut self) -> Option<bool> {
        let mut value = self.parse_and()?;
        loop {
            self.skip_spaces();
            if self.bytes[self.pos..].starts_with(b"||") {
                self.pos += 2;
                let right = self.parse_and()?;
                value = value || right;
            } else {
                break;
            }
        }
        Some(value)
    }

    fn parse_and(&mut self) -> Option<bool> {
        let mut value = self.parse_unary()?;
        loop {
            self.skip_spaces();
            if self.bytes[self.pos..].starts_with(b"&&") {
                self.pos += 2;
                let right = self.parse_unary()?;
                value = value && right;
            } else {
                break;
            }
        }
        Some(value)
    }

    fn parse_unary(&mut self) -> Option<bool> {
        self.skip_spaces();
        match self.bytes.get(self.pos)? {
            b'!' => {
                self.pos += 1;
                self.parse_unary().map(|value| !value)
            }
            b'(' => {
                self.pos += 1;
                let value = self.parse_or()?;
                self.skip_spaces();
                if self.bytes.get(self.pos) != Some(&b')') {
                    return None;
                }
                self.pos += 1;
                Some(value)
            }
            byte if byte.is_ascii_alphanumeric() || *byte == b'_' => {
                let start = self.pos;
                while self
                    .bytes
                    .get(self.pos)
                    .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
                {
                    self.pos += 1;
                }
                let name = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
                Some(ubo_env_flag(name))
            }
            _ => None,
        }
    }
}

fn eval_ubo_condition(expression: &str) -> bool {
    let mut parser = UboConditionParser {
        bytes: expression.as_bytes(),
        pos: 0,
    };
    let value = parser.parse_or().unwrap_or(false);
    parser.skip_spaces();
    value && parser.pos == parser.bytes.len()
}

/// Le crate `adblock` ne préprocesse pas les directives `!#if/!#else/!#endif`
/// des listes uBO : sans ce filtre, les branches Firefox/MV3/Mobile ou de
/// filtrage HTML (que le crate ignore) sont analysées comme des règles normales.
/// On ne conserve que la branche correspondant à WebView2 desktop.
fn preprocess_filter_list(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut stack: Vec<(bool, bool)> = Vec::new();
    let mut valid = true;
    for raw in text.lines() {
        let trimmed = raw.trim();
        if let Some(rest) = trimmed.strip_prefix("!#if")
            && (rest.is_empty() || rest.starts_with(char::is_whitespace))
        {
            let parent = stack.last().map(|&(p, c)| p && c).unwrap_or(true);
            stack.push((parent, eval_ubo_condition(rest.trim())));
            continue;
        }
        if trimmed == "!#else" {
            if let Some(last) = stack.last_mut() {
                last.1 = !last.1;
            } else {
                valid = false;
            }
            continue;
        }
        if trimmed == "!#endif" {
            if stack.pop().is_none() {
                valid = false;
            }
            continue;
        }
        if stack.last().map(|&(p, c)| p && c).unwrap_or(true) {
            out.push_str(raw);
            out.push('\n');
        }
    }
    if !valid || !stack.is_empty() {
        return text.to_owned();
    }
    out
}

fn format_rules(count: usize) -> String {
    let digits = count.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(' ');
        }
        grouped.push(ch);
    }
    grouped
}

fn format_date(unix_secs: u64) -> String {
    chrono::DateTime::from_timestamp(unix_secs as i64, 0)
        .map(|dt| dt.format("%d/%m/%Y").to_string())
        .unwrap_or_default()
}

/// Une adresse de liste personnalisée n'est acceptée qu'en HTTPS (les listes sont
/// du code exécuté dans les pages : jamais en clair, sauf loopback de test).
pub(crate) fn valid_list_url(url: &str) -> bool {
    let url = url.trim();
    if url.len() < 8 || url.len() > 500 || url.chars().any(char::is_whitespace) {
        return false;
    }
    let host = host_of(url).to_ascii_lowercase();
    if host.is_empty() {
        return false;
    }
    if url.starts_with("https://") {
        return true;
    }
    url.starts_with("http://")
        && (host == "localhost"
            || host == "127.0.0.1"
            || host == "::1"
            || host.ends_with(".localhost"))
}

fn selected_lists(ids: &[String], custom_urls: &[String]) -> Vec<ListDef> {
    use std::hash::{Hash, Hasher};
    let mut out: Vec<ListDef> = Vec::new();
    let wanted: &[String] = if ids.is_empty() {
        // Préférences jamais enregistrées : catalogue par défaut complet.
        return selected_lists(
            &DEFAULT_LIST_IDS
                .iter()
                .map(|id| (*id).to_owned())
                .collect::<Vec<_>>(),
            custom_urls,
        );
    } else {
        ids
    };
    for &(id, title, file, url) in CATALOG {
        if wanted.iter().any(|w| w == id) {
            out.push(ListDef {
                id: id.into(),
                title: title.into(),
                file: file.into(),
                url: url.into(),
            });
        }
    }
    for url in custom_urls {
        let url = url.trim().to_owned();
        if !valid_list_url(&url) {
            continue;
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        url.hash(&mut hasher);
        let id = format!("custom_{:x}", hasher.finish());
        if out.iter().any(|def| def.id == id || def.url == url) {
            continue;
        }
        let title = {
            let host = host_of(&url);
            if host.is_empty() {
                "Liste personnalisée".into()
            } else {
                host
            }
        };
        out.push(ListDef {
            file: format!("{id}.txt"),
            id,
            title,
            url,
        });
    }
    out
}

fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temporary = path.with_extension(format!("{}.{}.tmp", std::process::id(), nonce));
    let result = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn load_meta(path: &Path) -> HashMap<String, ListMeta> {
    let Ok(file) = fs::File::open(path) else {
        return HashMap::new();
    };
    let mut data = Vec::new();
    if file.take(1024 * 1024 + 1).read_to_end(&mut data).is_err() || data.len() > 1024 * 1024 {
        return HashMap::new();
    }
    serde_json::from_slice(&data).unwrap_or_default()
}

/// Journal de diagnostic (bind, listes, moteur, blocages échantillonnés) dans le
/// dossier de données : `adblock/adblock.log`, indispensable sur la machine cible
/// où l'application n'a pas de console en release.
fn write_log(directory: &Path, message: &str) {
    use std::io::BufWriter;
    use std::sync::{Mutex, OnceLock};
    // Handle tamponné conservé ouvert : ouvrir/fermer le journal pour chaque
    // requête bloquée coûtait plusieurs appels système sur le thread UI.
    static LOG: OnceLock<Mutex<Option<(PathBuf, BufWriter<fs::File>, u32)>>> = OnceLock::new();
    let Ok(mut guard) = LOG.get_or_init(|| Mutex::new(None)).lock() else {
        return;
    };
    let path = directory.join("adblock.log");
    if guard
        .as_ref()
        .is_none_or(|(open_path, _, _)| open_path != &path)
    {
        if fs::create_dir_all(directory).is_err() {
            return;
        }
        match fs::OpenOptions::new().create(true).append(true).open(&path) {
            Ok(file) => *guard = Some((path, BufWriter::new(file), 0)),
            Err(_) => return,
        }
    }
    if let Some((_, file, pending)) = guard.as_mut() {
        let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        let _ = writeln!(file, "[{stamp}] {message}");
        *pending += 1;
        if *pending >= 32 {
            let _ = file.flush();
            *pending = 0;
        }
    }
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

fn status_from_meta(
    defs: &[ListDef],
    meta: &HashMap<String, ListMeta>,
    warnings: Vec<String>,
    fallback: bool,
    resources_count: usize,
    custom_count: usize,
) -> StatusData {
    let lists: Vec<ListStatus> = defs
        .iter()
        .filter_map(|def| {
            meta.get(&def.id).map(|m| ListStatus {
                title: def.title.clone(),
                rules: m.rules,
                updated_unix: m.updated_unix,
            })
        })
        .collect();
    StatusData {
        total_rules: lists.iter().map(|l| l.rules).sum::<usize>() + custom_count,
        updated_unix: lists.iter().map(|l| l.updated_unix).max().unwrap_or(0),
        lists,
        warnings,
        fallback,
        resources_count,
    }
}

fn load_resources(directory: &Path) -> Vec<adblock::resources::Resource> {
    fs::read_to_string(directory.join(RESOURCES_FILE))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn load_cached_engine(
    directory: &Path,
    defs: &[ListDef],
    custom_count: usize,
) -> Option<(Box<Engine>, StatusData)> {
    let bytes = fs::read(directory.join(ENGINE_CACHE_FILE)).ok()?;
    let mut engine = Engine::default();
    engine.deserialize(&bytes).ok()?;
    let resources = load_resources(directory);
    let resources_count = resources.len();
    if resources_count > 0 {
        engine.use_resources(resources);
    }
    let meta = load_meta(&directory.join(META_FILE));
    let status = status_from_meta(
        defs,
        &meta,
        Vec::new(),
        false,
        resources_count,
        custom_count,
    );
    Some((Box::new(engine), status))
}

/// Travail du thread de fond : cache rapide (.dat) d'abord, puis revalidation réseau
/// (ETag), reconstruction seulement si une liste a changé. Les résultats partent par
/// le canal et sont basculés sur le thread UI par `drain_messages`.
fn run_load(
    directory: PathBuf,
    defs: Vec<ListDef>,
    custom_rules: Vec<String>,
    force: bool,
    cached_preloaded: bool,
    sender: mpsc::Sender<Msg>,
) {
    let custom_count = custom_rules.len();
    let meta_path = directory.join(META_FILE);
    let mut meta = load_meta(&meta_path);
    let mut warnings: Vec<String> = Vec::new();
    if let Err(error) = fs::create_dir_all(&directory) {
        let _ = sender.send(Msg::Failed {
            status: StatusData {
                warnings: vec![format!("Dossier des listes impossible : {error}")],
                ..Default::default()
            },
        });
        let _ = sender.send(Msg::Done);
        return;
    }

    // Chemin rapide : moteur sérialisé de la session précédente.
    let dat_path = directory.join(ENGINE_CACHE_FILE);
    let mut sent_cached = false;
    if !force {
        if cached_preloaded {
            // Le thread UI a déjà désérialisé ce cache avant la première navigation.
            sent_cached = true;
        } else if let Some((engine, status)) = load_cached_engine(&directory, &defs, custom_count) {
            sent_cached = true;
            write_log(&directory, "cache .dat chargé (moteur prêt immédiatement)");
            if sender.send(Msg::Ready { engine, status }).is_err() {
                return;
            }
        }
    }

    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(60))
        .connect_timeout(Duration::from_secs(10))
        .user_agent(USER_AGENT)
        .build();
    let client = match client {
        Ok(client) => client,
        Err(error) => {
            warnings.push(format!("Client réseau indisponible : {error}"));
            reqwest::blocking::Client::new()
        }
    };

    let mut changed = false;
    for def in &defs {
        let cached = directory.join(&def.file);
        let mut request = client.get(&def.url);
        if !force && let Some(m) = meta.get(&def.id) {
            if let Some(etag) = &m.etag
                && let Ok(value) = reqwest::header::HeaderValue::from_str(etag)
            {
                request = request.header(reqwest::header::IF_NONE_MATCH, value);
            }
            if let Some(last_modified) = &m.last_modified
                && let Ok(value) = reqwest::header::HeaderValue::from_str(last_modified)
            {
                request = request.header(reqwest::header::IF_MODIFIED_SINCE, value);
            }
        }
        match request.send() {
            Ok(response) if response.status() == reqwest::StatusCode::NOT_MODIFIED => {
                write_log(&directory, &format!("{} : 304 (cache conservé)", def.title));
            }
            Ok(response) if response.status().is_success() => {
                let headers = response.headers().clone();
                let mut body = Vec::new();
                let mut limited = response.take(MAX_LIST_BYTES + 1);
                match limited.read_to_end(&mut body) {
                    Ok(_) if body.len() as u64 <= MAX_LIST_BYTES => {
                        let text = String::from_utf8_lossy(&body).into_owned();
                        let rules = count_filter_lines(&text);
                        if rules >= 100 {
                            match atomic_write(&cached, &body) {
                                Ok(()) => {
                                    changed = true;
                                    write_log(
                                        &directory,
                                        &format!("{} : téléchargé ({rules} règles)", def.title),
                                    );
                                    let previous = meta.get(&def.id).cloned().unwrap_or_default();
                                    meta.insert(
                                        def.id.clone(),
                                        ListMeta {
                                            etag: headers
                                                .get(reqwest::header::ETAG)
                                                .and_then(|v| v.to_str().ok())
                                                .map(str::to_owned)
                                                .or(previous.etag),
                                            last_modified: headers
                                                .get(reqwest::header::LAST_MODIFIED)
                                                .and_then(|v| v.to_str().ok())
                                                .map(str::to_owned)
                                                .or(previous.last_modified),
                                            updated_unix: now_unix(),
                                            rules,
                                        },
                                    );
                                }
                                Err(error) => warnings
                                    .push(format!("{} non enregistrée : {error}", def.title)),
                            }
                        } else {
                            warnings.push(format!(
                                "{} ignorée (contenu invalide, {} règles)",
                                def.title, rules
                            ));
                        }
                    }
                    Ok(_) => warnings.push(format!("{} ignorée (trop volumineuse)", def.title)),
                    Err(error) => {
                        warnings.push(format!("{} illisible : {error}", def.title));
                    }
                }
            }
            Ok(response) => {
                warnings.push(format!(
                    "{} : réponse HTTP {} (cache conservé)",
                    def.title,
                    response.status()
                ));
            }
            Err(error) => {
                if !cached.exists() {
                    warnings.push(format!("{} injoignable : {error}", def.title));
                }
            }
        }
    }

    // Ressources scriptlets/$redirect (même cache ETag que les listes, clé "resources").
    {
        let cached = directory.join(RESOURCES_FILE);
        let mut request = client.get(RESOURCES_URL);
        if !force && let Some(m) = meta.get("resources") {
            if let Some(etag) = &m.etag
                && let Ok(value) = reqwest::header::HeaderValue::from_str(etag)
            {
                request = request.header(reqwest::header::IF_NONE_MATCH, value);
            }
            if let Some(last_modified) = &m.last_modified
                && let Ok(value) = reqwest::header::HeaderValue::from_str(last_modified)
            {
                request = request.header(reqwest::header::IF_MODIFIED_SINCE, value);
            }
        }
        match request.send() {
            Ok(response) if response.status() == reqwest::StatusCode::NOT_MODIFIED => {
                write_log(&directory, "ressources : 304 (cache conservé)");
            }
            Ok(response) if response.status().is_success() => {
                let headers = response.headers().clone();
                let mut body = Vec::new();
                let mut limited = response.take(MAX_RESOURCES_BYTES + 1);
                match limited.read_to_end(&mut body) {
                    Ok(_) if body.len() as u64 <= MAX_RESOURCES_BYTES => {
                        let parsed =
                            serde_json::from_slice::<Vec<adblock::resources::Resource>>(&body)
                                .unwrap_or_default();
                        if !parsed.is_empty() {
                            match atomic_write(&cached, &body) {
                                Ok(()) => {
                                    changed = true;
                                    write_log(
                                        &directory,
                                        &format!(
                                            "ressources : téléchargées ({} entrées)",
                                            parsed.len()
                                        ),
                                    );
                                    let previous =
                                        meta.get("resources").cloned().unwrap_or_default();
                                    meta.insert(
                                        "resources".into(),
                                        ListMeta {
                                            etag: headers
                                                .get(reqwest::header::ETAG)
                                                .and_then(|v| v.to_str().ok())
                                                .map(str::to_owned)
                                                .or(previous.etag),
                                            last_modified: headers
                                                .get(reqwest::header::LAST_MODIFIED)
                                                .and_then(|v| v.to_str().ok())
                                                .map(str::to_owned)
                                                .or(previous.last_modified),
                                            updated_unix: now_unix(),
                                            rules: parsed.len(),
                                        },
                                    );
                                }
                                Err(error) => {
                                    warnings.push(format!("ressources non enregistrées : {error}"))
                                }
                            }
                        } else {
                            warnings.push("ressources ignorées (contenu invalide)".into());
                        }
                    }
                    Ok(_) => warnings.push("ressources ignorées (trop volumineuses)".into()),
                    Err(error) => warnings.push(format!("ressources illisibles : {error}")),
                }
            }
            Ok(response) => {
                warnings.push(format!(
                    "ressources : réponse HTTP {} (cache conservé)",
                    response.status()
                ));
            }
            Err(error) => {
                if !cached.exists() {
                    warnings.push(format!("ressources injoignables : {error}"));
                }
            }
        }
    }

    // Script vaft Twitch (même cache conditionnel que les listes, clé "twitch_script").
    {
        let cached = directory.join(TWITCH_SCRIPT_FILE);
        let mut request = client.get(TWITCH_SCRIPT_URL);
        if !force && let Some(m) = meta.get("twitch_script") {
            if let Some(etag) = &m.etag
                && let Ok(value) = reqwest::header::HeaderValue::from_str(etag)
            {
                request = request.header(reqwest::header::IF_NONE_MATCH, value);
            }
            if let Some(last_modified) = &m.last_modified
                && let Ok(value) = reqwest::header::HeaderValue::from_str(last_modified)
            {
                request = request.header(reqwest::header::IF_MODIFIED_SINCE, value);
            }
        }
        match request.send() {
            Ok(response) if response.status() == reqwest::StatusCode::NOT_MODIFIED => {
                write_log(&directory, "script Twitch : 304 (cache conservé)");
            }
            Ok(response) if response.status().is_success() => {
                let headers = response.headers().clone();
                let mut body = Vec::new();
                let mut limited = response.take(MAX_TWITCH_SCRIPT_BYTES + 1);
                match limited.read_to_end(&mut body) {
                    Ok(_) if body.len() as u64 <= MAX_TWITCH_SCRIPT_BYTES => {
                        let text = String::from_utf8_lossy(&body);
                        match sanitize_twitch_script(&text) {
                            Some(script) => match atomic_write(&cached, script.as_bytes()) {
                                Ok(()) => {
                                    changed = true;
                                    write_log(
                                        &directory,
                                        &format!(
                                            "script Twitch : téléchargé ({} octets)",
                                            script.len()
                                        ),
                                    );
                                    let previous =
                                        meta.get("twitch_script").cloned().unwrap_or_default();
                                    meta.insert(
                                        "twitch_script".into(),
                                        ListMeta {
                                            etag: headers
                                                .get(reqwest::header::ETAG)
                                                .and_then(|v| v.to_str().ok())
                                                .map(str::to_owned)
                                                .or(previous.etag),
                                            last_modified: headers
                                                .get(reqwest::header::LAST_MODIFIED)
                                                .and_then(|v| v.to_str().ok())
                                                .map(str::to_owned)
                                                .or(previous.last_modified),
                                            updated_unix: now_unix(),
                                            rules: script.len(),
                                        },
                                    );
                                }
                                Err(error) => {
                                    warnings.push(format!("script Twitch non enregistré : {error}"))
                                }
                            },
                            None => warnings.push(
                                "script Twitch ignoré (contenu invalide ou version inattendue)"
                                    .into(),
                            ),
                        }
                    }
                    Ok(_) => warnings.push("script Twitch ignoré (trop volumineux)".into()),
                    Err(error) => warnings.push(format!("script Twitch illisible : {error}")),
                }
            }
            Ok(response) => warnings.push(format!(
                "script Twitch : réponse HTTP {} (cache conservé)",
                response.status()
            )),
            Err(error) => {
                if !cached.exists() {
                    warnings.push(format!("script Twitch injoignable : {error}"));
                }
            }
        }
    }

    if changed && let Ok(bytes) = serde_json::to_vec_pretty(&meta) {
        let _ = atomic_write(&meta_path, &bytes);
    }

    if !changed && sent_cached {
        let _ = sender.send(Msg::Done);
        return;
    }

    // Reconstruction depuis les caches (ou le téléchargement qui vient d'avoir lieu).
    // Phase 1 : réseau + cosmétique (`All`) ; l'ancien cache `.dat` v1 est invalidé
    // par le nom de fichier (voir ENGINE_CACHE_FILE).
    let mut filter_set = FilterSet::new(false);
    let parse_options = ParseOptions {
        rule_types: RuleTypes::All,
        ..ParseOptions::default()
    };
    let mut loaded = 0usize;
    let mut rules_total = 0usize;
    for def in &defs {
        if let Ok(text) = fs::read_to_string(directory.join(&def.file)) {
            let text = preprocess_filter_list(&text);
            rules_total += count_filter_lines(&text);
            // Les listes uBlock officielles contiennent les scriptlets `trusted-*`
            // (anti-pubs YouTube notamment) : elles sont parsées avec la permission
            // « trusted » (bit 1), comme le catalogue de confiance de Brave.
            let options = if is_trusted_list(&def.id) {
                ParseOptions {
                    rule_types: RuleTypes::All,
                    permissions: PermissionMask::from_bits(1),
                    ..ParseOptions::default()
                }
            } else {
                parse_options
            };
            filter_set.add_filter_list(text, options);
            loaded += 1;
        }
    }
    if !custom_rules.is_empty() {
        let text = custom_rules.join("\n");
        rules_total += count_filter_lines(&text);
        filter_set.add_filter_list(text, parse_options);
    }
    for warning in &warnings {
        write_log(&directory, &format!("liste : {warning}"));
    }
    let fallback = loaded == 0 && custom_rules.is_empty();
    write_log(
        &directory,
        &format!(
            "moteur reconstruit : {} liste(s) chargée(s), {rules_total} règles, secours={fallback}",
            loaded
        ),
    );
    if fallback {
        rules_total = count_filter_lines(FALLBACK_LIST);
        filter_set.add_filter_list(FALLBACK_LIST.to_owned(), parse_options);
    }
    let mut engine = Engine::new_with_filter_set(filter_set);
    let resources = load_resources(&directory);
    let resources_count = resources.len();
    if resources_count > 0 {
        engine.use_resources(resources);
        write_log(
            &directory,
            &format!("ressources scriptlets appliquées : {resources_count} entrées"),
        );
    }
    if !fallback {
        let _ = atomic_write(&dat_path, &engine.serialize());
    }
    let status = if fallback {
        StatusData {
            lists: Vec::new(),
            total_rules: rules_total,
            updated_unix: 0,
            warnings,
            fallback: true,
            resources_count,
        }
    } else {
        status_from_meta(&defs, &meta, warnings, false, resources_count, custom_count)
    };
    let _ = sender.send(Msg::Ready {
        engine: Box::new(engine),
        status,
    });
    let _ = sender.send(Msg::Done);
}

pub struct Adblock {
    weak_self: std::rc::Weak<Adblock>,
    directory: PathBuf,
    config: RefCell<Config>,
    engine: RefCell<Option<Box<Engine>>>,
    status: RefCell<Option<StatusData>>,
    status_text_cache: RefCell<Option<String>>,
    top_urls: RefCell<std::collections::HashMap<usize, Rc<String>>>,
    source_info: RefCell<std::collections::HashMap<usize, Rc<(String, String)>>>,
    allowlisted_owners: RefCell<std::collections::HashMap<usize, bool>>,
    cosmetic_cache: RefCell<Option<CosmeticCache>>,
    blocked_by_owner: RefCell<std::collections::HashMap<usize, u32>>,
    seen: Cell<u64>,
    loading: Cell<bool>,
    running: Cell<bool>,
    sender: mpsc::Sender<Msg>,
    receiver: RefCell<mpsc::Receiver<Msg>>,
    poll_timer: slint::Timer,
    notify_timer: slint::Timer,
    ui: RefCell<Option<slint::Weak<BrowserWindow>>>,
    doc_scripts: RefCell<Vec<DocEntry>>,
    doc_generation: Cell<u64>,
    seen_classes: RefCell<std::collections::HashMap<usize, std::collections::HashSet<String>>>,
    seen_ids: RefCell<std::collections::HashMap<usize, std::collections::HashSet<String>>>,
    generic_exceptions:
        RefCell<std::collections::HashMap<usize, std::collections::HashSet<String>>>,
    generic_active: RefCell<std::collections::HashMap<usize, bool>>,
    fallback_engine: Cell<bool>,
    webviews: RefCell<std::collections::HashMap<usize, Rc<WebView>>>,
    picker_owner: Cell<Option<usize>>,
    script_nav: RefCell<std::collections::HashMap<usize, (Instant, u32)>>,
    twitch_script: RefCell<Option<String>>,
}

struct CosmeticCache {
    owner: usize,
    url: String,
    script: Option<String>,
    exceptions: std::collections::HashSet<String>,
    generic_active: bool,
}

impl Adblock {
    pub fn new(directory: PathBuf, config: Config) -> Rc<Self> {
        let (sender, receiver) = mpsc::channel();
        Rc::new_cyclic(|weak| Adblock {
            weak_self: weak.clone(),
            directory,
            config: RefCell::new(config),
            engine: RefCell::new(None),
            status: RefCell::new(None),
            status_text_cache: RefCell::new(None),
            top_urls: RefCell::new(std::collections::HashMap::new()),
            source_info: RefCell::new(std::collections::HashMap::new()),
            allowlisted_owners: RefCell::new(std::collections::HashMap::new()),
            cosmetic_cache: RefCell::new(None),
            blocked_by_owner: RefCell::new(std::collections::HashMap::new()),
            seen: Cell::new(0),
            loading: Cell::new(false),
            running: Cell::new(false),
            sender,
            receiver: RefCell::new(receiver),
            poll_timer: slint::Timer::default(),
            notify_timer: slint::Timer::default(),
            ui: RefCell::new(None),
            doc_scripts: RefCell::new(Vec::new()),
            doc_generation: Cell::new(0),
            seen_classes: RefCell::new(std::collections::HashMap::new()),
            seen_ids: RefCell::new(std::collections::HashMap::new()),
            generic_exceptions: RefCell::new(std::collections::HashMap::new()),
            generic_active: RefCell::new(std::collections::HashMap::new()),
            fallback_engine: Cell::new(false),
            webviews: RefCell::new(std::collections::HashMap::new()),
            picker_owner: Cell::new(None),
            script_nav: RefCell::default(),
            twitch_script: RefCell::new(None),
        })
    }

    pub fn start(self: &Rc<Self>) {
        self.start_worker(false);
    }

    pub fn owner_of(content: &WebView) -> usize {
        // L'identité stable est le pointeur du contrôleur COM de cette WebView.
        content.controller().as_raw() as usize
    }

    fn top_url_rc(&self, owner: usize) -> Option<Rc<String>> {
        self.top_urls.borrow().get(&owner).cloned()
    }

    fn top_url_for(&self, owner: usize) -> String {
        self.top_url_rc(owner)
            .map(|url| url.as_str().to_owned())
            .unwrap_or_default()
    }

    pub fn forget_webview(&self, content: &WebView) {
        let owner = Self::owner_of(content);
        let retired: Vec<Option<String>> = {
            let mut entries = self.doc_scripts.borrow_mut();
            let mut removed = Vec::new();
            let mut remaining = Vec::new();
            for entry in entries.drain(..) {
                if entry.owner == owner {
                    removed.push(entry.id);
                } else {
                    remaining.push(entry);
                }
            }
            *entries = remaining;
            removed
        };
        if let Ok(core) = unsafe { content.controller().CoreWebView2() } {
            for id in &retired {
                remove_doc_script(&core, id);
            }
        }
        self.top_urls.borrow_mut().remove(&owner);
        self.source_info.borrow_mut().remove(&owner);
        self.allowlisted_owners.borrow_mut().remove(&owner);
        if self
            .cosmetic_cache
            .borrow()
            .as_ref()
            .is_some_and(|entry| entry.owner == owner)
        {
            *self.cosmetic_cache.borrow_mut() = None;
        }
        self.blocked_by_owner.borrow_mut().remove(&owner);
        self.seen_classes.borrow_mut().remove(&owner);
        self.seen_ids.borrow_mut().remove(&owner);
        self.generic_exceptions.borrow_mut().remove(&owner);
        self.generic_active.borrow_mut().remove(&owner);
        self.script_nav.borrow_mut().remove(&owner);
        if self.picker_owner.get() == Some(owner) {
            self.picker_owner.set(None);
        }
        self.webviews.borrow_mut().remove(&owner);
    }

    pub fn refresh(self: &Rc<Self>) {
        self.start_worker(true);
    }

    fn log_line(&self, message: String) {
        write_log(&self.directory, &message);
    }

    fn start_worker(self: &Rc<Self>, force: bool) {
        if self.running.get() {
            return;
        }
        // Rotation simple du journal (1 Mo) au démarrage d'un chargement.
        let log_path = self.directory.join("adblock.log");
        if fs::metadata(&log_path).map(|m| m.len()).unwrap_or(0) > 1_000_000 {
            let _ = fs::write(&log_path, b"");
        }
        self.log_line(format!(
            "chargement des listes démarré (force={force}, listes={:?})",
            self.config.borrow().lists
        ));
        // Le moteur de la session précédente est chargé tout de suite sur le thread UI
        // (désérialisation rapide, quelques ms) : la première navigation dispose ainsi
        // déjà du cosmétique et des scriptlets, sans fenêtre où seul le secours agit.
        let (defs, custom_rules) = {
            let config = self.config.borrow();
            (
                selected_lists(&config.lists, &config.custom_lists),
                config.custom_rules.clone(),
            )
        };
        *self.twitch_script.borrow_mut() = load_twitch_script(&self.directory);
        let mut cached_preloaded = false;
        if self.engine.borrow().is_none()
            && !force
            && let Some((engine, status)) =
                load_cached_engine(&self.directory, &defs, custom_rules.len())
        {
            *self.engine.borrow_mut() = Some(engine);
            *self.status.borrow_mut() = Some(status);
            *self.cosmetic_cache.borrow_mut() = None;
            self.fallback_engine.set(false);
            cached_preloaded = true;
            self.log_line(
                "cache .dat chargé sur le thread UI (moteur prêt avant navigation)".into(),
            );
        }
        // Protection immédiate pendant le téléchargement : mini-liste intégrée
        // (coût négligeable) si aucun moteur n'est encore installé.
        if self.engine.borrow().is_none() {
            let mut set = FilterSet::new(false);
            set.add_filter_list(
                FALLBACK_LIST.to_owned(),
                ParseOptions {
                    rule_types: RuleTypes::NetworkOnly,
                    ..ParseOptions::default()
                },
            );
            *self.engine.borrow_mut() = Some(Box::new(Engine::new_with_filter_set(set)));
            self.fallback_engine.set(true);
            self.log_line("moteur de secours intégré installé (en attendant les listes)".into());
        }
        self.running.set(true);
        self.loading.set(true);
        *self.status_text_cache.borrow_mut() = None;
        let weak = self.weak_self.clone();
        self.poll_timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(300),
            move || {
                if let Some(me) = weak.upgrade() {
                    me.drain_messages();
                }
            },
        );
        self.schedule_notify(true);
        let directory = self.directory.clone();
        let sender = self.sender.clone();
        let spawned = std::thread::Builder::new()
            .name("simulnavigator-adblock".into())
            .spawn(move || {
                run_load(
                    directory,
                    defs,
                    custom_rules,
                    force,
                    cached_preloaded,
                    sender,
                )
            });
        if let Err(error) = spawned {
            self.running.set(false);
            self.loading.set(false);
            *self.status.borrow_mut() = Some(StatusData {
                warnings: vec![format!("Chargement des listes impossible : {error}")],
                ..Default::default()
            });
            *self.status_text_cache.borrow_mut() = None;
            self.schedule_notify(true);
        }
    }

    fn drain_messages(&self) {
        let mut changed = false;
        loop {
            let message = self.receiver.borrow().try_recv();
            match message {
                Ok(Msg::Ready { engine, status }) => {
                    self.log_line(format!(
                        "moteur installé : {} règles (secours={})",
                        format_rules(status.total_rules),
                        status.fallback
                    ));
                    let was_fallback = self.fallback_engine.get();
                    let previous_script_hash = self
                        .twitch_script
                        .borrow()
                        .as_deref()
                        .map(hash_script)
                        .unwrap_or(0);
                    let fresh_script = load_twitch_script(&self.directory);
                    let fresh_hash = fresh_script.as_deref().map(hash_script).unwrap_or(0);
                    *self.twitch_script.borrow_mut() = fresh_script;
                    let twitch_script_changed =
                        fresh_hash != 0 && fresh_hash != previous_script_hash;
                    if twitch_script_changed {
                        self.log_line("script Twitch : nouvelle version chargée".into());
                    }
                    self.fallback_engine.set(status.fallback);
                    *self.engine.borrow_mut() = Some(engine);
                    *self.cosmetic_cache.borrow_mut() = None;
                    if !status.fallback {
                        // Les classes/ids déjà signalés au moteur de secours doivent
                        // être re-demandés au vrai moteur (côté page comme côté hôte).
                        self.seen_classes.borrow_mut().clear();
                        self.seen_ids.borrow_mut().clear();
                    }
                    if !status.fallback || twitch_script_changed {
                        let webviews: Vec<(usize, Rc<WebView>)> = self
                            .webviews
                            .borrow()
                            .iter()
                            .map(|(owner, webview)| (*owner, webview.clone()))
                            .collect();
                        for (owner, webview) in webviews {
                            let top_url = self.top_url_for(owner);
                            let host = host_of(&top_url);
                            let twitch_refresh = twitch_script_changed && is_twitch_host(&host);
                            if was_fallback || twitch_refresh {
                                if let Some((host, Some(script))) =
                                    self.cosmetic_script_for_url(&top_url, owner)
                                {
                                    if let Ok(core) = unsafe { webview.controller().CoreWebView2() }
                                    {
                                        self.register_doc_script(
                                            &core,
                                            owner,
                                            &host,
                                            Some(script.clone()),
                                            true,
                                        );
                                    }
                                    let _ = webview.evaluate_script_with_callback(&script, |_| {});
                                    if is_youtube_host(&host) || is_twitch_host(&host) {
                                        let reload = format!(
                                            "if(location.hostname==={})setTimeout(function(){{location.reload();}},50);",
                                            serde_json::to_string(&host)
                                                .unwrap_or_else(|_| "\"\"".into())
                                        );
                                        let _ =
                                            webview.evaluate_script_with_callback(&reload, |_| {});
                                        let reason = if is_youtube_host(&host) {
                                            "après disponibilité des listes"
                                        } else {
                                            "après mise à jour du script Twitch"
                                        };
                                        self.log_line(format!(
                                            "cosmétique : rechargement unique de {host} {reason}"
                                        ));
                                    }
                                } else if was_fallback {
                                    let _ = webview.evaluate_script_with_callback(
                                        "if(window.__saReset)window.__saReset();",
                                        |_| {},
                                    );
                                }
                            } else {
                                let _ = webview.evaluate_script_with_callback(
                                    "if(window.__saReset)window.__saReset();",
                                    |_| {},
                                );
                            }
                        }
                    }
                    *self.status.borrow_mut() = Some(status);
                    *self.status_text_cache.borrow_mut() = None;
                    changed = true;
                }
                Ok(Msg::Failed { status }) => {
                    *self.status.borrow_mut() = Some(status);
                    *self.status_text_cache.borrow_mut() = None;
                    changed = true;
                }
                Ok(Msg::Done) => {
                    self.running.set(false);
                    self.loading.set(false);
                    *self.status_text_cache.borrow_mut() = None;
                    self.poll_timer.stop();
                    changed = true;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.running.set(false);
                    self.loading.set(false);
                    *self.status_text_cache.borrow_mut() = None;
                    self.poll_timer.stop();
                    changed = true;
                    break;
                }
            }
        }
        if changed {
            self.schedule_notify(true);
        }
    }

    fn schedule_notify(&self, urgent: bool) {
        let Some(ui) = self.ui.borrow().clone() else {
            return;
        };
        // Regroupement comme les téléchargements (~4 affichages/s maximum).
        self.notify_timer.start(
            slint::TimerMode::SingleShot,
            Duration::from_millis(if urgent { 0 } else { 250 }),
            move || {
                let _ = ui.upgrade_in_event_loop(|ui| ui.invoke_adblock_changed());
            },
        );
    }

    pub fn apply_config(self: &Rc<Self>, config: Config) {
        let (reload_needed, allowlist_changed) = {
            let current = self.config.borrow();
            (
                current.lists != config.lists
                    || current.custom_lists != config.custom_lists
                    || current.custom_rules != config.custom_rules,
                current.allowlist != config.allowlist,
            )
        };
        *self.config.borrow_mut() = config;
        *self.cosmetic_cache.borrow_mut() = None;
        *self.status_text_cache.borrow_mut() = None;
        if allowlist_changed {
            let allowlist = self.config.borrow().allowlist.clone();
            let top_urls: Vec<(usize, Rc<String>)> = self
                .top_urls
                .borrow()
                .iter()
                .map(|(owner, url)| (*owner, url.clone()))
                .collect();
            let mut cache = self.allowlisted_owners.borrow_mut();
            for (owner, url) in top_urls {
                cache.insert(owner, allowlisted(&url, &allowlist));
            }
        }
        // Forcé : le cache moteur sérialisé contient les listes/règles de son époque.
        if reload_needed && !self.running.get() {
            self.start_worker(true);
        }
        self.schedule_notify(true);
    }

    /// Nouvelle navigation acceptée : l'URL top-level sert de source aux décisions
    /// (WebView2 ne fournit pas l'URL initiatrice) et le compteur repart à zéro.
    pub fn note_navigation(&self, url: &str, owner: usize) {
        if self
            .top_urls
            .borrow()
            .get(&owner)
            .is_none_or(|previous| previous.as_str() != url)
        {
            self.log_line(format!(
                "navigation : {}",
                url.chars().take(140).collect::<String>()
            ));
        }
        self.top_urls
            .borrow_mut()
            .insert(owner, Rc::new(url.to_owned()));
        let allowed = {
            let config = self.config.borrow();
            !config.allowlist.is_empty() && allowlisted(url, &config.allowlist)
        };
        self.allowlisted_owners.borrow_mut().insert(owner, allowed);
        match source_info(url) {
            Some(info) => {
                self.source_info.borrow_mut().insert(owner, Rc::new(info));
            }
            None => {
                self.source_info.borrow_mut().remove(&owner);
            }
        }
        self.blocked_by_owner.borrow_mut().insert(owner, 0);
        self.seen_classes.borrow_mut().remove(&owner);
        self.seen_ids.borrow_mut().remove(&owner);
        self.generic_exceptions.borrow_mut().remove(&owner);
        self.generic_active.borrow_mut().insert(owner, false);
        self.schedule_notify(true);
    }

    /// Vrai si la page de ce propriétaire figure dans la liste blanche : aucune
    /// requête n'a alors besoin d'être inspectée par le handler réseau.
    pub fn owner_bypassed(&self, owner: usize) -> bool {
        self.allowlisted_owners
            .borrow()
            .get(&owner)
            .copied()
            .unwrap_or(false)
    }

    pub fn blocked_count_for(&self, owner: usize) -> u32 {
        self.blocked_by_owner
            .borrow()
            .get(&owner)
            .copied()
            .unwrap_or(0)
    }

    pub fn status_text(&self) -> String {
        if let Some(cached) = self.status_text_cache.borrow().as_ref() {
            return cached.clone();
        }
        let text = self.compute_status_text();
        *self.status_text_cache.borrow_mut() = Some(text.clone());
        text
    }

    fn compute_status_text(&self) -> String {
        if let Some(status) = &*self.status.borrow() {
            let mut parts: Vec<String> = Vec::new();
            if status.fallback {
                parts.push(
                    "Protection limitée : listes en ligne et cache indisponibles, \
                     mini-liste intégrée utilisée."
                        .into(),
                );
            } else if status.total_rules > 0 {
                let mut text = format!("{} règles de filtrage", format_rules(status.total_rules));
                if !status.lists.is_empty() {
                    let details: Vec<String> = status
                        .lists
                        .iter()
                        .map(|list| {
                            let mut detail = format!("{} {}", list.title, format_rules(list.rules));
                            if list.updated_unix > 0 {
                                detail.push_str(&format!(" ({})", format_date(list.updated_unix)));
                            }
                            detail
                        })
                        .collect();
                    text.push_str(&format!(" — {}.", details.join(", ")));
                } else if status.updated_unix > 0 {
                    text.push_str(&format!(
                        ", mises à jour le {}.",
                        format_date(status.updated_unix)
                    ));
                } else {
                    text.push('.');
                }
                parts.push(text);
                if status.resources_count > 0 {
                    parts.push(format!(
                        "{} ressources anti-publicités interactives chargées.",
                        format_rules(status.resources_count)
                    ));
                }
            }
            if let Some(warning) = status.warnings.first() {
                let mut warning = warning.clone();
                if !warning.ends_with('.') {
                    warning.push('.');
                }
                parts.push(format!("Attention : {warning}"));
            }
            if parts.is_empty() {
                return if self.loading.get() {
                    "Chargement des listes…".into()
                } else {
                    "Listes non chargées.".into()
                };
            }
            return parts.join(" ");
        }
        if self.loading.get() {
            "Chargement des listes (EasyList, EasyPrivacy, Liste FR, uBlock)…".into()
        } else {
            "Listes non chargées.".into()
        }
    }

    fn verdict_for(&self, uri: &str, ctx: i32, method: &str, owner: usize) -> Option<Verdict> {
        let (enabled, aggressive) = {
            let config = self.config.borrow();
            (config.enabled, config.aggressive)
        };
        if !enabled {
            return None;
        }
        let top_url = self.top_url_rc(owner)?;
        if self
            .allowlisted_owners
            .borrow()
            .get(&owner)
            .copied()
            .unwrap_or(false)
        {
            return None;
        }
        let seen = self.seen.get() + 1;
        self.seen.set(seen);
        if seen.is_multiple_of(200) {
            self.log_line(format!(
                "requêtes vues : {seen}, bloquées sur la page : {}",
                self.blocked_count_for(owner)
            ));
        }
        let engine = self.engine.borrow();
        let engine = engine.as_ref()?;
        let source = self
            .source_info
            .borrow()
            .get(&owner)
            .cloned()
            .or_else(|| source_info(&top_url).map(Rc::new));
        let verdict = decide_preparsed(
            engine,
            aggressive,
            &top_url,
            source.as_deref(),
            uri,
            ctx,
            method,
        );
        if verdict.is_some() {
            let count = {
                let mut blocked = self.blocked_by_owner.borrow_mut();
                let value = blocked.entry(owner).or_insert(0);
                *value = value.saturating_add(1);
                *value
            };
            if count <= 100 {
                self.log_line(format!(
                    "bloqué #{count} (ctx {ctx}) : {}",
                    uri.chars().take(140).collect::<String>()
                ));
            }
            self.schedule_notify(false);
        }
        verdict
    }

    /// Arme le sélecteur d'élément : injection immédiate sur la page courante et
    /// réarmement document-start si la navigation recharge le document.
    pub fn start_picker(&self, content: &WebView) {
        self.picker_owner.set(Some(Self::owner_of(content)));
        let _ = content.evaluate_script_with_callback(PICKER_JS, |_| {});
        self.log_line("sélecteur d'élément activé".into());
    }

    /// Canal entrant des pages, **strictement cantonné** au cosmétique : messages
    /// préfixés `SA1:` (classes/ids génériques), `SA1P:` (élément choisi),
    /// `SA1X:` (annulation) ; tout le reste est ignoré. Aucune commande applicative
    /// n'est accessible depuis une page (voir le commentaire dans `BrowserWindow` :
    /// l'hôte ne fait que calculer des sélecteurs CSS à masquer dans la page même).
    pub fn handle_ipc_message(
        &self,
        body: &str,
        owner: usize,
        content: Option<&WebView>,
    ) -> IpcAction {
        if (body == "SA1X:" || body.starts_with("SA1P:")) && self.picker_owner.get() != Some(owner)
        {
            return IpcAction::None;
        }
        if body == "SA1X:" {
            self.picker_owner.set(None);
            return IpcAction::PickerCancel;
        }
        if let Some(rest) = body.strip_prefix("SA1P:") {
            #[derive(Deserialize)]
            struct PickMsg {
                selector: String,
                host: String,
            }
            self.picker_owner.set(None);
            let Ok(pick) = serde_json::from_str::<PickMsg>(rest) else {
                return IpcAction::None;
            };
            if validate_cosmetic_rule(&pick.host, &pick.selector).is_some() {
                return IpcAction::Pick {
                    host: pick.host,
                    selector: pick.selector,
                };
            }
            return IpcAction::None;
        }
        let Some(rest) = body.strip_prefix("SA1:") else {
            return IpcAction::None;
        };
        let generic_active = self
            .generic_active
            .borrow()
            .get(&owner)
            .copied()
            .unwrap_or(false);
        if !generic_active {
            return IpcAction::None;
        }
        let Some((classes, ids)) = parse_generic_batch(rest) else {
            return IpcAction::None;
        };
        let fresh_classes: Vec<String> = {
            let mut owners = self.seen_classes.borrow_mut();
            let seen = owners.entry(owner).or_default();
            classes
                .into_iter()
                .filter(|token| seen.insert(token.clone()))
                .collect()
        };
        let fresh_ids: Vec<String> = {
            let mut owners = self.seen_ids.borrow_mut();
            let seen = owners.entry(owner).or_default();
            ids.into_iter()
                .filter(|token| seen.insert(token.clone()))
                .collect()
        };
        if fresh_classes.is_empty() && fresh_ids.is_empty() {
            return IpcAction::None;
        }
        let selectors = {
            let engine = self.engine.borrow();
            let Some(engine) = engine.as_ref() else {
                return IpcAction::None;
            };
            let exceptions = self
                .generic_exceptions
                .borrow()
                .get(&owner)
                .cloned()
                .unwrap_or_default();
            engine.hidden_class_id_selectors(&fresh_classes, &fresh_ids, &exceptions)
        };
        if selectors.is_empty() {
            return IpcAction::None;
        }
        self.log_line(format!(
            "cosmétique générique : {} sélecteur(s) injecté(s)",
            selectors.len()
        ));
        let css: String = selectors
            .iter()
            .map(|selector| format!("{selector}{{display:none!important}}\n"))
            .collect();
        let script = format!(
            "(function(){{var s=document.getElementById('simul-adblock-generic');\
if(!s){{s=document.createElement('style');s.id='simul-adblock-generic';\
(document.head||document.documentElement).appendChild(s);}}\
s.textContent+={};}})();",
            serde_json::to_string(&css).unwrap_or_else(|_| "\"\"".into())
        );
        if let Some(webview) = content {
            let _ = webview.evaluate_script_with_callback(&script, |_| {});
        }
        IpcAction::None
    }

    /// Garde anti-redirections, appelée à chaque `NavigationStarting`.
    /// Une navigation **initiée par l'utilisateur** (barre d'adresse, sélection
    /// d'onglet : `pending_navigation` côté navigateur) n'est jamais bloquée.
    /// Une navigation par script/lien suit la chaîne : bloquée si les listes
    /// désignent le document cible, ou si la chaîne dépasse 6 sauts en 5 s
    /// (schéma typique des sites de streaming : page pub → intermédiaire → pub…).
    pub fn navigation_should_block(&self, url: &str, user_initiated: bool, owner: usize) -> bool {
        if user_initiated {
            self.script_nav.borrow_mut().remove(&owner);
            return false;
        }
        if !url.starts_with("http") {
            return false;
        }
        let top_url = self.top_url_for(owner);
        let (enabled, aggressive, listed) = {
            let config = self.config.borrow();
            let listed =
                allowlisted(url, &config.allowlist) || allowlisted(&top_url, &config.allowlist);
            (config.enabled, config.aggressive, listed)
        };
        if !enabled || listed {
            return false;
        }
        let now = Instant::now();
        let (window_start, count) = match self.script_nav.borrow().get(&owner).copied() {
            Some((start, count)) if now.duration_since(start) <= Duration::from_secs(5) => {
                (start, count.saturating_add(1))
            }
            _ => (now, 1),
        };
        self.script_nav
            .borrow_mut()
            .insert(owner, (window_start, count));
        let rule_blocked = {
            let engine = self.engine.borrow();
            match engine.as_ref() {
                Some(engine) => document_rule_blocked(engine, aggressive, &top_url, url),
                None => false,
            }
        };
        if rule_blocked {
            self.note_guard_block(url, "règle de liste", owner);
            return true;
        }
        if velocity_blocked(count, now.duration_since(window_start)) {
            self.note_guard_block(url, "chaîne de redirections trop rapide", owner);
            return true;
        }
        false
    }

    fn note_guard_block(&self, url: &str, kind: &str, owner: usize) {
        let mut blocked = self.blocked_by_owner.borrow_mut();
        let value = blocked.entry(owner).or_insert(0);
        *value = value.saturating_add(1);
        drop(blocked);
        self.schedule_notify(false);
        self.log_line(format!(
            "redirection bloquée ({kind}) : {}",
            url.chars().take(140).collect::<String>()
        ));
    }

    /// Une fenêtre demandée par `window.open` ne doit pas créer d'onglet si les
    /// listes désignent ce document (popups publicitaires des sites de streaming).
    pub fn popup_should_suppress(&self, url: &str, owner: usize) -> bool {
        if !url.starts_with("http") {
            return false;
        }
        let top_url = self.top_url_for(owner);
        let (enabled, aggressive, listed) = {
            let config = self.config.borrow();
            let listed =
                allowlisted(url, &config.allowlist) || allowlisted(&top_url, &config.allowlist);
            (config.enabled, config.aggressive, listed)
        };
        if !enabled || listed {
            return false;
        }
        let engine = self.engine.borrow();
        let Some(engine) = engine.as_ref() else {
            return false;
        };
        let blocked = document_rule_blocked(engine, aggressive, &top_url, url);
        if blocked {
            self.log_line(format!(
                "popup publicitaire supprimée : {}",
                url.chars().take(140).collect::<String>()
            ));
        }
        blocked
    }

    /// Amorce (ou retire) le script document-start de l'hôte de `url`, à appeler
    /// **avant** le lancement de la navigation : le script doit être enregistré
    /// avant la création du document pour précéder les scripts de la page.
    /// Le JS injecté ne s'applique qu'aux cadres dont `location.hostname` égale
    /// l'hôte, dans le contrôleur de cette WebView.
    pub fn prime_for_url(&self, content: &WebView, url: &str) {
        self.prime_for_url_with(content, url, false);
    }

    /// Variante synchrone, réservée au thread UI **hors callback WebView2** (avant
    /// `load_url` dans `load_active_tab`) : le script doit être installé avant que
    /// la navigation ne crée le document. Ne jamais pomper de messages depuis un
    /// callback WebView2 (`NavigationStarting`), sous peine de gel de l'interface.
    pub fn prime_for_url_blocking(&self, content: &WebView, url: &str) {
        self.prime_for_url_with(content, url, true);
    }

    fn prime_for_url_with(&self, content: &WebView, url: &str, wait: bool) {
        let owner = Self::owner_of(content);
        let Some((host, script)) = self.cosmetic_script_for_url(url, owner) else {
            return;
        };
        // SAFETY: contrôleur appartenant au thread UI propriétaire du contrôleur.
        let Ok(core) = (unsafe { content.controller().CoreWebView2() }) else {
            return;
        };
        self.register_doc_script(&core, owner, &host, script, wait);
    }

    /// Calcule le script document-start d'une URL et met à jour l'état générique
    /// du host courant. Retourne `None` uniquement pour une URL non HTTP(S).
    /// Le moteur de secours (réseau seul) ne pose pas de cosmétique : le vrai
    /// moteur pourra ainsi l'injecter proprement sur la page déjà ouverte.
    fn cosmetic_script_for_url(&self, url: &str, owner: usize) -> Option<(String, Option<String>)> {
        if !url.starts_with("http") {
            return None;
        }
        let host = host_of(url);
        if host.is_empty() {
            return None;
        }
        let mut script = None;
        {
            let config = self.config.borrow();
            if config.enabled && !allowlisted(url, &config.allowlist) {
                if self.fallback_engine.get() {
                    self.generic_active.borrow_mut().insert(owner, false);
                    self.generic_exceptions.borrow_mut().remove(&owner);
                } else {
                    // Le calcul des ressources cosmétiques (suffixes publics,
                    // filtres génériques) est mis en cache pour la dernière URL :
                    // il était auparavant refait deux fois par navigation (pré-amorçage
                    // puis NavigationStarting) et à chaque rechargement.
                    let cached = self.cosmetic_cache.borrow().as_ref().and_then(|entry| {
                        (entry.owner == owner && entry.url == url).then(|| {
                            (
                                entry.exceptions.clone(),
                                entry.generic_active,
                                entry.script.clone(),
                            )
                        })
                    });
                    if let Some((exceptions, generic_active, cached_script)) = cached {
                        self.generic_exceptions
                            .borrow_mut()
                            .insert(owner, exceptions);
                        self.generic_active
                            .borrow_mut()
                            .insert(owner, generic_active);
                        script = cached_script;
                    } else {
                        let engine = self.engine.borrow();
                        if let Some(engine) = engine.as_ref() {
                            let res = engine.url_cosmetic_resources(url);
                            let generic_active = !res.generichide;
                            self.generic_exceptions
                                .borrow_mut()
                                .insert(owner, res.exceptions.clone());
                            self.generic_active
                                .borrow_mut()
                                .insert(owner, generic_active);
                            let extra = if is_twitch_host(&host) {
                                self.twitch_script.borrow().clone()
                            } else {
                                None
                            };
                            if !res.hide_selectors.is_empty()
                                || !res.injected_script.is_empty()
                                || !res.procedural_actions.is_empty()
                                || !res.generichide
                                || extra.is_some()
                            {
                                script = Some(document_start_script(&host, &res, extra.as_deref()));
                            }
                            *self.cosmetic_cache.borrow_mut() = Some(CosmeticCache {
                                owner,
                                url: url.to_owned(),
                                script: script.clone(),
                                exceptions: res.exceptions,
                                generic_active,
                            });
                        }
                    }
                }
            }
        }
        if self.picker_owner.get() == Some(owner) {
            // Le sélecteur d'élément doit être armé sur ce document même si la
            // navigation recharge la page.
            match &mut script {
                Some(existing) => existing.push_str(PICKER_JS),
                None => script = Some(PICKER_JS.to_owned()),
            }
        }
        Some((host, script))
    }

    /// Maintient le registre des scripts document-start (6 hôtes récents) :
    /// déduplication par contenu, remplacement avec génération anti-course
    /// (une complétion tardive d'un script remplacé se retire elle-même).
    ///
    /// `wait = true` est réservé aux appels hors callback WebView2 (pré-navigation) :
    /// il attend la complétion WebView2 en pompant les messages. Depuis
    /// `NavigationStarting`, on enregistre sans pomper : attendre une opération
    /// WebView2 à l'intérieur d'un callback WebView2 gelait la boucle UI.
    fn register_doc_script(
        &self,
        core: &ICoreWebView2,
        owner: usize,
        host: &str,
        script: Option<String>,
        wait: bool,
    ) {
        const MAX_DOC_SCRIPTS: usize = 6;
        let mut retired: Vec<Option<String>> = Vec::new();
        let js;
        {
            let mut entries = self.doc_scripts.borrow_mut();
            if let Some(pos) = entries
                .iter()
                .position(|e| e.owner == owner && e.host == host)
            {
                match &script {
                    None => {
                        retired.push(entries.remove(pos).id);
                        drop(entries);
                        for id in &retired {
                            remove_doc_script(core, id);
                        }
                        self.log_line(format!("cosmétique : script retiré pour {host}"));
                        return;
                    }
                    Some(candidate) => {
                        let hash = hash_script(candidate);
                        if entries[pos].hash == hash {
                            let entry = entries.remove(pos);
                            entries.insert(0, entry);
                            return;
                        }
                        retired.push(entries.remove(pos).id);
                        js = candidate.clone();
                    }
                }
            } else {
                let Some(candidate) = script else {
                    return;
                };
                js = candidate;
            }
            let hash = hash_script(&js);
            let generation = self.doc_generation.get() + 1;
            self.doc_generation.set(generation);
            entries.insert(
                0,
                DocEntry {
                    owner,
                    host: host.to_owned(),
                    hash,
                    generation,
                    id: None,
                },
            );
            while entries.iter().filter(|entry| entry.owner == owner).count() > MAX_DOC_SCRIPTS {
                let pos = entries
                    .iter()
                    .rposition(|entry| entry.owner == owner)
                    .expect("entrée du propriétaire");
                retired.push(entries.remove(pos).id);
            }
        }
        for id in &retired {
            remove_doc_script(core, id);
        }
        let js_len = js.len();
        self.log_line(format!(
            "cosmétique : script document-start pour {host} ({js_len} octets)"
        ));
        // Enregistrement du script document-start. Depuis un callback WebView2
        // (NavigationStarting), la complétion est traitée de façon asynchrone par la
        // boucle de messages de l'application : aucun `wait_with_pump` réentrant.
        let weak = self.weak_self.clone();
        let core_done = core.clone();
        let generation = self.doc_generation.get();
        if wait {
            let core_add = core.clone();
            let outcome =
                AddScriptToExecuteOnDocumentCreatedCompletedHandler::wait_for_async_operation(
                    Box::new(move |handler| {
                        // SAFETY: contrôleur appartenant au thread UI propriétaire du contrôleur.
                        unsafe {
                            core_add
                                .AddScriptToExecuteOnDocumentCreated(&HSTRING::from(js), &handler)
                                .map_err(Into::into)
                        }
                    }),
                    Box::new(move |res, id| {
                        complete_doc_script_registration(
                            &weak,
                            &core_done,
                            owner,
                            generation,
                            res.is_ok(),
                            id,
                        );
                        res
                    }),
                );
            if let Err(error) = outcome {
                self.doc_scripts
                    .borrow_mut()
                    .retain(|entry| !(entry.owner == owner && entry.generation == generation));
                self.log_line(format!(
                    "cosmétique : échec de l'enregistrement du script pour {host} : {error}"
                ));
            }
        } else {
            let handler = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
                move |res, id| {
                    complete_doc_script_registration(
                        &weak,
                        &core_done,
                        owner,
                        generation,
                        res.is_ok(),
                        id,
                    );
                    Ok(())
                },
            ));
            // SAFETY: contrôleur appartenant au thread UI propriétaire du contrôleur.
            if let Err(error) =
                unsafe { core.AddScriptToExecuteOnDocumentCreated(&HSTRING::from(js), &handler) }
            {
                self.doc_scripts
                    .borrow_mut()
                    .retain(|entry| !(entry.owner == owner && entry.generation == generation));
                self.log_line(format!(
                    "cosmétique : échec de l'enregistrement du script pour {host} : {error}"
                ));
            }
        }
    }

    /// Pose le filtre d'interception et le handler sur le contrôleur WebView2,
    /// avant toute navigation réelle (appelé depuis `Browser::initialize`).
    pub fn bind(
        self: &Rc<Self>,
        content: &Rc<WebView>,
        ui: slint::Weak<BrowserWindow>,
    ) -> windows::core::Result<()> {
        let owner = Self::owner_of(content);
        apply_tracking_prevention(content);
        let weak = Rc::downgrade(self);
        let env = content.environment();
        let handler = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
            let Some(adblock) = weak.upgrade() else {
                return Ok(());
            };
            let Some(args) = args else {
                return Ok(());
            };
            if !adblock.config.borrow().enabled || adblock.owner_bypassed(owner) {
                return Ok(());
            }
            // SAFETY: callback WebView2 sur le thread UI propriétaire du contrôleur.
            unsafe {
                let request = args.Request()?;
                let uri = pwstr(|p| request.Uri(p))?;
                if !uri.starts_with("https://") && !uri.starts_with("http://") {
                    return Ok(());
                }
                let mut rc = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
                args.ResourceContext(&mut rc)?;
                let method = pwstr(|p| request.Method(p))?;
                let Some(verdict) = adblock.verdict_for(&uri, rc.0, &method, owner) else {
                    return Ok(());
                };
                let redirect = match verdict {
                    Verdict::Redirect { body, mime } => {
                        SHCreateMemStream(Some(&body)).map(|stream| (stream, mime))
                    }
                    Verdict::Block => None,
                };
                let response = if let Some((stream, mime)) = &redirect {
                    let headers = format!("Content-Type: {mime}\nAccess-Control-Allow-Origin: *");
                    env.CreateWebResourceResponse(
                        stream,
                        200,
                        &HSTRING::from("OK"),
                        &HSTRING::from(headers),
                    )?
                } else {
                    env.CreateWebResourceResponse(
                        None,
                        403,
                        &HSTRING::from("Bloqué par le bloqueur de publicités"),
                        &HSTRING::new(),
                    )?
                };
                args.SetResponse(&response)?;
            }
            Ok(())
        }));
        let mut token = 0;
        // Le moteur conserve le handler, qui ne conserve que des références faibles.
        unsafe {
            let core = content.controller().CoreWebView2()?;
            let filter_outcome = match core.cast::<ICoreWebView2_22>() {
                Ok(webview22) => {
                    let outcome = webview22.AddWebResourceRequestedFilterWithRequestSourceKinds(
                        &HSTRING::from("*"),
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                        COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
                    );
                    self.log_line(format!(
                        "bind : filtre _22 (sources incluses) -> {}",
                        outcome.is_ok()
                    ));
                    outcome
                }
                Err(_) => {
                    let outcome = core.AddWebResourceRequestedFilter(
                        &HSTRING::from("*"),
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                    );
                    self.log_line(format!(
                        "bind : _22 indisponible, filtre 2 paramètres -> {}",
                        outcome.is_ok()
                    ));
                    outcome
                }
            };
            if let Err(error) = filter_outcome {
                self.log_line(format!("bind : échec du filtre d'interception : {error}"));
                return Err(error);
            }
            let outcome = core.add_WebResourceRequested(&handler, &mut token);
            self.log_line(format!(
                "bind : handler WebResourceRequested -> {}",
                outcome.is_ok()
            ));
            outcome?;
        }
        self.webviews.borrow_mut().insert(owner, content.clone());
        if self.ui.replace(Some(ui)).is_none() {
            self.start();
        }
        Ok(())
    }
}

fn pwstr(f: impl FnOnce(&mut PWSTR) -> windows::core::Result<()>) -> windows::core::Result<String> {
    let mut value = PWSTR::null();
    f(&mut value)?;
    Ok(take_pwstr(value))
}

/// Tracking prevention Edge explicite en `Balanced` (bloque cookies/storage des
/// traqueurs connus, sans casser le premier-party) : complément du moteur de listes,
/// jamais un substitut. Le niveau est persisté dans le profil WebView2.
pub fn apply_tracking_prevention(content: &WebView) {
    // SAFETY: cast COM sur le thread UI propriétaire du contrôleur ; échec toléré
    // (runtime ancien) car `Balanced` est le défaut de l'environnement.
    unsafe {
        let Ok(core) = content.controller().CoreWebView2() else {
            return;
        };
        let Ok(core13) = core.cast::<ICoreWebView2_13>() else {
            return;
        };
        let Ok(profile) = core13.Profile() else {
            return;
        };
        if let Ok(profile3) = profile.cast::<ICoreWebView2Profile3>() {
            let _ = profile3.SetPreferredTrackingPreventionLevel(
                COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_BALANCED,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine_with(rules: &str) -> Engine {
        let mut set = FilterSet::new(false);
        set.add_filter_list(
            rules.to_owned(),
            ParseOptions {
                rule_types: RuleTypes::NetworkOnly,
                ..ParseOptions::default()
            },
        );
        Engine::new_with_filter_set(set)
    }

    #[test]
    fn resource_context_mapping() {
        assert_eq!(request_type(1), "subdocument");
        assert_eq!(request_type(2), "stylesheet");
        assert_eq!(request_type(3), "image");
        assert_eq!(request_type(6), "script");
        assert_eq!(request_type(7), "xmlhttprequest");
        assert_eq!(request_type(8), "xmlhttprequest");
        assert_eq!(request_type(10), "xmlhttprequest");
        assert_eq!(request_type(11), "websocket");
        assert_eq!(request_type(14), "ping");
        assert_eq!(request_type(12), "other");
        assert_eq!(request_type(99), "other");
    }

    #[test]
    fn allowlist_matches_host_and_subdomains() {
        let entries = vec!["exemple.com".into(), "https://tiers.example.org/".into()];
        assert!(allowlisted("https://exemple.com/page", &entries));
        assert!(allowlisted("https://www.exemple.com/page", &entries));
        assert!(allowlisted("https://x.tiers.example.org/", &entries));
        assert!(!allowlisted("https://autre.com/", &entries));
        assert!(!allowlisted("https://fauxexemple.com/", &entries));
        assert!(!allowlisted("", &entries));
    }

    #[test]
    fn data_url_decoding() {
        let (mime, body) = decode_data_url("data:text/javascript;base64,aGVsbG8=").unwrap();
        assert_eq!(mime, "text/javascript");
        assert_eq!(body, b"hello");
        let (mime, body) = decode_data_url("data:image/gif,R0lGODlh").unwrap();
        assert_eq!(mime, "image/gif");
        assert_eq!(body, b"R0lGODlh");
        assert!(decode_data_url("https://exemple.com/x").is_none());
    }

    #[test]
    fn third_party_blocked_first_party_standard_allowed() {
        let engine = engine_with("||ads.example.com^\n||lejournal.fr^$script\n");
        let top = "https://www.lejournal.fr/article";
        // Tiers publicitaire classique : bloqué dans les deux modes.
        assert_eq!(
            decide(
                &engine,
                false,
                top,
                "https://ads.example.com/b.js",
                6,
                "get"
            ),
            Some(Verdict::Block)
        );
        assert_eq!(
            decide(&engine, true, top, "https://ads.example.com/b.js", 6, "get"),
            Some(Verdict::Block)
        );
        // First-party : toléré en Standard, bloqué en Renforcé.
        assert_eq!(
            decide(
                &engine,
                false,
                top,
                "https://www.lejournal.fr/track.js",
                6,
                "get"
            ),
            None
        );
        assert_eq!(
            decide(
                &engine,
                true,
                top,
                "https://www.lejournal.fr/track.js",
                6,
                "get"
            ),
            Some(Verdict::Block)
        );
        // Domaine non listé : laissé passer.
        assert_eq!(
            decide(
                &engine,
                true,
                top,
                "https://static.example.net/x.js",
                6,
                "get"
            ),
            None
        );
    }

    #[test]
    fn exceptions_and_main_document_win() {
        let engine = engine_with("||ads.example.com^\n@@||ads.example.com^$script\n");
        // L'exception @@ annule le blocage pour ce type.
        assert_eq!(
            decide(
                &engine,
                true,
                "https://news.example.com/",
                "https://ads.example.com/b.js",
                6,
                "get"
            ),
            None
        );
        // Le document principal n'est jamais bloqué, même si une règle le vise.
        let engine = engine_with("||news.example.com^$document\n");
        assert_eq!(
            decide(
                &engine,
                true,
                "https://news.example.com/",
                "https://news.example.com/",
                1,
                "get"
            ),
            None
        );
    }

    fn engine_cosmetic(rules: &str) -> Engine {
        let mut set = FilterSet::new(false);
        set.add_filter_list(
            rules.to_owned(),
            ParseOptions {
                rule_types: RuleTypes::All,
                ..ParseOptions::default()
            },
        );
        Engine::new_with_filter_set(set)
    }

    #[test]
    fn document_start_script_shape() {
        let engine = engine_cosmetic(
            "example.com##.pub-banner\nexample.com##.pub-vignette\n##div[data-pub]\n",
        );
        let res = engine.url_cosmetic_resources("https://example.com/page");
        assert!(res.hide_selectors.iter().any(|s| s == ".pub-banner"));
        assert!(res.hide_selectors.iter().any(|s| s == "div[data-pub]"));
        assert!(!res.generichide);
        let script = document_start_script("example.com", &res, None);
        assert!(script.contains("location.hostname!==\"example.com\""));
        assert!(script.contains(".pub-banner{display:none!important}"));
        assert!(res.procedural_actions.is_empty());
        assert!(!script.contains("__simulAdblockProcedural"));
        // Sur un autre hôte, la règle spécifique ne doit pas s'appliquer.
        let other = engine.url_cosmetic_resources("https://autre.example.net/page");
        assert!(!other.hide_selectors.iter().any(|s| s == ".pub-banner"));
        assert!(other.hide_selectors.iter().any(|s| s == "div[data-pub]"));
    }

    #[test]
    fn twitch_script_sanitizing_and_extra_injection() {
        assert!(is_twitch_host("twitch.tv"));
        assert!(is_twitch_host("www.twitch.tv"));
        assert!(!is_twitch_host("notwitch.tv"));
        let mut raw = String::from(
            "twitch-videoad.js text/javascript\n(function(){/*twitchAdSolutionsVersion twitch.tv*/",
        );
        raw.push_str(&"x".repeat(20_000));
        raw.push_str("})();");
        let cleaned = sanitize_twitch_script(&raw).expect("script vaft valide");
        assert!(cleaned.starts_with("(function(){"));
        assert!(!cleaned.starts_with("twitch-videoad.js"));
        assert!(sanitize_twitch_script("trop court").is_none());
        let engine = engine_cosmetic("www.twitch.tv##.pub-twitch\n");
        let res = engine.url_cosmetic_resources("https://www.twitch.tv/chaine");
        let script = document_start_script("www.twitch.tv", &res, Some(&cleaned));
        assert!(script.contains("twitchAdSolutionsVersion"));
        assert!(script.contains(".pub-twitch{display:none!important}"));
    }

    #[test]
    fn toggle_allowlist_adds_then_removes_related_entries() {
        let mut entries: Vec<String> = Vec::new();
        assert!(toggle_allowlist(&mut entries, "www.youtube.com"));
        assert_eq!(entries, vec!["youtube.com".to_string()]);
        assert!(url_allowlisted("https://www.youtube.com/watch", &entries));
        assert!(url_allowlisted("https://youtube.com/feed", &entries));
        assert!(url_allowlisted("https://music.youtube.com/", &entries));
        assert!(!toggle_allowlist(&mut entries, "youtube.com"));
        assert!(entries.is_empty());
        // Une entrée parente est retirée quand on bascule un sous-domaine.
        entries.push("example.com".into());
        assert!(!toggle_allowlist(&mut entries, "www.example.com"));
        assert!(entries.is_empty());
        assert!(!toggle_allowlist(&mut entries, ""));
    }

    #[test]
    fn generic_batch_validation() {
        let (classes, ids) =
            parse_generic_batch(r#"{"c":["ad-banner","ok_class"],"i":["pub1","bad id",""]}"#)
                .unwrap();
        assert_eq!(
            classes,
            vec!["ad-banner".to_string(), "ok_class".to_string()]
        );
        assert_eq!(ids, vec!["pub1".to_string()]);
        assert!(parse_generic_batch("pas du json").is_none());
        assert!(
            parse_generic_batch(&format!(r#"{{"c":["{}"],"i":[]}}"#, "x".repeat(81)))
                .is_none_or(|(c, _)| c.is_empty())
        );
    }

    #[test]
    fn cosmetic_rule_and_list_url_validation() {
        assert_eq!(
            validate_cosmetic_rule("WWW.Exemple.COM", " div.pub > span "),
            Some("www.exemple.com##div.pub > span".to_string())
        );
        assert!(validate_cosmetic_rule("mauvais hôte", ".pub").is_none());
        assert!(validate_cosmetic_rule("exemple.com", "").is_none());
        assert!(validate_cosmetic_rule("exemple.com", "a\nb").is_none());
        assert!(validate_cosmetic_rule("exemple.com", "a##b").is_none());
        assert!(valid_list_url("https://easylist.to/easylist.txt"));
        assert!(valid_list_url("http://localhost:8080/list.txt"));
        assert!(!valid_list_url("http://exemple.com/list.txt"));
        assert!(!valid_list_url("ftp://exemple.com/list.txt"));
        assert!(!valid_list_url(
            "https://exemple.com/liste avec espaces.txt"
        ));
    }

    #[test]
    fn document_start_script_includes_observer_and_procedural() {
        // :remove() est une action même sans la fonctionnalité css-validation.
        let engine = engine_cosmetic("example.com##div.pub:remove()\nexample.com##.x\n");
        let res = engine.url_cosmetic_resources("https://example.com/page");
        assert_eq!(res.procedural_actions.len(), 1);
        let script = document_start_script("example.com", &res, None);
        assert!(script.contains("SA1:"));
        assert!(script.contains("__saRunProcedural"));
        assert!(script.contains("__simulAdblockProcedural"));
        // Avec $generichide, l'observateur générique ne doit pas être émis.
        let engine = engine_cosmetic("@@||example.com^$generichide\nexample.com##.x\n");
        let res = engine.url_cosmetic_resources("https://example.com/page");
        assert!(res.generichide);
        let script = document_start_script("example.com", &res, None);
        assert!(!script.contains("SA1:"));
    }

    #[test]
    fn redirect_guard_rules_and_velocity() {
        let engine = engine_with("||ads.example.com^$document\n||doubleclick.net^\n");
        // Page de streaming -> domaine pub : bloqué (tiers).
        assert!(document_rule_blocked(
            &engine,
            false,
            "https://streaming.example.org/film",
            "https://ads.example.com/landing",
        ));
        assert!(!document_rule_blocked(
            &engine,
            false,
            "https://streaming.example.org/film",
            "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js",
        ));
        assert!(document_rule_blocked(
            &engine,
            false,
            "https://streaming.example.org/film",
            "https://www.doubleclick.net/redirect",
        ));
        // Destination légitime : laissé passer.
        assert!(!document_rule_blocked(
            &engine,
            false,
            "https://streaming.example.org/film",
            "https://streaming.example.org/suite",
        ));
        assert!(!velocity_blocked(5, Duration::from_secs(1)));
        assert!(velocity_blocked(6, Duration::from_secs(1)));
        assert!(velocity_blocked(9, Duration::from_secs(5)));
        assert!(!velocity_blocked(9, Duration::from_secs(6)));
    }

    #[test]
    fn youtube_ad_media_and_defaults() {
        let engine = engine_with("*_ad_$media,domain=youtube.com,3p\n");
        assert_eq!(
            decide(
                &engine,
                false,
                "https://www.youtube.com/watch?v=abc",
                "https://rr2---sn.googlevideo.com/videoplayback/id/x/_ad_/s.mp4",
                4,
                "get",
            ),
            Some(Verdict::Block)
        );
        // Sélection par défaut : EasyList/Privacy/FR + listes uBlock de confiance
        // (Quick fixes pour YouTube, uBO Lite pour Spotify).
        let defaults = selected_lists(&[], &[]);
        let ids: Vec<&str> = defaults.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "easylist",
                "easyprivacy",
                "liste_fr",
                "ubo_filters",
                "ubo_quick",
                "ubo_unbreak",
                "ubo_lite"
            ]
        );
        assert_eq!(
            crate::preferences::default_adblock_lists(),
            vec![
                "easylist".to_string(),
                "easyprivacy".to_string(),
                "liste_fr".to_string(),
                "ubo_filters".to_string(),
                "ubo_quick".to_string(),
                "ubo_unbreak".to_string(),
                "ubo_lite".to_string()
            ]
        );
        // Migration des préférences existantes sans les listes uBlock de confiance.
        let prefs = crate::preferences::Preferences {
            adblock_lists: vec!["easylist".into(), "easyprivacy".into(), "liste_fr".into()],
            ..Default::default()
        };
        let config = Config::from_preferences(&prefs);
        for id in TRUSTED_LIST_IDS {
            assert!(config.lists.iter().any(|existing| existing == id));
            assert!(is_trusted_list(id));
        }
        assert!(!is_trusted_list("easylist"));
        assert!(!is_trusted_list("custom_list"));
        // Liste personnalisée valide/invalide.
        let custom = selected_lists(
            &["easylist".into()],
            &[
                "https://example.com/list.txt".into(),
                "http://exemple.com/list.txt".into(),
            ],
        );
        assert_eq!(custom.len(), 2);
        assert!(custom[1].id.starts_with("custom_"));
    }

    #[test]
    fn youtube_domains_are_recognized() {
        assert!(is_youtube_host("youtube.com"));
        assert!(is_youtube_host("www.youtube.com"));
        assert!(is_youtube_host("m.youtube.com"));
        assert!(is_youtube_host("www.youtube-nocookie.com"));
        assert!(!is_youtube_host("notyoutube.com"));
        assert!(!is_youtube_host("youtube.com.example.org"));
    }

    #[test]
    fn ubo_conditionals_keep_desktop_chromium_branch() {
        let list = "\
!#if !env_mv3
!#if !cap_html_filtering
!#if env_firefox
youtube.com##+js(json-prune, firefox-only)
!#endif
!#endif
!#endif
!#if !cap_html_filtering
www.youtube.com##+js(trusted-rpfr, '\"adPlacements\"', '\"no_ads\"', player?)
!#else
||www.youtube.com/youtubei/v1/player?$xhr,1p,replace=/\"adPlacements\"/\"no_ads\"/
www.youtube.com##^script[id]:has-text(window,\"fetch\")
!#endif
!#if env_mobile
m.youtube.com##+js(mobile-only)
!#else
www.youtube.com##+js(trusted-prevent-dom-bypass, Node.prototype.appendChild, fetch)
!#endif
";
        let out = preprocess_filter_list(list);
        assert!(out.contains("trusted-rpfr"));
        assert!(out.contains("trusted-prevent-dom-bypass"));
        assert!(!out.contains("firefox-only"));
        assert!(!out.contains("mobile-only"));
        assert!(!out.contains("replace="));
        assert!(!out.contains("##^"));
        assert!(!out.contains("!#if"));
        assert!(!out.contains("!#else"));
        assert!(!out.contains("!#endif"));
        // Une liste sans directives reste identique.
        assert_eq!(
            preprocess_filter_list("||ads.example.com^\n"),
            "||ads.example.com^\n"
        );
    }

    #[test]
    fn fallback_list_blocks_known_trackers() {
        let engine = engine_with(FALLBACK_LIST);
        assert_eq!(
            decide(
                &engine,
                false,
                "https://exemple.com/",
                "https://www.google-analytics.com/analytics.js",
                6,
                "get"
            ),
            Some(Verdict::Block)
        );
        assert_eq!(
            decide(
                &engine,
                false,
                "https://exemple.com/",
                "https://exemple.com/app.js",
                6,
                "get"
            ),
            None
        );
    }
}
