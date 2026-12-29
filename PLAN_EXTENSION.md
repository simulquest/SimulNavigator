# SimulNavigator — Plan du système d'extensions et de personnalisation de l'interface

> **Statut** : plan révisé (v2) après revue — prêt pour un prototype, pas encore pour l'implémentation complète.
> **Cible** : SimulNavigator 0.4.3+ — Rust édition 2024, Slint 1.15.1 (Winit + Skia), WebView2 via `wry` 0.57, Windows x64.
> **Références** : `README.md`, `PLAN.md`, `docs/interface-slint.md`, `docs/themes.md`, `themes/exemple.json`.

---

## 1. Objectif

Permettre à des extensions (JSON + module JavaScript optionnel) de **redéfinir l'interface** du navigateur et **d'ajouter des fonctionnalités** :

- réorganiser, redimensionner, restyler, masquer les éléments existants ;
- ajouter des boutons, des blocs, des commandes et des interactions ;
- personnaliser les pages : barre d'outils, accueil, onglets, Historique, Téléchargements, Settings, mini-lecteur ;
- changer le fond : couleur, dégradé, image, carrousel d'images.

Une extension peut être **purement déclarative** (JSON seul) ou **enrichie d'un module JS** (mode événementiel uniquement en V1).

---

## 2. Contraintes, choix et non-objectifs

### Contraintes

- **Rendu 100 % Slint** : aucune WebView supplémentaire pour l'interface. La seule WebView reste celle qui affiche les sites.
- **Performance** : l'interface par défaut doit rester identique tant qu'aucune extension n'est active ; aucun appel JS sur le thread de rendu.
- **Accessibilité UIA** : libellés et rôles des composants existants conservés.
- **Rétrocompatibilité** : `themes/exemple.json` et `preferences.json` restent valides.
- **Sécurité** : pas de canal de sortie de données en V1 ; zones intouchables non modifiables.
- **WebView2 est une fenêtre native superposée** : un widget d'extension ne peut pas flotter au-dessus d'une page web ; il vit dans les zones Slint.

### Pourquoi un modèle déclaratif plutôt que `slint-interpreter`

Slint **sait** charger un `.slint` à l'exécution avec la crate `slint-interpreter`. Le choix du modèle déclaratif (scène + catalogue fermé) n'est donc pas une contrainte technique, mais un choix délibéré :

- **contrôle et permissions** : un `.slint` chargé peut dessiner et intercepter n'importe quoi ; le catalogue fermé garantit qu'une extension ne peut pas imiter la barre d'adresse ni recouvrir les zones sensibles ;
- **API stable et versionnée** : on expose des nœuds et des commandes, pas un langage d'interface complet à maintenir compatible ;
- **performance** : pas de compilation de fichiers `.slint` au démarrage ni de composants arbitraires à instrumenter ;
- **accessibilité** : les composants fonctionnels restent les nôtres.

`slint-interpreter` pourra être réévalué plus tard pour des **panneaux personnalisés** (contenu non critique), sans changer le format d'extension.

### Non-objectifs

- Vidéo en arrière-plan, particules, shaders, canvas/WebGL.
- Interface du navigateur en HTML/CSS/JS.
- Compatibilité WebExtensions Chrome/Edge.
- Code natif tiers (DLL Rust) — si besoin un jour, passer par WASM.

---

## 3. Architecture cible

```
src/extensions/
  mod.rs          point d'entrée, chargement au démarrage, cycle de vie
  manifest.rs     ExtensionManifest, Contributions, validation, bornes
  permissions.rs  Permission, accord, contrôle d'accès, zones protégées
  registry.rs     découverte, activation, ordre, extensions.json
  scene.rs        Node, Style, Slot, Scene (nœuds et surcharges)
  slots.rs        résolution des surcharges vers les propriétés Slint
                  (pas de calcul de rectangles pour les composants existants)
  events.rs       bus d'événements et clés d'état
  runtime.rs      rquickjs : worker par extension, mode events
  api.rs          ctx.ui, ctx.tabs, ctx.history, ctx.downloads, ctx.settings,
                  ctx.storage, ctx.commands, ctx.events, ctx.log
  storage.rs      stockage par extension
```

