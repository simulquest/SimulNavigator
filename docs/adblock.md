# Bloqueur de publicités natif (WebView2) — recherche et plan d'implémentation

*Recherche réalisée le 22/12/2026. Contexte vérifié dans le code : Rust 2024, Slint 1.15.1,
**wry 0.57 + webview2-com 0.39**, une seule WebView2 partagée entre onglets (chargée à la
demande), `reqwest` blocking (sans tokio), thread UI unique (patron `Rc`/`RefCell` +
`bind_*` : `downloads.bind`, `bind_lifecycle`, `bind_tab_navigation`).*

## Conclusion en une phrase

**Ne pas réinventer un moteur Adblock** : intégrer le crate **`adblock` de Brave**
(attention : API ≥ 0.10 = `Engine::check_network_request`, plus l'ancien `check_network_ids`),
piloter `ICoreWebView2` directement via `webview2-com` comme le fait déjà
`src/downloads.rs`, et brancher deux mécanismes WebView2 :

1. **Réseau** — `WebResourceRequested` : le moteur décide, et quand il bloque on pose
   `args.SetResponse(CreateWebResourceResponse(...))` (réponse synthétique vide/stub).
   C'est le seul « blocage » possible : WebView2 n'expose **aucun annuler** de requête.
2. **Cosmétique** — `AddScriptToExecuteOnDocumentCreated` : CSS de masquage + scriptlets
   injectés **avant** les scripts de la page, enregistrés par hôte depuis
   `NavigationStarting` (registre des ~6 derniers hôtes, garde anti-course par génération,
   sur le patron du projet `brave-rust`, même stack que SimulNavigator).

Les extensions navigateur sont **possibles** dans WebView2 (voir §2) mais déconseillées
comme voie principale. Le *tracking prevention* natif Edge est un complément gratuit, pas
un bloqueur de pubs.

---

## 1. Ce que WebView2 permet réellement (sources Microsoft)

### 1.1 Blocage réseau : `WebResourceRequested` + réponse synthétique

- `ICoreWebView2.add_WebResourceRequested` intercepte la requête **avant** l'envoi réseau.
  Pour recevoir l'événement il faut d'abord `AddWebResourceRequestedFilter("*", ALL)`.
  **Préférer la surcharge 3 paramètres** `ICoreWebView2_22.AddWebResourceRequestedFilterWithRequestSourceKinds("*", ALL, ALL_SOURCES)`
  (Runtime ≥ 122 / SDK 1.0.2365.46) : la variante 2 paramètres est dépréciée et ne remonte
  pas les iframes correctement. Les filtres doivent être posés **avant la première navigation**.
- **Bloquer** = `args.put_Response(CreateWebResourceResponse(stream, code, raison, headers))`
  via `ICoreWebView2Environment`. Le réseau n'est jamais contacté. `stream = null` → corps vide.
  - Code **403/404** pour simuler un échec (un `204` vide est un succès HTTP : un `fetch`
    publicitaire passerait en « résolu » côté JS).
  - Code **200 + stub** quand la règle a un `$redirect=` (ressource neutre `noopjs`/1×1…).
  - `Content-Type` cohérent avec le contexte (`text/javascript`, `image/*`, `application/json`…)
    sinon erreurs MIME/CSP dans la console (le blocage reste effectif).
- Contexte (`COREWEBVIEW2_WEB_RESOURCE_CONTEXT`) : `All 0, Document 1, Stylesheet 2,
  Image 3, Media 4, Font 5, Script 6, XmlHttpRequest 7, Fetch 8, TextTrack 9,
  EventSource 10, Websocket 11, Manifest 12, SignedExchange 13, Ping 14,
  CspViolationReport 15, Other 16`.
  - Piège documenté : **Fetch et EventSource arrivent en `XmlHttpRequest`** — `$fetch`
    et `$xhr` seront indiscernables.
  - Piège confirmé (#685, #4303) : **WebSocket ne lève jamais l'événement** malgré le kind 11.
  - Bug ouvert #5765 : les sous-ressources des **iframes imbriquées cross-origin** ne
    remontent pas toujours, même avec `*`/`ALL`.
- **Aucune URL initiatrice** n'est fournie : pour `$domain=`, `$third-party` et les
  exceptions par page, on approxime avec l'URL top-level courante suivie côté hôte
  (votre `NavigationStarting` dans `browser_tabs.rs` fait déjà ce suivi via l'onglet actif).
  Acceptable ici car une seule WebView2 est affichée et le changement d'onglet recharge la page.
- **Ne jamais bloquer le document principal** par défaut : ignorer `Document && uri == top`.
  L'annulation de navigation passe par `NavigationStarting`/`SetCancel` (déjà utilisé).

### 1.2 Cosmétique/scriptlets : `AddScriptToExecuteOnDocumentCreated`

- Timing garanti par la doc Microsoft : exécuté après création de l'objet global, **avant**
  le parsing HTML et **avant tout script de la page**, dans le document principal **et**
  toutes les child frames, pour toutes les navigations futures jusqu'à
  `RemoveScriptToExecuteOnDocumentCreated(id)`. C'est le seul ancrage « avant les scripts »
  offert nativement. **Asynchrone** : enregistrer avant de naviguer (amorçage dans
  `navigate_active()`, `browser_tabs.rs:323`, + filet dans `NavigationStarting`), avec
  registre par hôte et garde `location.hostname !== host` dans le JS injecté.
- wry expose `with_initialization_script(...)` au builder, mais **statique** (impossible
  par hôte) et limité en taille sur Windows : utile seulement pour un bootstrap générique
  éventuel (phase 2), pas comme mécanisme principal.
- Limite connue : une page peut restaurer ses propres `fetch`/XHR ; les workers n'ont pas
  de document HTML. Le cosmétique est un **complément**, jamais un pare-feu.

### 1.3 Tracking prevention natif Edge (complément)

- `ICoreWebView2Profile3.PreferredTrackingPreventionLevel` =
  `None/Basic/Balanced/Strict`, **persisté dans le profil** (`%LOCALAPPDATA%\SimulNavigator`,
  dossier `WebContext`). `Balanced` est le défaut Edge quand le feature est activé à la
  création de l'environnement (défaut : activé).
- En `Balanced`, les ressources publicitaires sont **chargées** mais leurs cookies/storage
  tiers sont coupés (catégories Disconnect). Ce n'est **pas** un bloqueur de pubs, mais
  c'est gratuit et maintenu par Microsoft. Recommandation : poser explicitement `Balanced`
  au démarrage (à côté du bloc `ICoreWebView2Settings4` existant, `main.rs:1931`) et ne
  jamais passer en `Strict` par défaut (casse SSO/vidéo documentée par Microsoft).

## 2. Et les extensions ? (correction de la prémisse)

WebView2 **supporte** les extensions en production depuis le Runtime 120 (SDK 1.0.2210.55) :
`ICoreWebView2Profile7.AddBrowserExtension(dossier)` + `GetBrowserExtensions`, et wry 0.57
expose `WebViewBuilderExtWindows::with_browser_extensions_enabled(true)` +
`with_extensions_path(...)`. Conditions : dossier **unpacked** local avec `manifest.json`,
contenu **non copié** dans le profil (le dossier doit rester stable et immuable entre deux
lancements), pas d'installation depuis un store (modèle « BYO extension », à charge du
fournisseur de respecter la licence), **pas d'UI d'extension** (popup/badge absents).

| Critère | Extension unpacked (uBO / uBO Lite) | Moteur natif (crate `adblock`) |
|---|---|---|
| Couverture réseau + cosmétique + scriptlets | Complète (MV2) / réduite (MV3 Lite) | Quasi complète (sauf §5) |
| Effort d'intégration | Faible si le dossier existe | Moyen (COM + listes + cosmétique) |
| Licence à redistribuer | **GPL-3.0** (dossier extension complet à livrer) | MPL-2.0 (crate) ; listes téléchargées, non redistribuées |
| Pérennité | **MV2 déprécié chez Edge** (Beta 160, déc. 2026 ; entreprise début 2027) → viser MV3 Lite, plus faible | Indépendante des politiques d'extensions |
| Mises à jour | Ré-empaqueter l'app à chaque version de l'extension ; dossier stable exigé | Listes rafraîchies silencieusement à chaud |
| Déploiement actuel | L'exe seul ne suffit plus : dossier à côté ou extraction au 1er lancement vers `data_dir` | Aucun fichier livré en plus |
| UI utilisateur | Pas de popup d'extension dans WebView2 | Votre propre interrupteur/compteur Slint |

**Verdict** : voie de secours viable (ex. usage personnel non distribué), mais fragile
juridiquement et techniquement pour une app distribuée. La voie native ci-dessous est
recommandée.

## 3. Le moteur : crate `adblock` (Brave) — pourquoi lui

- Version **0.14.0** (22/12/2026), **MPL-2.0**, édition Rust 2024, ~15 dépendances **Rust pur**
  (aucun C/build natif → MSVC sans surprise), maintenance mensuelle très active (Brave +
  fork Firefox). API cassante à chaque mineure et format sérialisé `.dat` incompatible
  entre versions : **épingler** (`adblock = "=0.14.0"` au départ, ou 0.13.x éprouvée par
  brave-rust) et nommer le cache `.dat` avec le numéro de version du crate.
- API actuelle (lire la doc 0.14, les anciens tutoriels `check_network_ids` sont obsolètes) :
  - `FilterSet::new(debug)` + `add_filter_list(texte, ParseOptions)` → `Engine::new_with_filter_set(set)`
  - `Engine::check_network_request(&Request::new(url, source_url, type, method))` → `BlockerResult`
    (`should_block()`, `.redirect` data-URL, `.important`…)
  - `Engine::url_cosmetic_resources(url)` → `UrlSpecificResources { hide_selectors,
    procedural_actions, exceptions, injected_script, generichide }`
  - `Engine::hidden_class_id_selectors(classes, ids, exceptions)` (dynamique générique)
  - `Engine::serialize()` / `deserialize()` (cache binaire FlatBuffers, démarrage rapide)
  - `Engine::use_resources(...)` (scriptlets + stubs `$redirect`, voir phase 2)
- Threading : par défaut (`single-thread`) l'`Engine` est `!Send` — parfait pour votre
  thread UI, mais alors il faut le **construire sur le thread UI** (lent) ou utiliser
  `default-features = false` + `embedded-domain-resolver, full-regex-handling` pour un
  `Engine` `Send+Sync` construit sur le thread de téléchargement et consulté sur le thread
  UI (des appels sérialisés en interne de toute façon). **Aucun tokio nécessaire** :
  tout est synchrone, compatible avec votre `reqwest` blocking.
- Syntaxe couverte : ancres `||…^`, wildcards, regex, `@@`, `$badfilter`, `$important`,
  types (`script/image/stylesheet/xhr/media/font/subdocument/ping/websocket/document…`),
  `third-party`, `domain=`, `match-case`, `csp=`, `removeparam=` (partiel), `redirect=`
  (+`$rewrite`), nouveautés 2026 `$method=`/`$to=`. Cosmétique `##`, `#@#`, entités
  `example.*##`, procédural AdGuard (`#?#`, `:has-text`, `:upward`, `:xpath`…) **retourné
  en JSON à interpréter par votre JS** (le crate ne fournit pas l'interpréteur DOM ; la
  feature `css-validation` améliore le parsing procédural).
  Non géré (~800 règles sur ~175 000) : HTML filtering `##^…`, `$replace=`,
  `denyallow=`. Les conditionnels uBO `!#if/!#else` sont prétraités par
  SimulNavigator avant le parsing pour ne garder que la branche WebView2 desktop
  (Chromium, sans MV3/Firefox/mobile/filtrage HTML).
- Perf indicative : refonte FlatBuffers 2025 = **−75 % de mémoire** (~45 Mo gagnés sur le
  jeu par défaut ~100 k règles) ; les regex sont compilées à la demande et **jetées**
  après inactivité (politique réglable). À mesurer sur votre machine cible (temps de
  build, taille `.dat`) — chiffres publics récents insuffisants.
- Les alternatives crates.io (`blocklist`, `blokator`, `rustvate`, forks…) sont des outils
  domaine-only ou abandonnés : aucun ne couvre chemins/types/exceptions/cosmétique.

### Listes par défaut (mesuré le 22/12/2026, téléchargement runtime recommandé)

| Liste | URL | Taille | Règles |
|---|---|---|---|
| EasyList | `https://easylist-downloads.adblockplus.org/easylist.txt` | 2,21 Mo | 84 121 |
| EasyPrivacy | `https://easylist-downloads.adblockplus.org/easyprivacy.txt` | 1,46 Mo | 57 147 (99,9 % réseau) |
| Liste FR | `https://easylist-downloads.adblockplus.org/liste_fr.txt` | 0,45 Mo | FR |
| uBlock Ads/Privacy/Unbreak/Quick fixes | `https://ublockorigin.github.io/uAssets/filters/*.txt` | ~1,0 Mo au total | phase 1 optionnelle |

Licences des listes : GPL-3.0 ou CC BY-SA 3.0 (EasyList) — **télécharger à l'exécution**
(+ ETag/304, cache `.txt`, remplacement atomique, garder la dernière bonne liste en cas
d'échec) plutôt qu'embarquer ~5 Mo de textes dans le binaire. `Expires: 4 days` dans les
en-têtes : rafraîchissement quotidien silencieux en fond, bouton manuel avec date affichée.
Le `FilterSet` parse lui-même les métadonnées d'en-tête.

### La voie « moteur maison domaine-only » (pour mémoire)

87,7 % des règles réseau EasyList sont des `||domaine^` nus : un parseur tolérant +
HashSet de suffixes inversés bloque en 2-3 jours l'essentiel du **réseau tiers** (le volume).
Mais : zéro cosmétique (30 % des règles EasyList, et la seule façon de traiter les pubs
first-party/inline), pas d'exceptions `@@`/`domain=` fines → casse accrue. À réserver au
**filet hors-ligne embarqué** (mini-liste de ~15 domaines évidents pour le premier lancement),
pas comme moteur principal.

## 4. Architecture cible pour SimulNavigator

Nouveau module **`src/adblock.rs`** sur le patron `Downloads` (`Rc` + `RefCell`, thread UI,
`bind(&content, ui)`), créé dans `main()` à côté de `downloads` (`main.rs:134`), champ
`adblock: Rc<adblock::Adblock>` dans `Browser`, et `self.adblock.bind(&content, ...)`
dans `initialize()` juste après `bind_tab_navigation`/`bind_lifecycle`/`downloads.bind`
(`main.rs:1925-1928`). Les filtres `WebResourceRequested` sont posés dans `bind()`,
**avant** toute navigation réelle (la page d'accueil intégrée chargée par le builder est
ignorée par le handler : schémas non-http).

```
Adblock (Rc, thread UI)
 ├─ engine: RefCell<Option<Arc<Engine>>>     (ou Engine direct si single-thread)
 ├─ enabled: bool (depuis Preferences)        allowlist: Vec<String> (eTLD+1)
 ├─ top_url: RefCell<String>                   (suivi NavigationStarting)
 ├─ blocked_page: Cell<u32>                    (compteur page, reset par navigation)
 ├─ doc_scripts: RefCell<DocScriptRegistry>    (hôte → id, génération, 6 entrées max)
 └─ lists: état (fichiers cache, ETag, date, nb règles, moteur prêt/erreur)
```

### 4.1 Réseau (phase 0/1)

Dans `bind()` : cast `ICoreWebView2_22` (repli `AddWebResourceRequestedFilter` 2-params
si le cast échoue), filtre `"*"` / `ALL` / `ALL_SOURCES`, handler
`WebResourceRequestedEventHandler` :

1. Ignorer si désactivé, si l'hôte top-level est en allowlist, si `uri` n'est pas
   http(s), ou si c'est le document principal (`rc == Document && uri == top_url`).
2. Mapper le contexte → type adblock : `1→document, 2→stylesheet, 3→image, 4→media,
   5→font, 6→script, 7→xhr, 8→xhr (fetch fusionné), 9→media, 10→xhr (eventsource fusionné),
   11→websocket (ne remonte jamais), 12→other, 13→document, 14→ping, 15/16→other`.
3. `Request::new(uri, top_url, type, méthode)` → `engine.check_network_request(...)`.
   Mode **Standard** par défaut (modèle Brave) : ne bloquer le first-party que via les
   règles « always »/`$important` ; mode **Renforcé** = tout bloquer (risque de casse).
   Le wrapper brave-rust (`check(req, first_party, aggressive)`) est le patron à suivre ;
   valider le comportement exact au spike.
4. Si bloqué : `redirect` présent → décoder le data-URL, `SHCreateMemStream(corps)` +
   `CreateWebResourceResponse(stream, 200, "OK", "Content-Type: …")` ; sinon réponse
   **403 vide**. `args.SetResponse(...)`. Incrément compteur + notification UI **regroupée**
   (même patron que `Downloads::schedule_notify`, ~250 ms).
5. Réinitialiser le compteur à chaque nouvelle navigation dans le handler
   `NavigationStarting` existant (`browser_tabs.rs:358`, quand `navigation_id` change).

### 4.2 Cosmétique (phase 1) puis dynamique (phase 2)

- **Document-start** : à l'amorçage (`navigate_active`) et en filet dans
  `NavigationStarting`, appeler `engine.url_cosmetic_resources(url)` ; construire le JS
  `(function(){ if(location.hostname!==host) return; … CSS hide_selectors …;
  try{ injected_script }catch(e){} })()` ; enregistrer via
  `AddScriptToExecuteOnDocumentCreated` ; stocker l'`id` retourné dans le registre par
  hôte (éviction au-delà de 6 hôtes, `RemoveScriptToExecuteOnDocumentCreated`).
  En mode désactivé/allowlist : ne rien enregistrer (et retirer l'entrée).
- **Dynamique générique** (phase 2) : les règles `##.classe`/`## #id` génériques ne
  s'appliquent que si la classe/id apparaît. Patron Brave : content-script
  `MutationObserver` qui remonte les classes/ids nouveaux à l'hôte (batch + debounce),
  l'hôte répond par `hidden_class_id_selectors(...)` puis `execute_script` injectant un
  `<style>`. ⚠️ **Contrainte de sécurité de votre projet** : le README garantit que « les
  sites visités ne disposent pas de canal IPC vers les commandes Rust ». Si ce canal est
  ajouté en phase 2, il doit être **strictement cantonné** : format préfixé unique
  (`simul-adblock:` + JSON borné classes/ids), jamais d'action autre que cosmétique,
  rate-limit côté hôte. Le pire cas d'un site forgeant le message est de recevoir du CSS
  dans **sa propre page**.
- **Procédural/scriptlets** (phase 2) : `procedural_actions` (JSON) interprétés par le JS
  injecté (`:has-text`, `:upward`, `:remove()`, `:style()`…) — interpréteur minimal à
  écrire ; `injected_script` ne produit rien sans `use_resources()` : fournir un
  `resources.json` **pré-généré hors app** (script Node sur le modèle brave-rust/Brave,
  modules uBO `builtinScriptlets` + dépendances sérialisées) et le **télécharger à
  l'exécution** (scriptlets uBO = GPL-3.0 ; ressources Brave = MPL-2.0). Sans cela, les
  règles `+js`/`$redirect` sont silencieusement inopérantes — point souvent manqué.
  `ParseOptions.permissions` reste à 0 pour les listes utilisateur (scriptlets `trusted-*`
  réservés aux listes « catalogue »).

### 4.3 Listes, cache, mise à jour

- Thread de fond (`std::thread::spawn`, patron `ai.rs`) avec `reqwest` blocking :
  téléchargement HTTPS uniquement, `If-None-Match`/ETag, parsing des métadonnées
  (`! Version:`, `Expires:`), comptage de règles plausible, **remplacement atomique**
  (patron temp+rename de `storage.rs`, hors `write_json` plafonné à 4 Mio — écrire le
  texte brut), conservation de la dernière bonne liste en cas d'échec.
- `data_dir/adblock/` : `easylist.txt`, `easyprivacy.txt`, `liste_fr.txt`,
  `engine-<version-du-crate>.dat` (`Engine::serialize()`), `resources.json` (phase 2),
  `twitch-vaft.js` (script vaft Twitch téléchargé et mis en cache).
  Démarrage rapide par `deserialize()` du `.dat` ; tout échec → reconstruction depuis les
  `.txt` cachés ; première utilisation hors-ligne → mini-liste embarquée de secours.
- Construction de l'`Engine` sur le thread de fond (config `Send` §3) puis bascule sur le
  thread UI via `ui.upgrade_in_event_loop(...)` (patron déjà utilisé dans
  `web_lifecycle.rs`). L'`Engine` est immuable : toute mise à jour = nouvel `Engine`.
- Rafraîchissement quotidien silencieux (bien avant l'expiration de 4 jours), avec backoff.

### 4.4 Préférences et UI (Slint, `browser.slint`)

`src/preferences.rs` (sérialisation par défaut existante + tests à étendre) :

```rust
pub adblock_enabled: bool,        // défaut true
pub adblock_aggressive: bool,     // défaut false (Standard)
pub adblock_allowlist: Vec<String>, // hôtes/eTLD+1 désactivés site par site
pub adblock_lists: Vec<String>,   // ids activés : easylist, easyprivacy, liste_fr, ubo_filters, ubo_quick, ubo_unbreak, ubo_lite…
```

UI minimale (sections **Général**, `browser.slint:615`) : interrupteur global « Bloqueur
de publicités », niveau Standard/Renforcé, compteur « N requêtes bloquées sur cette page »
(remis à zéro à chaque navigation — ne compter que le réseau, jamais le cosmétique, cf.
avertissement uBO), liste des listes avec date de mise à jour + bouton
« Mettre à jour maintenant », exceptions par site (bouton bouclier dans la barre, comme la
clé des identifiants). **Phase 2** : filtres personnalisés en texte libre, listes tierces
par URL, sélecteur « cliquer pour masquer », journal des requêtes bloquées.

Phrase honnête suggérée pour l'UI :

> « Bloqueur intégré : supprime l'essentiel des publicités et traceurs tiers (listes
> EasyList/EasyPrivacy, mises à jour automatiques). Certaines publicités servies par les
> sites eux-mêmes ou intégrées aux vidéos peuvent rester. Si un site ne fonctionne plus,
> désactivez le blocage pour ce site. »

## 5. Plan phasé

| Phase | Contenu | Critère de sortie |
|---|---|---|
| **0 — Spike réseau** (2-4 j) | Dépendance épinglée, `bind()` + filtre `_22`, décision `check_network_request`, réponses 403/stub, EasyList+EasyPrivacy téléchargées/cachées (ETag), mini-liste offline, compteur + interrupteur global (Settings), `Balanced` explicite. Mesurer build/mémoire du moteur sur la machine cible. | Pubs/traceurs tiers bloqués sur sites-tests ; compteur cohérent ; aucun site-test cassé au-delà des allowlists |
| **1 — Cosmétique simple + UX** | `url_cosmetic_resources` en document-start (registre par hôte), Liste FR (+uBO Unbreak/Quick fixes en option), allowlist par site persistée, niveau Standard/Renforcé, dates/refresh des listes, diagnostic `diagnostics/test-adblock.ps1` (patrons existants) | Éléments first-party/inline masqués ; site cassé réparable en 1 clic ; hors-ligne OK |
| **2 — Dynamique + scriptlets** | `MutationObserver` générique (IPC cantonné §4.2), `resources.json` généré/téléchargé, interpréteur procédural minimal, filtres perso + listes tierces, sélecteur d'élément | Couverture proche d'uBO hors limites §6 |

Vérifications **avant** de coder la phase 0 (spike) : compilation MSVC du crate épinglé
sur votre toolchain ; présence de `ICoreWebView2_22` dans les bindings générés de
`webview2-com 0.39` (brave-rust l'utilise avec cette version) ; `SHCreateMemStream` +
format d'en-têtes accepté par `CreateWebResourceResponse` ; course éventuelle entre
l'enregistrement asynchrone du script document-start et la création du document
(flash d'éléments masqués) ; mapping `Fetch→XHR` sur une page de test locale
(vos diagnostics `serve-test-page.ps1` font un bon patron).

## 6. Limites honnêtes (à ne pas promettre)

- **First-party** : une pub servie par le domaine du site lui-même ne peut pas être bloquée
  en réseau sans bloquer le site ; seul le cosmétique la masque — d'où le mode Standard.
- **YouTube / SSAI** : quand la pub est insérée côté serveur **dans le même flux** que la
  vidéo, la bloquer casse la vidéo. Brave lui-même exige des règles expérimentales
  spécifiques, sans garantie. Formuler « peut réduire certaines pubs ; non garanti ».
- **Anti-adblock** : murs « désactivez votre bloqueur », pages blanches, contenu tronqué —
  les contre-règles vivent dans les listes/scriptlets (phases 1-2) ; l'allowlist par site
  est la soupape.
- **Casse SSO/captcha** : documentée chez Microsoft (Edge Strict : « vous pouvez ne pas
  arriver à vous connecter ») et Cloudflare (boucles Turnstile si les scripts du challenge
  sont bloqués). D'où : jamais `Document` principal, mode Standard, allowlist visible.
- **Angles morts WebView2** : WebSocket non intercepté, Fetch/EventSource fusionnés en XHR,
  bug iframes imbriquées (#5765), service workers sans `fetch` réseau invisibles,
  trafic **hors WebView** (WinHTTP natif, autres processus) jamais vu.
- **Vie privée** : le blocage réseau empêche la requête (rien n'est loggué côté distant) ;
  le cosmétique seul ne protège de rien (uBO l'affirme). Cookies first-party et empreinte
  subsistent : ce n'est **pas** un « mode navigation privée » (cohérent avec votre README).
- **Churn du crate** : API et format `.dat` cassants à chaque mineure → épinglage exact,
  cache versionné, montée de version = test dédié.
- **Licences** : crate MPL-2.0 (OK en produit propriétaire) ; listes GPL-3.0/CC-BY-SA
  **téléchargées** à l'exécution (pas redistribuées dans le binaire) avec notices
  d'attribution ; scriptlets uBO GPL-3.0 en phase 2 — à faire valider si diffusion
  commerciale (pas un avis légal).

## 6 bis. Phase 0 implémentée le 22/12/2026

- Nouveau module `src/adblock.rs` (patron `Downloads`) : dépendance `adblock = "=0.14.0"`
  (`default-features = false` + `embedded-domain-resolver`, `full-regex-handling`, donc moteur
  `Send` construit hors thread UI) ; règles parsées en **NetworkOnly** pour la phase 0.
- Réseau : filtre `ICoreWebView2_22` `"*"`/`ALL`/`ALL_SOURCES` (repli 2-params), mapping
  contexte→type, décision `check_network_request`, réponses synthétiques 403 ou stub
  `$redirect` (décodage data-URL), jamais le document principal, modes Standard/Renforcé
  (Renforcé = seuil first-party levé, hors règles `important` toujours appliquées),
  allowlist par site (préférence, pas encore d'UI), compteur par page remis à zéro dans
  `NavigationStarting` (`browser_tabs.rs`), notifications regroupées ~250 ms.
- Listes : EasyList + EasyPrivacy + Liste FR en thread de fond (`reqwest` blocking,
  ETag/Last-Modified, cache `.txt` atomique, dernière bonne liste conservée en cas
  d'échec), chemin rapide par moteur sérialisé `engine-adblock-0.14.0.dat`, mini-liste
  intégrée de secours hors-ligne. Tracking prevention Edge posé explicitement en
  `Balanced` dans `bind()`.
- UI minimale : section *Bloqueur de publicités* dans Settings → Général (interrupteur,
  mode renforcé, statut des listes avec détail par liste, compteur réseau de la page,
  bouton de mise à jour) ; préférences `adblock_enabled`, `adblock_aggressive`,
  `adblock_allowlist`, `adblock_lists` dans `preferences.rs`.
- Mesures (machine Linux de dev, release, listes réelles du 22/12/2026, NetworkOnly) :
  construction du moteur 3 listes ≈ **74 ms**, sérialisation 5,7 Mo en 2 ms,
  désérialisation ≈ 3 ms, décision ≈ 2 µs (bloquée) / 4 µs (propre). La logique de
  décision est couverte par des tests unitaires dans `adblock.rs` (mapping, allowlist,
  data-URL, tiers/first-party, exceptions `@@`, document principal, mini-liste).
- Vérification effectuée : `cargo xwin check --all-targets` (cible MSVC) sans warning ;
  clippy `-D warnings` sans erreur dans les fichiers touchés (un lint pré-existant de
  `src/input.rs:220` apparaît seulement avec clippy 1.100, plus récent que le 1.93 du
  projet). **Reste à valider sur la machine Windows du projet** : `cargo test`, puis
  test GUI (page avec pubs tierces → compteur qui monte, site cassé → désactivation),
  et l'ordre réel d'interception (filtres posés à la création de la WebView2).
- Hors phase 0 (phases 1-2, inchangées) : cosmétique document-start, masquage dynamique
  générique, scriptlets/`resources.json`, UI d'allowlist par site et de listes tierces.

### Phase 1 implémentée le 22/12/2026 (après validation réelle sur la machine cible)

Journal `adblock.log` de l'utilisateur : phase 0 confirmée en réel (152 874 règles,
83 requêtes bloquées sur la seule page `aternos.org`, filtres `_22` acceptés).

- **Cosmétique document-start** (`src/adblock.rs`) : `url_cosmetic_resources(url)` →
  JS injecté via `AddScriptToExecuteOnDocumentCreated` (CSS `display:none!important`
  sur `hide_selectors`, `injected_script` — vide sans ressources, phase 2 — et
  `__simulAdblockProcedural` pour le futur interpréteur). Registre par hôte (6 entrées,
  déduplication par hash, génération anti-course, retrait via
  `RemoveScriptToExecuteOnDocumentCreated`), garde `location.hostname`. Amorçage dans
  `load_active_tab()` (avant `load_url`) + filet dans `NavigationStarting` (redirects).
  Moteur reconstruit en `RuleTypes::All` (réseau + cosmétique) ; les listes uBO
  `ubo_quick`/`ubo_unbreak` sont au catalogue (activées par défaut depuis le
  correctif v5 ci-dessous).
- **UI par site** (Settings → Général, actions immédiates sans « Enregistrer ») :
  boutons « Désactiver/Activer le bloqueur de publicités », « Activer/Désactiver le
  mode renforcé », et **« Désactiver/Réactiver le bloqueur pour le site actuel »**
  (allowlist persistée dans les préférences, entrée = hôte sans `www.`).
- Diagnostic conservé : `adblock.log` (amorçages cosmétiques inclus).
- Reste en phase 2 : masquage générique dynamique (`hidden_class_id_selectors` +
  `MutationObserver`, IPC cantonné), interpréteur procédural, `resources.json`
  (scriptlets + stubs `$redirect`), sélecteur « cliquer pour masquer », listes tierces
  par URL dans l'UI. Les pubs in-stream (YouTube/SSAI) restent hors de portée réseau —
  le cosmétique ne les supprime pas non plus de façon fiable.

### Phase 2 implémentée le 22/12/2026

- **Masquage générique dynamique** : le script document-start installe un
  `MutationObserver` (classes/ids, lots dédupliqués en page et côté hôte) qui envoie
  `SA1:<json borné>` via `window.ipc` (wry). L'hôte valide strictement (préfixe exact,
  ≤ 256 jetons alphanumériques bornés), calcule `hidden_class_id_selectors` avec les
  exceptions du site (`$generichide` respecté), et injecte la feuille résultante dans
  le cadre principal. Les cadres tiers reçoivent le script mais leur réponse CSS
  aboutit dans le cadre principal (les `hidden rules` génériques étant globales, c'est
  utile ; limite documentée). `__saReset` est rappelé quand le vrai moteur remplace
  le secours intégré pour re-signaler les classes déjà vues.
- **Interpréteur procédural minimal** dans le même script (`__saRunProcedural`) :
  opérateurs `css-selector`, `has-text`, `matches-attr`, `matches-css`,
  `min-text-length`, `upward`, `xpath` ; actions hide/remove/style/remove-attr/
  remove-class ; réexécution débattée sur mutation. `matches-path` et
  `matches-css-before/after` sont ignorés (pas d'effet destructeur).
- **Scriptlets** : `resources.json` pré-généré de brave-rust téléchargé à l'exécution
  (même cache ETag que les listes, clé `resources`, 10 Mo max, validé par parsing du
  crate), appliqué via `use_resources` sur les deux chemins (cache `.dat` v3 et
  reconstruction). Sans ressources, les règles `+js`/`$redirect` restent inertes —
  dégradation silencieuse journalisée.
- **Sélecteur d'élément** : bouton Settings → injection du picker (survol = cadre,
  clic = sélecteur CSS construit, Échap = annulation), résultat `SA1P:` validé
  (`hôte##sélecteur`, bornes strictes) puis persisté en préférence
  (`adblock_custom_rules`, 1000 max) et intégré au moteur par reconstruction forcée.
  Boutons d'affichage du compteur et d'effacement des règles personnelles.
- **Listes personnalisées par URL** : champ multiligne dans les Settings (HTTPS
  uniquement, loopback toléré pour les tests, 20 adresses max), téléchargées comme
  les listes du catalogue (id stable = hash de l'URL). Tout changement de listes ou de
  règles force la reconstruction (le `.dat` précédent ne doit plus être resservi).
- **Sécurité** : le README est mis à jour — le canal IPC des pages n'existe que pour
  ce cosmétique cantonné ; aucune commande applicative n'y est accessible. Validation
  phase 2 (machine cible, à confirmer avec le nouvel exe) : journaux
  « cosmétique générique : N sélecteur(s) injecté(s) », « ressources scriptlets
  appliquées : N entrées », picker de bout en bout sur un site à encarts pub.

### Correctifs YouTube + redirections (retour utilisateur, 22/12/2026)

- **YouTube** : les pubs vidéo passaient parce que les règles décisives sont dans
  les *uBlock filters* (scriptlets `set`/`json-prune` sur
  `ytInitialPlayerResponse`/`playerResponse`, `trusted-replace-xhr-response`,
  `truncate` réseau `*_ad_$media` et `initplayback`), absents d'EasyList. La liste
  `ubo_filters` entre dans les listes par défaut (migration transparente des
  préférences existantes) et est parsée avec `PermissionMask::from_bits(1)` — les
  scriptlets `trusted-*` ne sont assemblés qu'avec cette permission, vérifié
  empiriquement (injection 15,9 Ko sans, 24,5 Ko avec). Cache moteur invalidé (v4).
  Les règles `$replace=` restent ignorées par le crate (branches `!#if` non
  évaluées) : le blocage YouTube repose donc sur les scriptlets + réseau, course
  permanente avec les contre-mesures de YouTube et les cookies de détection —
  promesse honnête : *la plupart* des pubs vidéo web desktop, jamais garanti.
- **Sites de streaming (chaînes de redirections pub)** : garde dans
  `NavigationStarting` — une navigation non initiée par l'utilisateur
  (`pending_navigation` absent et navigation différente de la courante) est annulée
  si les listes désignent le document cible (`document_rule_blocked`, même grille
  tiers/important que le réseau) ou si la chaîne dépasse 6 sauts en 5 s ; la saisie
  manuelle d'adresse n'est jamais bloquée. Les `window.open` vers un document
  désigné par les listes ne créent plus d'onglet. Journal : « redirection bloquée »,
  « popup publicitaire supprimée ».

### Correctif YouTube v5 et courses de démarrage (22/12/2026)

- **Cause principale restante** : les règles YouTube actuelles de uBlock sont dans
  *uBlock filters — Quick fixes* (`ubo_quick`), présent au catalogue mais absent des
  listes par défaut et de la migration des préférences existantes. De plus, seuls les
  `ubo_filters` recevaient la permission « trusted » (bit 1) ; les scriptlets
  `trusted-edit-inbound-object`, `trusted-replace-xhr-response`,
  `trusted-replace-fetch-response` (`trusted-rpfr`), `trusted-prevent-dom-bypass`, etc.
  de Quick fixes restaient donc inertes.
- **Listes par défaut** : `easylist`, `easyprivacy`, `liste_fr`, `ubo_filters`,
  `ubo_quick`, `ubo_unbreak`. Les préférences existantes non vides reçoivent les trois
  listes uBlock de confiance manquantes. Ces trois listes sont parsées avec
  `PermissionMask::from_bits(1)`.
- **Conditionnels uBO** : prétraitement `!#if/!#else/!#endif` (booléens `!`, `&&`, `||`,
  parenthèses) pour l'environnement WebView2 desktop : `env_chromium=true`,
  `env_mv3=false`, `env_firefox=false`, `env_safari=false`, `env_mobile=false`,
  `cap_html_filtering=false`, `ext_ubol=false`. Quick fixes prend ainsi les branches
  scriptlets (dont `trusted-replace-xhr-response` et `trusted-rpfr`) au lieu des
  branches `$replace=`/HTML `##^` que le crate ignore. Cache moteur invalidé (v5).
  Vérifié avec les listes réelles du 22/12/2026 : script injecté YouTube watch ≈ 78 Ko,
  contenant `trustedEditInboundObject`, `trustedReplaceXhrResponse`,
  `trustedReplaceFetchResponse`, `trustedPreventDomBypass`, `jsonPruneFetchResponse`,
  `jsonPruneXhrResponse`, `jsonPrune`, `setConstant`, `adjustSetTimeout`,
  `replaceNodeText`.
- **Courses supprimées** :
  1. `AddScriptToExecuteOnDocumentCreated` est attendu de façon synchrone
     (`wait_for_async_operation`, patron wry) avant `load_url` dans `load_active_tab`,
     donc hors callback WebView2. Dans `NavigationStarting`, l'enregistrement reste
     asynchrone : pomper des messages WebView2 depuis ce callback gelait la boucle UI
     (correctif du 22/12/2026 après un gel lors d'une recherche/navigation vers un
     nouveau site).
  2. Le cache `.dat` est désérialisé sur le thread UI dans `start_worker` avant la pose
     du moteur de secours : la première navigation dispose déjà du vrai moteur (le
     worker évite de renvoyer le même cache ; un rebuild réseau reste notifié).
  3. Le moteur de secours réseau seul n'injecte plus de cosmétique. Quand le vrai moteur
     remplace le secours, la page courante est ré-amorcée (script enregistré pour les
     navigations futures + évaluation dans le document déjà ouvert) au lieu d'un simple
     `__saReset` qui ne pouvait rien injecter si le script document-start manquait.
### Correctif ressources scriptlets et `scriptletGlobals` (25/12/2026)

- **Cause principale** : `RESOURCES_URL` pointait vers `normal88/brave-rust`
  (dépôt inaccessible, réponse HTTP 404). Sans `resources.json`, `engine.use_resources`
  n'était jamais appelé, `url_cosmetic_resources().injected_script` restait vide et
  toutes les règles `+js(...)` de YouTube étaient silencieusement inertes.
- **Correctif** : URL épinglée sur la version du crate
  (`https://raw.githubusercontent.com/brave/adblock-rust/v0.14.0/data/brave/brave-resources.json`,
  216 entrées, HTTP 200).
- **Seconde cause** : les scriptlets générés par le crate référencent la globale
  `scriptletGlobals` (utilisée par `safeSelf`) que WebView2 ne fournit pas ; sans elle,
  chaque scriptlet levait `ReferenceError: scriptletGlobals is not defined`, avalé par le
  `try/catch` du script document-start. Le wrapper injecte désormais
  `var scriptletGlobals={};` avant les scriptlets. Cache moteur invalidé (v6).
- **Vérifié hors app (25/12/2026)** : listes réelles + ressources réelles → script
  YouTube watch de 78 012 octets, syntaxe `node --check` valide, exécution sans erreur
  dans un DOM simulé, suppression effective de `adPlacements`/`adSlots` dans des
  réponses `fetch` et `XHR` `youtubei/v1/player` simulées.
- **Limites inchangées** : `$replace=`, HTML filtering `##^`, `denyallow=` restent hors
  du crate ; YouTube peut modifier ses réponses ou ajouter des contre-mesures. Le
  blocage des pubs vidéo repose sur les listes uBlock à jour et leurs scriptlets, sans
  garantie absolue (les pubs purement first-party/SSAI peuvent résister).

### Correctif Spotify et Twitch (31/12/2026)

- **Spotify** : les publicités audio sont servies avec le même flux que les morceaux ;
  les listes EasyList se contentent de `$generichide` et ne bloquent pas les créneaux
  pub. La liste *uBO Lite* (`ubo_lite`, officielle uBlock Origin) entre au catalogue et
  dans les listes par défaut (migration transparente des préférences existantes) ; elle
  fournit les scriptlets `trusted-json-edit-fetch-response` / `trusted-replace-argument`
  qui remplacent les réponses `/track-playback` des pistes `spotify:ad:` par un média
  neutre, ainsi que l'exception média associée. `ubo_lite` est parsée avec
  `PermissionMask::from_bits(1)` comme les autres listes uBlock de confiance.
- **Twitch** : EasyList ne masque que les bannières, pas les pubs vidéo insérées côté
  serveur (SSAI). Le script communautaire *vaft* (fork maintenu `Helli24/TwitchAdSolutions`,
  licence MIT, variante uBlock Origin) est téléchargé et mis en cache comme une liste
  (`twitch-vaft.js`, ETag/Last-Modified, contrôle de taille et de contenu), puis injecté
  document-start sur `twitch.tv` et ses sous-domaines en complément des listes. Il
  bascule le lecteur sur un flux sans pub pendant les coupures. Une nouvelle version
  téléchargée recharge une fois les onglets Twitch ouverts.
- **Cache moteur** : version `v7` pour forcer la reconstruction avec `ubo_lite`.
- **Limites** : `$replace=` et le filtrage HTML restent ignorés par le crate ; le
  contournement Twitch dépend d'un script tiers maintenu hors du dépôt et Spotify comme
  Twitch peuvent modifier leurs réponses à tout moment. En cas de panne, désactiver le
  bloqueur pour le site.

## 7. Sources principales

- Microsoft Learn — *Custom management of network requests* (WebResourceRequested,
  réponses de substitution) : <https://learn.microsoft.com/en-us/microsoft-edge/webview2/how-to/webresourcerequested>
- `ICoreWebView2_22` (filtres avec sources, Runtime 122) : <https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2_22>
- `CoreWebView2WebResourceContext` (Fetch/EventSource fusionnés) : <https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/winrt/microsoft_web_webview2_core/corewebview2webresourcecontext>
- `ICoreWebView2Profile7`/extensions (Runtime 120), spec Extensions : <https://github.com/MicrosoftEdge/WebView2Feedback/blob/main/specs/Extensions.md>
- Tracking prevention (`ICoreWebView2Profile3`, niveaux) : <https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2profile3>
- Issues WebView2Feedback : #1114 (workers), #4303/#685 (WebSocket), #5765 (iframes imbriquées), #3694 (extensions BYO)
- Crate Brave `adblock` 0.14 (docs.rs `Engine`), CHANGELOG, blog mémoire FlatBuffers (−75 %) :
  <https://docs.rs/adblock/latest/adblock/struct.Engine.html>
- Projet de couplage même-stack (wry + webview2-com 0.39 + adblock-rust) — patron
  d'intégration COM/document-start : <https://github.com/normal88/brave-rust> (`src/hooks.rs`, `src/shields.rs`)
- EasyList (listes, licences, cadence) : <https://easylist.to/> · catalogue uBO `assets.json` :
  <https://raw.githubusercontent.com/gorhill/uBlock/master/assets/assets.json>
- Syntaxe des filtres : <https://github.com/gorhill/uBlock/wiki/Static-filter-syntax>,
  <https://kb.adguard.com/en/general/how-to-create-your-own-ad-filters>
- Modèles UX/efficacité : Brave Shields & *Web compat blocking* (Standard vs Aggressive),
  Firefox ETP, Edge Tracking Prevention ; Snyder et al., SIGMETRICS 2020 (*Who Filters
  the Filters*, 90 % des règles réseau EasyList sans hit sur 10 000 sites)