### Couches

```
┌─────────────────────────────────────────────────────────────────────┐
│ Slint : layouts existants conservés (auto, texte, police, DPI gérés  │
│ par Slint) ; propriétés exposées : visible, taille, ordre, style.    │
│ UiNodeRenderer pour les nœuds ajoutés (position libre dans un slot).│
└───────────────▲─────────────────────────────────────────────────────┘
                │ propriétés + callbacks
┌───────────────┴─────────────────────────────────────────────────────┐
│ Rust, thread principal : Browser / BrowserState                     │
│  - slots.rs : applique tokens + surcharges aux propriétés Slint     │
│  - zones protégées : non modifiables, rendues au-dessus              │
│  - bus d'événements events.rs                                       │
│  - registre d'extensions, application des patchs UI                 │
└───────────────▲─────────────────────────────────────────────────────┘
                │ snapshot d'état (lecture) / événements / patchs
┌───────────────┴─────────────────────────────────────────────────────┐
│ Worker JS (rquickjs) par extension active — mode events uniquement  │
└─────────────────────────────────────────────────────────────────────┘
```

### Emplacements

- Extensions : `%LOCALAPPDATA%\SimulNavigator\extensions\<id>\` (via `storage::data_directory()`, compatible `SIMUL_NAVIGATOR_DATA_DIR`).
- État (activé, ordre, permissions accordées) : `extensions.json` (écriture atomique via `storage.rs` / `background_save.rs`).
- Données par extension : `extensions-data/<id>/` (borné).

---

## 4. Modèle d'interface (révisé)

### 4.1 Principe : on garde les layouts Slint

**Aucun calcul de rectangles absolus pour les composants existants.** Les `HorizontalLayout`, `VerticalLayout`, tailles `auto`, élasticité et tailles préférées restent gérés par Slint, qui connaît le texte, la police et le DPI. `slots.rs` ne fait que **poser des propriétés** sur les composants existants :

- `visible` (bool) ;
- taille : `min-width` / `preferred-width` / `max-width`, idem hauteur, en longueurs Slint ;
- ordre : réordonnancement dans le layout parent (indice ou relation `after` / `before`) ;
- style : couleurs, rayon, bordure, ombre, police, icône, texte ;
- `enabled`.

Le **positionnement libre** (ancre, `x`/`y`, `width`/`height` en px ou %) est réservé aux **nœuds ajoutés** par les extensions, dessinés par `UiNodeRenderer` à l'intérieur d'un slot dédié. Un nœud ajouté ne peut pas se placer dans un layout existant au milieu des composants natifs : il vit dans un slot d'insertion (ex. `toolbar.extra`, `home.extra`, `downloads.extra`) ou dans un slot overlay propre à la page.

### 4.2 Ids stables

Format `<zone>.<élément>` :

- **Barre** : `toolbar`, `toolbar.capsule-nav`, `toolbar.capsule-address`, `toolbar.capsule-views`, `nav.back`, `nav.forward`, `nav.reload`, `nav.home`, `nav.tabs-toggle`, `address`, `engine`, `toolbar.star`, `toolbar.md`, `toolbar.key`, `toolbar.loading`, `app.browser`, `app.history`, `app.downloads`, `app.settings`.
- **Onglets** : `tabs.panel`, `tabs.header`, `tabs.list`, `tabs.row`, `tabs.add`, `tabs.groups`.
- **Accueil** : `home.greeting`, `home.shortcuts`, `home.shortcut-tile`, `home.recent`, `home.recent-row`, `home.add-dialog`.
- **Historique** : `history.title`, `history.filter`, `history.list`, `history.row`, `history.clear`.
- **Téléchargements** : `downloads.title`, `downloads.directory`, `downloads.list`, `downloads.row`, `downloads.progress`.
- **Settings** : `settings.rail`, `settings.section.general`, `settings.section.adblock`, `settings.section.permissions`, `settings.section.appearance`, `settings.section.shortcuts`, `settings.section.videos`, `settings.section.ai`, `settings.section.passwords`, `settings.section.extensions`, `settings.option.<clé>`.
- **Mini-lecteur** : `media.bar`, `media.play`, `media.progress`, `media.volume`, `media.rate`, `media.fullscreen`, `media.close`.
- **Fond** : `background`.

Ids documentés dans `docs/extensions/ids.md`. Un id inconnu est ignoré avec avertissement. Les ids de la barre sont figés en phase 3 (seule page traitée à ce moment-là) ; ceux des autres pages sont définis page par page, au moment où chacune est ouverte aux extensions.

### 4.3 Surcharges

```json
{
  "toolbar": { "height": 56, "gap": 6 },
  "toolbar.star": { "visible": false },
  "address": { "preferred-width": "62%", "height": 36, "radius": 18 },
  "downloads.row": { "preferred-height": 56, "radius": 14 }
}
```

Priorité : défauts < thème personnalisé < extensions (ordre du registre) < réglages utilisateur explicites. Une surcharge ne peut porter que sur des propriétés autorisées pour le nœud (ex. pas de `text` sur un bouton système dont le libellé est une chaîne d'accessibilité).

### 4.4 Zones intouchables (sécurité)

Une extension **ne peut jamais** masquer, déplacer, redimensionner, restyler, remplacer, recouvrir ou imiter :

- la **barre d'adresse** (capsule adresse + champ + moteur) ;
- **Settings → Autorisations** (section permissions) ;
- **Settings → Extensions** et le bouton **« Revenir à l'interface par défaut »** ;
- la page **Settings** dans son ensemble en tant que point d'accès (elle reste toujours atteignable) ;
- les **fenêtres de consentement** et de dialogue de sécurité.

Mise en œuvre :

- liste `PROTECTED_IDS` dans `permissions.rs` ; toute contribution ciblant un id protégé est **rejetée à la validation** (erreur visible dans Settings → Extensions) ;
- les slots protégés ne sont pas exposés : aucune insertion de nœud ajouté à l'intérieur ni au-dessus ;
- les zones protégées sont rendues **au-dessus** des nœuds ajoutés (z maximal non contournable) ;
- les nœuds ajoutés ne peuvent pas utiliser un id réservé ni un préfixe réservé (`core.*`) ;
- les commandes et raccourcis ne peuvent pas réutiliser un nom ou une combinaison réservés ;
- les images (icônes, fonds) sont **locales au dossier de l'extension** : aucune URL `http(s)` (pas de fuite par chargement d'image) ;
- un nœud ajouté ne peut pas être placé en overlay plein écran au-dessus de la chrome.

### 4.5 Catalogue de nœuds ajoutés (V1, fermé)

`rectangle`, `text`, `image`, `button`, `input`, `toggle`, `separator`, `spacer`, `list` (liste simple liée à une source : onglets, historique, téléchargements…). Chaque nœud interactif déclare une **action** : commande intégrée (`open-downloads`, `toggle-theme`…) ou commande enregistrée par l'extension. Propriétés dynamiques modifiables par JS : `visible`, `enabled`, `text`, `color`.

### 4.6 Tokens de style

`Design` (`design.slint`) expose tous les tokens : couleurs, rayons, épaisseurs, ombres, polices et tailles, espacements, opacité du verre, icônes remplaçables (hors icônes des zones protégées). `theme.rs` passe en v2 : le format actuel (6 couleurs + nom) reste valide ; les nouveaux champs sont optionnels.

### 4.7 Fond

Nœud dédié `background` : `solid`, `gradient` (linéaire/radial, angle), `image` (`slint::Image::load_from_path`, `cover`/`contain`/`stretch`, voile `dim`), `carousel` (liste d'images, intervalle, fondu, voile). Images locales à l'extension, formats PNG/JPEG, taille bornée. Le mode « Interface légère » reste respecté (pas de halos ni d'animations).

---

## 5. Format d'extension

### 5.1 Arborescence

```
mon-extension/
  extension.json
  main.js
  icons/livre.svg
  wallpapers/1.jpg
```

### 5.2 Manifeste `extension.json`

```json
{
  "id": "moi.onglets-actifs",
  "name": "Onglets actifs",
  "version": "1.0.0",
  "apiVersion": 1,
  "permissions": ["ui.layout", "ui.elements", "tabs.read", "tabs.manage", "commands", "events"],
  "contributes": {
    "tokens": { "accent": "#7cc8ff", "radius": 14 },
    "background": {
      "type": "carousel",
      "images": ["wallpapers/1.jpg", "wallpapers/2.jpg"],
      "interval_ms": 8000,
      "dim": 0.3
    },
    "layout": {
      "toolbar": { "height": 56, "gap": 6 },
      "toolbar.star": { "visible": false },
      "toolbar.compteur": {
        "kind": "button", "slot": "toolbar.extra", "after": "toolbar.md",
        "title": "Onglets", "command": "onglets.suivant"
      }
    },
    "elements": [
      { "id": "home.note", "slot": "home.extra", "kind": "text", "text": "Bonne lecture !", "size": 12 }
    ],
    "commands": [{ "id": "onglets.suivant", "title": "Onglet suivant" }],
    "scripts": { "main": "main.js" }
  }
}
```

Règles de validation :

- `id` : `^[a-z0-9][a-z0-9._-]{1,63}$`, unique ; `name`, `version` bornés.
- `apiVersion` obligatoire ; version non supportée → refus avec message clair.
- `permissions` : inconnues refusées ; chaque contribution contrôlée contre les permissions et contre `PROTECTED_IDS`.
- Bornes : manifeste 64 Ko, script 1 Mio, image 4 Mio, extension 16 Mio.
- Toute erreur → extension ignorée/désactivée avec message dans Settings → Extensions ; jamais de crash.
- Pas de champ `reactive` en V1 : les mises à jour dynamiques passent uniquement par le JS mode `events`.

### 5.3 Module JS

`main.js` exporte `activate(ctx)` (obligatoire) et `deactivate(ctx)` (optionnel).

```js
export function activate(ctx) {
  const sync = () => ctx.ui.set("toolbar.compteur", { title: ctx.tabs.count() + " onglets" });
  ctx.events.on("tabs.changed", sync);
  ctx.events.on("ready", sync);

  ctx.commands.register("onglets.suivant", () => {
    const tabs = ctx.tabs.list();
    if (tabs.length < 2) return;
    const index = tabs.findIndex((t) => t.active);
    ctx.tabs.select(tabs[(index + 1) % tabs.length].id);
  });
}
```

- `ready` est émis quand le snapshot initial est disponible ; l'extension s'y synchronise.
- Le JSON fixe les valeurs par défaut ; le JS les corrige ensuite (`visible`, `text`, `enabled`, `color`).
- Un handler qui lève une exception est journalisé et isolé ; l'interface garde la dernière valeur valide.

---

## 6. API hôte et permissions (révisé)

### 6.1 Fermeture du trou d'exfiltration

Un `tabs.open(url)` combiné à n'importe quelle permission de lecture permettait d'envoyer des données à un site tiers (URL avec paramètres), sans permission réseau. En V1 :

- **aucune API ne permet d'ouvrir une URL arbitraire** : pas de `tabs.open`, pas de `tabs.navigate`, pas de `ctx.net` ;
- les commandes intégrées qui naviguent n'acceptent que des cibles fixes ou des entrées de l'historique/onglets existants, sans composition d'URL libre ;
- **aucune image ni ressource distante** n'est chargée depuis une extension (icônes/fonds locaux uniquement) ;
- `settings.write` **n'existe pas en V1** (l'extension configure via `tokens`/`layout` et stocke son état via `ctx.storage`) ;
- `settings.read` est limité à une **liste blanche** : `theme_index`, `lightweight_ui`, `hide_on_sites`, `hide_on_videos`, `persistent_tabs`, `adblock_enabled` (lecture seule). Exclus : endpoint/modèle IA, clés, chemins, identifiants, jetons.
- En V2, l'ouverture d'URL arbitraire sera une permission explicite (`network`) avec avertissement au consentement ; `settings.write` aura sa propre liste blanche (jamais : permissions, adblock, IA, identifiants, navigateur par défaut).

### 6.2 API V1

| Namespace | Fonctions | Permission |
|---|---|---|
| `ctx.ui` | `set(id, props)`, `show(id)`, `hide(id)`, `setVisible(id, bool)`, `node(id)` — sur nœuds ajoutés et nœuds non protégés | `ui.layout` / `ui.elements` |
| `ctx.tabs` | `count()`, `active()`, `list()` | `tabs.read` |
| `ctx.tabs` | `select(id)`, `close(id)` | `tabs.manage` |
| `ctx.history` | `count()`, `search(query)` | `history.read` |
| `ctx.history` | `clear()` | `history.control` |
| `ctx.downloads` | `count()`, `list()` | `downloads.read` |
| `ctx.downloads` | `cancel(id)`, `openFolder()` | `downloads.control` |
| `ctx.settings` | `get(key)` (liste blanche) | `settings.read` |
| `ctx.storage` | `get(key)`, `set(key, value)`, `remove(key)` | `storage` |
| `ctx.commands` | `register(id, fn)`, `execute(id)` | `commands` |
| `ctx.events` | `on(name, fn)`, `off(name, fn)` | `events` |
| `ctx.log` | `info`, `warn`, `error` (console Settings → Extensions) | — |

`tabs.manage` ne permet ni navigation ni modification d'URL. Un `tabs.close` peut faire perdre des données non enregistrées : signalé dans l'écran de consentement.

### 6.3 Permissions V1

`ui.layout`, `ui.elements`, `ui.background`, `tabs.read`, `tabs.manage`, `history.read`, `history.control`, `downloads.read`, `downloads.control`, `settings.read`, `storage`, `commands`, `events`.

Réservées V2, accord explicite : `network`, `pages.script`, `pages.style`, `settings.write`, `clipboard`, `notifications`, `tabs.open`.
**Jamais exposés** : coffre d'identifiants, clé API IA, jetons OAuth, dossier de téléchargement.

### 6.4 Événements V1

`ready`, `tabs.changed`, `tabs.navigated`, `tab.closed`, `history.changed`, `downloads.changed`, `settings.changed`, `ui.click` (nœud ajouté), `command.executed`, `theme.changed`.

---

## 7. Runtime JavaScript

- **Moteur** : `rquickjs` (QuickJS) **sous réserve du prototype MSVC** — le README de `rquickjs` classe le support MSVC par QuickJS comme expérimental. Le prototype (phase 0) doit compiler, exécuter un module, un worker et un appel async sous MSVC avant de s'engager. Plans de repli : QuickJS compilé via `cc`/clang-cl, ou **Boa** (pur Rust, plus lourd/lent).
- **Isolation** : un contexte et un **thread worker** par extension active ; l'interface n'est jamais bloquée.
- **Snapshot d'état** : `Arc<RwLock<StateSnapshot>>` en lecture seule (onglets, historique, téléchargements, réglages autorisés, nœuds UI), mis à jour par le thread principal.
- **Mode unique en V1 : `events`**. Pas de bindings, pas de suivi de dépendances, pas de scheduler — le JS pousse les changements via `ctx.ui.set` / `show` / `hide` quand un événement l'exige.
- **Retour vers l'UI** : patchs `{id, propriété, valeur}` appliqués via `slint::invoke_from_event_loop`, uniquement si la valeur change.
- **Limites** : temps par handler, mémoire, taille de stockage ; handler fautif isolé, journalisé, désactivé après échecs répétés.
- **Cycle de vie** : inactive → aucun contexte, coût nul ; activation → worker + `activate` ; désactivation → `deactivate` + arrêt ; rechargement à chaud (dev) → recréation.
- **Mode sans échec** : `--safe-mode` (ou touche maintenue) ignore toutes les extensions ; retour au layout par défaut si un layout est invalide.
- **Évolution V2 possible** : mode `bindings` (déclaratif réactif avec suivi de dépendances) pourra être ajouté sans casser les extensions `events`.

---

## 8. Gestion dans le navigateur

- **Settings → Extensions** (zone protégée) : liste (nom, version, état, erreurs), activer/désactiver, ordre, permissions demandées/accordées, console, recharger (dev), ouvrir le dossier.
- **Consentement** : à la première activation, écran listant les permissions avec leur portée.
- **Installation V1** : copie manuelle d'un dossier dans `extensions/` (import ZIP optionnel).
- **Retour aux défauts** : bouton dans Settings → Extensions et `--safe-mode`.

---

## 9. Feuille de route (révisée)

Principe : **on ne refait pas toutes les pages avant d'avoir une extension réelle**. Chaque étape livre quelque chose de visible ou de vérifiable, et les pages suivantes ne sont ouvertes que lorsqu'une extension les réclame.

**Prérequis — refonte du style.** La refonte visuelle (habillage « verre liquide ») doit être faite **avant la phase 0**, car l'interface actuelle devient la référence des ids, du layout par défaut et des tests de non-régression. *État dans le dépôt lu : la refonte v0.4.3 (verre liquide, six thèmes, interface légère) semble déjà en place ; à confirmer avant de démarrer.*

| Étape | Contenu | Critère de sortie |
|---|---|---|
| **0. Prototype jetable** (spike non fusionné, ou derrière feature flag) | (a) `rquickjs` sous MSVC : compiler, exécuter un module, un worker, un appel async ; (b) barre d'outils pilotée par données : un bouton masqué, un déplacé, un ajouté via un JSON en dur | décision runtime prise ; approche « propriétés Slint + nœuds ajoutés » validée ; rien d'autre n'est touché |
| **1. Tokens + fonds** | `Design` enrichi, `theme.rs` v2 rétrocompatible ; fond uni, dégradé, image, carrousel | thème JSON actuel toujours valide ; fond image/carrousel visible |
| **2. Manifeste, registre, sans échec** | `manifest.rs`, `registry.rs`, `permissions.rs` (dont zones protégées), `storage.rs`, Settings → Extensions, consentement, `--safe-mode` | une extension JSON-only (tokens + fond) s'installe, s'active, se désactive |
| **3. Barre d'outils personnalisable, seule** | ids de la barre, surcharges `visible`/taille/ordre/style, slots d'insertion, zones protégées appliquées, layout barre par défaut en JSON, tests de non-régression UIA | `exemples/barre-compacte` (JSON seul) fonctionne ; barre par défaut identique |
| **4. JS mode `events` + vrai exemple** | `runtime.rs`, worker, snapshot, `ctx.*` V1, console, rechargement à chaud | `exemples/onglets-actifs` (bouton + compteur + commande) fonctionne ; un handler en erreur ne casse rien |
| **5. Autres pages, une par une** | chaque page reçoit ses ids, son layout par défaut JSON et ses tests au moment où une extension réelle en a besoin. Ordre indicatif : accueil, panneaux (Historique, Téléchargements), Settings, onglets, mini-lecteur | chaque page reste identique par défaut ; une extension d'exemple par page |
| **6. V2 (plus tard)** | `network`, `pages.script`, `pages.style`, `settings.write` (liste blanche), OAuth ; mode `bindings` optionnel ; **extension Gmail de démonstration** (après suppression effective du module Email du cœur) | le modèle porte une vraie fonctionnalité réseau |

### Extensions d'exemple V1

- `exemples/theme-crepuscule` : JSON seul (tokens + fond image).
- `exemples/barre-compacte` : JSON seul (layout barre, boutons masqués/déplacés).
- `exemples/fond-carrousel` : JSON seul (carrousel d'images).
- `exemples/onglets-actifs` : JSON + JS `events` (bouton ajouté, compteur dynamique, commande `tabs.select`/`tabs.close`).
- *(V2)* `exemples/gmail` : panneau, Settings, OAuth, réseau — test de validation de l'API fonctionnelle.

---

## 10. Tests et validation

- **Tests unitaires Rust** : validation de manifeste (bornes, ids, permissions, zones protégées, version), priorités de surcharge, `settings.read` en liste blanche, stockage, migration thème v1 → v2.
- **Tests d'intégration** : chargement d'une extension d'exemple, application des surcharges, refus d'une surcharge sur zone protégée, désactivation propre, `--safe-mode`.
- **Non-régression** : `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`, puis les scripts Windows `diagnostics/test-*.ps1` (UIA, onglets, téléchargements, historique, préférences, web lifecycle).
- **Performance** : comparer démarrage et CPU/RAM sans extension et avec une extension active ; vérifier qu'aucune extension inactive ne crée de worker.
- **Documentation** : `docs/extensions/` (manifeste, API, ids, permissions, exemples, migration des thèmes).

---

## 11. Risques et parades

| Risque | Parade |
|---|---|
| `rquickjs` ne compile pas proprement sous MSVC | prototype en phase 0 ; repli QuickJS via `cc`/clang-cl ou Boa |
| Layout d'extension cassé | layouts Slint conservés, bornes min/max, validation, mode sans échec, retour aux défauts |
| Exfiltration de données | pas d'ouverture d'URL libre ni de ressource distante en V1 ; `settings.read` en liste blanche ; `settings.write` absent en V1 |
| Phishing / imitation de la chrome | zones intouchables rejetées à la validation, slots non exposés, rendu au-dessus des nœuds ajoutés |
| JS bloque ou plante | worker dédié, limites de temps/mémoire, isolation des erreurs, désactivation automatique |
| Refonte de toutes les pages avant la première extension | feuille de route réordonnée : barre seule, puis une page à la fois à la demande |
| Régression de l'interface par défaut | layout par défaut en JSON par page + tests UIA de non-régression |
| Taille du binaire | QuickJS ~1 Mo, acceptable ; feature Cargo si besoin |
| Compatibilité des thèmes existants | `theme.rs` v2 accepte le format v1 tel quel |

---

## 12. Décisions verrouillées

1. Rendu 100 % Slint, aucune WebView d'interface, pas de vidéo ni de particules en fond.
2. Les layouts Slint existants sont conservés : une extension agit sur visibilité, taille, ordre et style ; le positionnement libre est réservé aux nœuds ajoutés.
3. Zones intouchables : barre d'adresse, Settings → Autorisations, Settings → Extensions, bouton de retour aux défauts.
4. Format : JSON déclaratif + module JavaScript optionnel ; **mode `events` uniquement en V1** (le mode `bindings` est reporté).
5. Runtime : `rquickjs` (QuickJS) sous réserve du prototype MSVC de la phase 0.
6. Permissions V1 sans canal de sortie de données : pas de navigation libre, pas de réseau, `settings.read` en liste blanche, pas de `settings.write`.
7. Feuille de route : prototype → tokens/fonds → registre → barre seule → JS events → autres pages une par une.
8. Refonte du style à faire (ou confirmer faite) avant la phase 0 ; le module Email est retiré du cœur et sert d'exemple cible V2.
