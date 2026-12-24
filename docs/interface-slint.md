# SimulNavigator — Structure de l’interface graphique (Slint)

> **But de ce document** : décrire de façon exhaustive l’interface graphique actuelle de SimulNavigator (framework **Slint**, pas « Slim ») pour qu’une autre IA ou un développeur puisse la **restyler** sans casser le comportement, et pour que la nouvelle version reste **réutilisable** avec le code Rust existant.
>
> **Source de vérité** : les fichiers `src/ui/*.slint` et les raccordements Rust (`src/main.rs`, `src/browser_tabs.rs`, `src/credential_ui.rs`, `src/email_ui.rs`, `src/input.rs`). Les captures `diagnostics/restyle-*.png` montrent une **version antérieure** de l’habillage (ex. moteur DuckDuckGo, ancien texte d’aide IA) : elles servent uniquement d’indication visuelle.
>
> **Date de rédaction** : 23 décembre 2026 — état du dépôt à cette date.

---

## 0. Résumé opérationnel pour l’IA qui va restyler

- **Stack** : Rust (édition 2024, MSVC Windows), **Slint 1.15.1** (backend Winit, renderer Skia), `slint-build`, WebView2 via `wry` 0.57.
- **Langue de l’interface** : français (quelques libellés historiques en anglais : `Settings`, `DevTools`).
- **Périmètre à modifier pour un restyle** : en priorité `src/ui/design.slint`, `src/ui/browser.slint`, `src/ui/home.slint`, `src/ui/tabs.slint`, `src/ui/assistant.slint`, `src/ui/find.slint`, `src/ui/credentials.slint`, `src/ui/email.slint`, `src/ui/icons/*.svg`.
- **À ne jamais renommer ni supprimer** : composants exportés, globales exportées, structures exportées, propriétés, callbacks, fonctions publiques et champs de structures (le Rust s’y raccorde par nom, en kebab-case → snake_case). Voir §7 pour le contrat complet.
- **Contraintes structurantes** :
  1. La page web est une **fenêtre native WebView2 superposée** par le Rust sous la barre d’outils (`TOOLBAR_HEIGHT = 76.0` dans `src/main.rs`) et à droite du panneau d’onglets (`sidebar-width`). On ne peut pas dessiner d’overlay Slint par-dessus la page web : le mini lecteur réserve donc 64 px sous la WebView, et l’aperçu d’onglet est une fenêtre séparée.
  2. Les fenêtres Suggestions, Aperçu d’onglet, Assistant IA, Recherche dans la page et Identifiants sont des **fenêtres Slint séparées**, pas des panneaux.
  3. Chaque fenêtre doit garder les globales `Design` et `Palette` (le Rust règle `Design.lightweight` et `Palette.color-scheme` sur chacune).
  4. Le mode `lightweight` (Interface légère) doit désactiver animations, transparences et halos.
  5. Les listes longues utilisent `ListView` avec répéteur direct `for` (virtualisation).
  6. Accessibilité UIA préservée (rôles, `accessible-label`, `accessible-action-default`) : les diagnostics Windows s’en servent.
- **Validation** : la compilation complète est **Windows uniquement** (crates `wry`/`windows`). Sur Linux, faire une vérification statique du contrat (§8) ; sur Windows : `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, puis les scripts `diagnostics/test-*.ps1`.

---

## 1. Vue d’ensemble

SimulNavigator est un navigateur de bureau Windows :

- **Slint** dessine la barre d’outils, l’accueil, l’historique, les téléchargements, Settings, Email, le panneau d’onglets, le mini lecteur multimédia et cinq fenêtres secondaires (Suggestions, Aperçu, Assistant, Recherche, Identifiants).
- **WebView2** (enfant natif de la fenêtre principale) affiche les sites, uniquement quand l’onglet actif est `0` (Navigateur) et qu’une URL est chargée.
- Le reste (favoris, historique, onglets, IA, Gmail, coffre DPAPI…) est en Rust et alimente les propriétés/modèles Slint.

### Arbre des fichiers UI

| Fichier | Rôle | Exports principaux |
| --- | --- | --- |
| `build.rs` | Compile `src/ui/browser.slint` via `slint_build::compile`, embeds `app.rc`/`app.manifest`, réserve 8 Mio de pile MSVC (`/STACK:8388608`) pour les constructeurs Slint | — |
| `src/ui/browser.slint` | **Point d’entrée** : fenêtre principale, `SuggestionsWindow`, `TabPreviewWindow`, mini lecteur, composants privés `NavButton`, panneaux Historique/Téléchargements/Settings, instanciation `EmailPanel`, ré-exports | `Design`, `Palette`, `BrowserWindow`, `SuggestionsWindow`, `TabPreviewWindow`, `HistoryRow`, `SuggestionRow`, `DownloadRow`, `AssistantWindow`, `FindWindow`, `CredentialsWindow`, `CredentialRow`, `EmailService`, `EmailLabelRow`, `EmailMessageRow`, `EmailAttachmentRow`, `TabTreeRow`, `SiteRow` |
| `src/ui/design.slint` | Design system : global `Design`, fond ambiant, bouton commun | `Design`, `AmbientBackground`, `DesignButton` |
| `src/ui/home.slint` | Accueil Slint (remplace l’ancienne page HTML) | `SiteRow`, `HomePanel` |
| `src/ui/tabs.slint` | Panneau latéral des onglets/catégories | `TabTreeRow`, `BrowserTabPanel` |
| `src/ui/find.slint` | Fenêtre « Rechercher dans la page » (Ctrl+F) | `FindWindow` |
| `src/ui/assistant.slint` | Fenêtre « Assistant IA » (Ctrl+I / Settings) | `AssistantWindow` |
| `src/ui/credentials.slint` | Fenêtre Identifiants + champ mot de passe sûr | `CredentialRow`, `PasswordEdit`, `CredentialsWindow` |
| `src/ui/email.slint` | Panneau Email Gmail complet (global `EmailService` + sous-vues) | `EmailLabelRow`, `EmailMessageRow`, `EmailAttachmentRow`, `EmailService`, `EmailPanel` |
| `src/ui/icons/*.svg` | 12 icônes monochromes (colorisées par `colorize`) + 12 logos de marques | — |
| `src/ui/home.html` | Document de remplacement (`load_html(HOME_HTML)`) pour quitter un site dans une WebView existante. L’accueil visible est dessiné par Slint. | — |
| `src/ui/credentials-form.js` | Helper JS injecté dans la page pour lire/remplir un formulaire — **pas de l’UI** | — |

### Fichiers Rust liés à l’UI

| Fichier | Responsabilité UI |
| --- | --- |
| `src/main.rs` | Crée `BrowserWindow`, `AssistantWindow`, `FindWindow`, `SuggestionsWindow`, `TabPreviewWindow`, `CredentialsWindow` ; initialise modèles et préférences (dont autorisations médias et onglets persistants) ; raccorde la majorité des callbacks ; gère `active-tab`, thème, mode léger, visibilité WebView, position des suggestions, taille de fenêtre |
| `src/browser_tabs.rs` | Panneau d’onglets (`refresh_tabs`), `layout_content` (bornes WebView), onglets persistants et captures d’aperçu, `toggle_markdown`, chargement des onglets |
| `src/media.rs` | Autorisations micro/caméra/capture, détection vidéo/audio, états et commandes du mini lecteur |
| `src/credential_ui.rs` | Callbacks `BrowserWindow` du coffre (onglet Settings) et callbacks de `CredentialsWindow` |
| `src/email_ui.rs` | Contrôleur Gmail : alimente la global `EmailService` et raccorde tous ses callbacks |
| `src/input.rs` | Raccourcis clavier (barre + WebView) → `ui.invoke_action(code)` |
| `src/ui_models.rs` | `update_rows` : mise à jour différentielle des `VecModel` (évite de recréer les listes) |
| `src/presentation.rs` | Salutation horaire, dates relatives, apparence des sites (domaine, initiale, marque 1–12, teinte) |
| `src/web_lifecycle.rs` | Visibilité de la WebView, plein écran, suspension des pages cachées |

### Schéma des couches (fenêtre principale)

```
┌──────────────────────────────────────────────────────────────────────┐
│ BrowserWindow (Slint, 1100×760 par défaut, min 640×420, Segoe UI 13)│
│                                                                      │
│  toolbar (76 px si visible, sinon 0 : marge 16, capsule 44, marge 16)                                 │
│  ┌ ligne unique (y=6, h=36) ──────────────────────────────────────┐  │
│  │ Onglets ← → ↻ ⌂ │ [ G/B adresse … ★ ] │ MD │ clé │ vues       │  │
│  └────────────────────────────────────────────────────────────────┘  │
│  barre de chargement 2 px en bas si loading                        │
├───────────────┬──────────────────────────────────────────────────────┤
│ BrowserTab    │  Zone de contenu (y = toolbar-height)                │
│ Panel (zone 248 px, verre 216 px) │  selon active-tab :                                  │
│ visible si    │   0 + is-home  → HomePanel (Slint)                   │
│ active-tab=0  │   0 + page     → WebView2 native (recouvre Slint)    │
│ et tabs-      │   1             → panneau Historique                 │
│ visible et    │   3             → panneau Settings (8 sections)      │
│ toolbar-      │   4             → panneau Téléchargements            │
│ visible       │   5             → EmailPanel (Gmail)                 │
│               │   2             → jamais stocké : ouvre AssistantWindow
└───────────────┴──────────────────────────────────────────────────────┘
```

### Fenêtres secondaires (créées une fois dans `main.rs`, fermeture = `HideWindow`)

| Fenêtre | Ouverture | Taille préférée / min | Contenu |
| --- | --- | --- | --- |
| `SuggestionsWindow` | Frappe dans le champ d’adresse (liste historique + onglets) | 420×148 / 220×36, **sans cadre** | Liste de 5 lignes max, alignée sous le champ d’adresse |
| `TabPreviewWindow` | Survol d’un onglet | 320×238 / 220×150, **sans cadre** | Miniature en mémoire, titre et adresse |
| `AssistantWindow` | `select_tab(2)` (raccourci IA, bouton « Ouvrir l’assistant ») | 620×700 / 460×480 | Conversation IA + saisie |
| `FindWindow` | Action `8` (Ctrl+F configurable) | 400×160 / 360×160 | Recherche dans la page |
| `CredentialsWindow` | Bouton 🔑 de la barre (action `show-credentials`) | 600×640 / 440×500 | Coffre du site courant |

Les fenêtres utilisent Segoe UI. Les suggestions et l’aperçu ont un fond `Design.surface` et sont créés sans activation initiale pour préserver la saisie et le survol. Les autres fenêtres utilisent `AmbientBackground`.

---

## 2. Design system actuel (`design.slint`)

### 2.1 Global `Design`

```slint
export global Design {
    in property <bool> lightweight: false;
    out property <bool> dark: Palette.color-scheme != ColorScheme.light;
    out property <color> surface: …;
    out property <color> panel: …;
    out property <color> field: …;
    out property <color> foreground: …;
    out property <color> muted: …;
    out property <color> border: …;
    out property <color> hover: …;
    out property <color> accent: …;
}
```

| Jeton | Sombre (`dark == true`) | Clair | Remarque |
| --- | --- | --- | --- |
| `surface` | `#08150e` | `#eef8f1` | Fond du thème Menthe par défaut |
| `panel` | `#ffffff12` | `#ffffffb8` | Opaque en mode léger |
| `field` | `surface.brighter(90%)` | `#ffffff` | Champs, boutons secondaires |
| `foreground` | `#eef3ff` | `#161b2e` | Texte principal |
| `muted` | `#b3bbc0` | `#535c62` | Texte secondaire |
| `border` | `#ffffff24` | `#1b23401f` | Bordures fines |
| `hover` | `surface.mix(accent, 80%)` | idem | Survol / focus |
| `accent` | `#8dffb5` | `#0b7a4b` | Accent du thème Menthe |

**Points importants :**

- `Design.dark` est dérivé de `Palette.color-scheme`. `toggle_theme()` synchronise la palette des six fenêtres et les WebViews chargées.
- `apply_visual_options()` applique le mode léger et le thème aux six fenêtres. `theme-index` désigne une des six palettes intégrées. `custom-theme` active les six couleurs du [thème importé](themes.md).
- `BrowserWindow` recopie `Design.*` dans des propriétés privées (`root.surface`, `root.field`, `root.foreground`, `root.muted`, `root.border`, `root.hover`, `root.accent`).

### 2.2 `AmbientBackground`

`Rectangle` plein cadre avec deux halos radiaux (`Design.halo-1` à 33 % et `Design.halo-2` à 27 %), masqués si `Design.lightweight`.

### 2.3 `DesignButton`

- `Rectangle` cliquable : `text`, `enabled` (défaut `true`), `primary` (défaut `false`), callback `clicked`.
- `min-width: max(32px, label.preferred-width + 24px)`, `min-height`/`preferred-height: 32px`, `horizontal-stretch: 0`, `vertical-stretch: 0`.
- `border-radius: 10px`, bordure 1 px (`accent` au focus, sinon `Design.border`).
- Fond : primaire → `Design.hover` en mode léger sinon `accent.with-alpha(20%)` ; sinon survol/focus → `Design.hover`, sinon `Design.field` (opaque en léger, `with-alpha(75%)` sinon).
- Animation fond `150ms` (0 ms si léger) ; opacité `0.4` si désactivé.
- Accessibilité : `accessible-role: button`, `accessible-label: text`, `accessible-enabled`, `accessible-action-default`, `forward-focus: keys` ; `Entrée`/`Espace` déclenchent `clicked` ; `TouchArea` avec curseur pointeur.
- **Rappel** : le style des widgets standard (`LineEdit`, `CheckBox`, `ScrollView`, `TextEdit`, `ComboBox`, `ListView`) n’est **pas** personnalisé ici : ils suivent le `Palette.color-scheme` de Slint. Pour un rendu entièrement sur mesure, créer des composants maison (voir `PasswordEdit` dans `credentials.slint`) ou styler chaque usage.

### 2.4 Typographie et métriques actuelles

- Police : `Segoe UI` (13 px par défaut sur `BrowserWindow`, `SuggestionsWindow`), tailles utilisées : 10, 11, 12, 16, 18, 20, 22, 23, 24, 26, 28, 30 px ; graisses 400/500/600/700.
- Rayons : 3 (barre de progression), 6 (lignes suggestions), 7 (logo), 9–10 (boutons, lignes), 12 (boutons nav, logo marque), 14 (cartes), 16 (panneau onglets), 18 (champ d’adresse, sélecteur moteur, dialogue).
- Espacements courants : panneaux padding 24, spacing 10–14 ; barre : padding horizontal 12–16 ; cartes accueil : écart 12.
- Animations : 150–160 ms sur les fonds (`Design.lightweight ? 0ms : …`).
- Style actuel : « bleu-nuit », halos, panneaux translucides, bordures fines, coins arrondis, survols animés.

---

## 3. Fenêtre principale `BrowserWindow` (`browser.slint`)

### 3.1 Propriétés (contrat avec le Rust)

> Direction : `in` = Rust→UI, `in-out` = bidirectionnel (souvent `<=>` sur un champ), `out` = UI→Rust.

**Fenêtre / mise en page**

| Propriété | Type | Défaut | Rôle |
| --- | --- | --- | --- |
| `page-title` | `in string` | `"SimulNavigator"` | Titre OS (`title: root.page-title`) |
| `dark` | `in-out bool` | `true` | Thème courant (libellés) |
| `address-focused` | `out bool` | — | Focus du champ d’adresse, ou de la recherche de paramètres dans Settings |
| `toolbar-visible` | `in bool` | `true` | Barre visible ; pilote `toolbar-height` et la visibilité du panneau d’onglets |
| `toolbar-height` | `out length` | `48px` si visible sinon `0px` | Synchronisé avec `TOOLBAR_HEIGHT` pour les bornes WebView |
| `address-left`, `address-top`, `address-width`, `address-height` | `out length` | — | Position du champ d’adresse ; le Rust y aligne `SuggestionsWindow` |
| `active-tab` | `in-out int` | `0` | `0` Navigateur, `1` Historique, `2` Assistant (jamais stocké), `3` Settings, `4` Téléchargements, `5` Email |
| `tabs-visible` | `in-out bool` | `true` | Affiche/masque le panneau d’onglets |
| `sidebar-width` | `out length` | `248px` si `active-tab == 0 && tabs-visible && toolbar-visible`, sinon `0px` | **Lu par le Rust** (`content_bounds_with_sidebar`, détection survol) |
| `settings-section` | `private int` | `0` | `0` Général, `1` Bloqueur, `2` Autorisations, `3` Apparence, `4` Raccourcis, `5` Vidéos, `6` Intégration IA, `7` Mots de passe |
| `confirm-clear` | `private bool` | `false` | Confirmation d’effacement de l’historique |

**Barre d’adresse / navigation**

| Propriété | Type | Rôle |
| --- | --- | --- |
| `address` | `in-out string` | Texte du champ d’adresse |
| `engine-index` | `in-out int` | `0` Google, `1` Bing |
| `can-go-back`, `can-go-forward` | `in bool` | Activation des boutons ←/→ |
| `loading` | `in bool` | Barre de progression 2 px en bas de la barre |
| `has-error`, `status` | `in bool` / `in string` | Texte d’erreur éventuel en fin de ligne 1 (`#f09090`) |
| `is-home` | `in bool` | Accueil natif (pas de WebView) |
| `current-site-saved` | `in bool` | Étoile dorée `#e8bc54` si le site est en favori |
| `markdown-page`, `markdown-rendered` | `in bool` | Affiche le bouton `MD` et son état |
| `vault-available`, `can-use-credentials`, `has-saved-credentials` | `in bool` | Bouton 🔑 (disponible / site exploitable / comptes enregistrés) |

**Onglets**

| Propriété | Type | Rôle |
| --- | --- | --- |
| `browser-tab-rows` | `in [TabTreeRow]` | Arbre catégories + onglets |
| `browser-tab-count` | `in int` | Compteur des boutons « Onglets (n) » / « Masquer les onglets (n) » |
| `active-browser-tab-name` | `in string` | « Actif : … » en bas du panneau |
| `tabs-status` | `in string` | Message de statut sous la liste |

**Historique**

`history-rows: in [HistoryRow]`, `history-filter: in-out string`, `history-status`, `history-enabled`, `history-control-status: in string`.

**Téléchargements**

`download-rows: in [DownloadRow]`, `active-downloads: in int`, `download-status: in string`, `download-directory: in-out string`, `download-directory-status: in string`.

**Bloqueur de publicités**

`adblock-enabled`, `adblock-aggressive: in-out bool` ; `adblock-blocked-count: in int` ; `adblock-status`, `adblock-custom-lists: in-out string` ; `adblock-site-allowed: in bool` ; `adblock-custom-rules-count: in int`.

**Préférences / apparence**

`hide-on-sites`, `hide-on-videos`, `address-suggestions`, `suspend-hidden-pages`, `persistent-tabs`, `allow-microphone`, `allow-camera`, `allow-display-capture`, `lightweight-ui` (`in-out bool`) ; `ai-shortcut-enabled`, `find-shortcut-enabled`, `ctrl-navigation`, `alt-navigation` (`in-out bool`) ; `ai-shortcut-key` (défaut `"I"`), `find-shortcut-key` (défaut `"F"`) ; `media-permissions-status`, `preferences-status`, `default-browser-status: in string` ; mini lecteur : `media-visible/playing/muted` (`in bool`), `media-volume/rate/progress` (`in float`), `media-current-label/duration-label/media-title` (`in string`), callbacks `media-toggle`, `media-seek(float)`, `media-set-volume(float)`, `media-toggle-mute`, `media-cycle-rate`, `media-fullscreen`, `media-close`.

**Intégration IA (côté fenêtre principale)**

`ai-endpoint`, `ai-model`, `ai-key`, `ai-prompt: in-out string` ; `ai-transcript`, `settings-status`, `ai-status` (défaut `"Configure le service dans Settings pour commencer."`), `ai-busy`, `can-summarize: in bool`.

**Accueil**

`greeting: in string` (`"Bonjour."`), `recent-sites: in [SiteRow]`, `shortcuts: in [SiteRow]`, `shortcut-status: in string`.

**Identifiants (section Settings)**

`credential-rows: in [CredentialRow]`, `credentials-status: in string`, `credential-filter`, `credential-origin`, `credential-username`, `credential-password`, `credential-edit-id: in-out` ; `confirm-credential-save: private bool`, `confirm-credential-delete: private int`.

### 3.2 Callbacks de `BrowserWindow`

| Callback | Signature | Déclenché / utilisé pour |
| --- | --- | --- |
| `search` | `(string, int)` | Entrée dans l’adresse → recherche/navigation avec index moteur |
| `address-edited` | `(string)` | Frappe dans l’adresse (programme les suggestions) |
| `action` | `(int)` | Actions clavier/boutons (voir table des codes ci-dessous) |
| `focus-page` | `()` | Échap dans l’adresse → rend le focus à la page |
| `select-tab` | `(int)` | Changement d’onglet/panneau ; `2` ouvre l’assistant |
| `toggle-theme` | `()` | Bascule clair/sombre |
| `set-default-browser` | `()` | Définit le navigateur par défaut |
| `save-preferences` | `()` | Enregistre les préférences (boutons Enregistrer) |
| `visual-options-changed` | `()` | `changed lightweight-ui` → applique le mode léger partout |
| `tabs-layout-changed` | `()` | `changed tabs-visible` → recalcule la place de la WebView |
| `tabs-page-changed` | `()` | Appelé depuis Rust après navigation d’onglet |
| `new-browser-tab` | `()` | Bouton `+` onglet |
| `add-browser-tab` | `(string)` | Ajouter sans charger |
| `activate-browser-tab`, `close-browser-tab`, `toggle-tab-group`, `save-tab-group(int,string)`, `delete-tab-group(int)`, `move-tab-to-group(int)` | | Arbre des onglets |
| `hover-browser-tab`, `leave-browser-tab` | `(id, y)`, `(id, x, y, largeur, hauteur)` | Positionner l’aperçu et vérifier que le pointeur a quitté la ligne avant de le fermer |
| `open-background-tab` | `(string, string)` | Appelé depuis Rust (lien nouvelle fenêtre) |
| `filter-history` | `(string)` | `changed history-filter` (filtre différé 150 ms côté Rust) |
| `open-history` | `(string)` | Ouvre une URL depuis l’historique **ou l’accueil** |
| `clear-history` | `()` | Effacement confirmé |
| `toggle-history` | `()` | Pause/reprise historique |
| `toggle-adblock`, `toggle-adblock-aggressive`, `toggle-adblock-site` | `()` | Bloqueur |
| `refresh-adblock-lists`, `save-adblock-custom-lists`, `clear-adblock-custom-rules`, `start-element-picker` | `()` | Bloqueur |
| `adblock-changed`, `downloads-changed` | `()` | Legacy / appelés depuis Rust |
| `choose-download-directory`, `open-download-directory`, `cancel-download(int)` | | Téléchargements |
| `save-download-directory`, `save-current-site` | `()` | Actions |
| `add-shortcut` | `(string, string) -> bool` | Dialogue d’ajout de raccourci |
| `delete-shortcut` | `(string)` | Croix sur une carte raccourci |
| `toggle-markdown` | `()` | Bouton MD |
| `filter-credentials` | `()` | `changed credential-filter` |
| `show-credentials`, `import-credentials-csv` | `()` | Coffre |
| `save-credential`, `edit-credential(int)`, `delete-credential(int)` | | Coffre |
| `credential-captured(int,int,string)`, `credential-filled(int,int,bool)` | | Legacy (réponses async, appelées via `invoke_` depuis Rust) |
| `save-settings`, `send-ai(string)`, `clear-chat`, `summarize-page` | | IA (les trois derniers ne sont plus invoqués par l’UI actuelle) |
| `ai-result(string,string,bool)`, `page-extracted(int,string)`, `ai-context(int,string,string)`, `selected-text(int,string)` | | Réponses async via `invoke_` depuis Rust |
| `ai-view-changed` | `()` | `changed ai-transcript` / `ai-status` / `ai-busy` → synchronise l’assistant |
| `find-page(string,bool)`, `find-result(bool)` | | Recherche dans la page (`find-page` n’est plus invoqué par l’UI) |
| `web-fullscreen-changed(int,bool)`, `web-activity-changed(int)` | | Plein écran et activité audio par identifiant d’onglet |
| `save-result(string,bool,string)` | | Résultat de sauvegarde async |

> **Règle** : même les callbacks « legacy » ou appelés uniquement depuis Rust doivent rester déclarés avec la même signature, car `main.rs` les raccorde.

### 3.3 Fonctions publiques de `BrowserWindow`

- `focus-address()` : focus + sélectionne tout le texte de l’adresse.
- `refocus-address()` : focus simple dans l’adresse.
- `focus-ai-settings()` : `settings-section = 2` puis `select-tab(3)`.
- `focus-credential-settings()` : vide l’éditeur d’identifiant, `settings-section = 3`, `select-tab(3)`.
- `clear-credential-editor()` : remet à zéro origine, identifiant, mot de passe, `credential-edit-id`, confirmations.
- `dismiss-address()` : donne le focus à `dismissed-focus` (focus factice pour fermer les suggestions).

### 3.4 Codes d’action (`action(int)` / `invoke_action`)

| Code | Effet | Source |
| ---: | --- | --- |
| 0 | Retour | bouton ←, Alt+←, Ctrl+← (configurable) |
| 1 | Avance | bouton →, Alt+→, Ctrl+→ (configurable) |
| 2 | Actualiser | bouton ↻, F5, Ctrl+R |
| 3 | Accueil | bouton ⌂, Alt+Début |
| 4 | Focus champ d’adresse | clic sur le champ, Ctrl+L |
| 5 | Focus page (WebView) | Échap dans l’adresse |
| 6 | Ouvrir DevTools | F12 |
| 7 | Capturer le texte sélectionné pour l’IA | Ctrl+lettre configurable |
| 8 | Ouvrir `FindWindow` | Ctrl+F configurable |
| 9 | Nouvel onglet | Ctrl+T, bouton `+` du panneau |
| 10 | Fermer l’onglet actif | Ctrl+W |
| 11 | Basculer plein écran | F11 |

### 3.5 Anatomie de la barre d’outils (coordonnées actuelles)

La barre tient sur une ligne (`HorizontalLayout x=8 y=6 height=36 width=parent.width-16 spacing=2`). Son fond arrondi de 42 px utilise `Design.panel`, `Design.shadow` et `root.border`.

1. `NavButton` 34×36, rayon 18, avec libellé accessible :
   - `icons/panel.svg` reste toujours placé près de `Retour` : « Masquer les onglets (n) » replie le panneau s’il est ouvert, « Afficher les onglets (n) » le déplie, et « Onglets (n) » revient au navigateur puis l’affiche depuis un autre onglet ;
   - `icons/back.svg` « Retour (Alt+←) » (`can-go-back`)
   - `icons/forward.svg` « Avancer (Alt+→) » (`can-go-forward`)
   - `icons/reload.svg` « Actualiser (F5) »
   - `icons/home.svg` « Accueil (Alt+Début) »
2. `address-field` : `Rectangle` extensible (`horizontal-stretch: 1`, `min-width: 120px`), rayon 22, bordure 1 px (`accent` si focus, sinon `border`), fond `field`/`hover`. Contient :
   - `TouchArea` sur tout le fond → `action(4)` ; dans Settings (`active-tab == 3`), `action(4)` reste sur place et focalise la recherche de paramètres, sinon il active l’onglet Navigateur ;
   - hors Settings : sélecteur de moteur G/B de 28×28 à `x=4 y=8`, activable au clic, avec les flèches ou Entrée/Espace ; placeholder « Rechercher ou saisir une adresse… » à `x=39`, `TextInput` `address-input` (`text <=> root.address`, `edited → address-edited`, `accepted → search(address, engine-index)`, `Échap → focus-page()`), message d’erreur éventuel et `NavButton` étoile à `x = parent.width - 38` ;
   - dans Settings : ni moteur ni étoile ; la même barre devient la recherche de paramètres : placeholder « Rechercher un paramètre… », `TextInput` `settings-search-input` (`text <=> root.settings-query`, `accessible-label: "Rechercher un paramètre"`, `accepted` → première suggestion, `Échap` → vide la requête). Les deux `TextInput` coexistent avec `visible` conditionnel pour conserver leurs liaisons bidirectionnelles. Un panneau de suggestions en verre est ancré sous `address-field` (`root.address-left`, `root.address-width`, `toolbar-height + 8px`) et affiche jusqu’à 8 lignes cliquables (libellé + section) ;
   - le sélecteur de moteur, l’étoile et le message d’erreur sont masqués dans Settings.
3. Si `markdown-page` : `NavButton` `icons/markdown.svg`, couleur `accent` si rendu, sinon `foreground` → `toggle-markdown()`.
4. `NavButton` `icons/key.svg` « Identifiants de ce site » : activé si `vault-available && can-use-credentials`, couleur `accent` si `has-saved-credentials`.
5. Message d’erreur éventuel puis boutons Navigateur (0), Historique (1), Email (5), Téléchargements (4, indicateur d’activité) et Settings (3).

**Bas de barre** : si `loading`, `Rectangle` 2 px de haut, pleine largeur, couleur `accent`.

> **Hauteur de barre** : maintenir `toolbar-height` (76 px) et `TOOLBAR_HEIGHT` (76.0) synchronisés pour éviter un décalage de la WebView.

### 3.6 Panneaux et zones conditionnelles

- **Sidebar** : `if root.sidebar-width > 0px: BrowserTabPanel { x: 0; y: toolbar-height; width: sidebar-width; height: root.height - toolbar-height; … }` (couleurs passées en propriétés : `surface/foreground/muted/accent/field/hover/border`).
- **Accueil** : `if root.active-tab == 0 && root.is-home: HomePanel { … }`, largeur `root.width - sidebar-width`.
- **Onglet 1 — Historique** : `Rectangle` transparent sous la barre, `VerticalLayout padding 24 spacing 14` :
  - titre « Historique de navigation » 24 px gras 600 ;
  - `LineEdit` filtre (`text <=> history-filter`, placeholder « Filtrer par titre ou adresse… ») + bouton « Effacer l’historique » (`confirm-clear = true`) ;
  - bloc de confirmation replié (`visible`/`height` = `confirm-clear ? 32px : 0px`, `clip: true`) : « Supprimer toutes les entrées ? » + « Confirmer la suppression » + « Annuler » ;
  - texte `history-status` (muted, retour à la ligne) ;
  - état vide : « Aucune page visitée pour le moment. » / « Aucun résultat pour ce filtre. » ;
  - `ListView` (`viewport-width: self.visible-width`) : lignes 90 px contenant une carte `Glass` de 78 px, rayon 20 ; titre gras 600, URL `accent`, date 11 px `muted`, action `NavButton` compacte 30×30 (`icons/open.svg`, icône seule, sans texte visible) alignée à l’extrémité droite de la ligne, libellé accessible « Ouvrir <url> ».
- **Onglet 4 — Téléchargements** : même gabarit (padding 24, spacing 14) :
  - titre « Téléchargements » 24/600 ;
  - libellé « Dossier de destination » gras 600 ; `LineEdit` + « Parcourir… » ; rangée avec bouton « Enregistrer le dossier », espace extensible, puis action `NavButton` compacte 30×30 (`icons/folder.svg`, icône seule) alignée à l’extrémité droite avec libellé accessible « Ouvrir le dossier » ; statut dossier (`accent`, wrap) ; `download-status` (`muted`) ;
  - état vide « Aucun téléchargement pour cette session. » ;
  - `ListView` : lignes 110 px, rayon 14, `Design.panel`, bordure ; nom gras 600 ; chemin 11 px `muted` ; détails `accent` ou `#f09090` si échec ; barre de progression 5 px (rayon 3, fond `root.border`, remplissage `accent`/`#f09090`, largeur = `progress` si taille connue, `0.15` si actif sans taille, `0` sinon) ; bouton « Annuler » si `active`.
- **Onglet 5 — Email** : `EmailPanel` sous la barre, pleine largeur/hauteur restante, fond transparent (voir §6).
- **Onglet 3 — Settings** : `Rectangle` transparent sous la barre, `VerticalLayout padding 16 spacing 12`, avec une rangée `HorizontalLayout spacing 16` :
  - **barre latérale gauche** (`settings-rail-visible`, `Glass` 204 px, rayon 24) : titre « Réglages » (22 px/200) et bouton pour masquer la navigation ; huit boutons de section de taille uniforme (`horizontal-stretch: 1`, `primary` sur la section active) : Général (`0`), Bloqueur (`1`), Autorisations (`2`), Apparence (`3`), Raccourcis (`4`), Vidéos (`5`), Intégration IA (`6`), Mots de passe (`7`, appelle `clear-credential-editor()`) ;
  - si la barre est masquée, bouton d’affichage en tête de la rangée ;
  - **contenu** : `ScrollView` extensible, `VerticalLayout padding 24 spacing 14`. La recherche de paramètres est désormais la barre d’adresse de la fenêtre (pas de champ séparé dans cette page). Chaque section est dans un `Rectangle` dont la hauteur vaut `section.min-height` quand active sinon `0px`, avec `clip: true; vertical-stretch: 0` (astuce Slint pour ne pas construire/mesurer les sections cachées — à conserver pour les performances et la taille des constructeurs). `go-to-setting(section, target)` bascule la section, met `settings-highlight` et `settings-pending-focus` sur la cible (surlignage 3,5 s, focus différé de 80 ms), et vide la requête de recherche :
    - **Général (0)** : « Bloqueur de publicités » (22 px) + description + bouton activer/désactiver + mode renforcé + statut + compteur + bouton par site + « Masquer un élément… » + règles personnalisées + `TextEdit` 72 px pour listes personnalisées + enregistrer/mettre à jour + note ; « Historique de navigation » (22 px) + état + bouton pause/reprise + statut ; « Barre de navigation sur les sites » (22 px) + cases `hide-on-sites`, `address-suggestions`, `suspend-hidden-pages`, `persistent-tabs` ; « Autorisations du navigateur » + cases microphone/caméra/capture d’écran + boutons « Autoriser le micro et la caméra » et paramètres Windows + `media-permissions-status` (un accès activé est accordé directement aux sites, un accès désactivé est refusé ; le texte rappelle que SimulNavigator, application de bureau classique, n’est pas listée individuellement dans Windows et dépend de l’interrupteur « Laisser les applications de bureau accéder au microphone / à la caméra ») ; « Raccourci vers l’assistant » (18/600) + case + « Ctrl + » + `LineEdit` (`ai-shortcut-key`) ; case recherche + « Ctrl + » + `LineEdit` (`find-shortcut-key`) ; cases `ctrl-navigation`, `alt-navigation` ; bouton « Enregistrer » + `preferences-status` ; « Apparence » (22 px) + case « Interface légère (moins d’effets et d’animations) » + six thèmes intégrés + thème personnalisé JSON + bouton thème (« Activer le thème clair »/« sombre ») ; « Navigateur » (22 px) + bouton « Définir SimulNavigator par défaut » + `default-browser-status`.
    - **Vidéos (1)** : « Vidéos en plein écran » (22 px) + case « Masquer automatiquement la barre en plein écran » (`hide-on-videos`) + « Enregistrer » + statut.
    - **Intégration IA (2)** : « Settings · Intégration IA » (24/600) ; libellés + `LineEdit` pour `ai-endpoint` (placeholder `https://api.openai.com/v1`), `ai-model`, `ai-key` (`input-type: password`) ; boutons « Enregistrer les paramètres » (désactivé si `ai-busy`), « Ouvrir l’assistant » (`select-tab(2)`) ; `settings-status`.
    - **Mots de passe (3)** : titre 24/600 ; libellé ajout/modification ; `LineEdit` origine (`https://exemple.com`, lecture seule en édition), `LineEdit` identifiant, `PasswordEdit` ; boutons « Sauvegarder l’identifiant » (activé si coffre dispo et 3 champs non vides), « Nouvel identifiant », « Importer un CSV… » ; confirmation d’enregistrement repliée ; `credentials-status` ; `LineEdit` filtre ; confirmation de suppression repliée ; état vide ; `ListView` hauteur 320 px, lignes 84 px rayon 10 fond `root.field`, origine en `accent`, identifiant en `foreground`, boutons « Modifier » / « Supprimer ».

### 3.7 Libellés accessibles et clavier de la fenêtre principale

- Chaque `NavButton`/`DesignButton` expose `accessible-role: button`, `accessible-label` et `accessible-action-default` ; les actions de ligne compactes conservent leurs libellés complets (« Ouvrir <url> », « Ouvrir le dossier ») pour UIA. Le champ d’adresse expose `accessible-label: "Recherche ou adresse web"` et `accessible-value <=> root.address` ; dans Settings, le champ de recherche expose `accessible-label: "Rechercher un paramètre"` et `accessible-value <=> root.settings-query`. Les suggestions sont des boutons accessibles dont le libellé est le nom du réglage.
- `Entrée`/`Espace` activent les boutons personnalisés via `FocusScope` ; `Tab` parcourt les contrôles.
- Le champ d’adresse garde le focus visuel via bordure `accent`.

---

## 4. Accueil (`home.slint`)

### 4.1 Structure `SiteRow` (export)

```slint
export struct SiteRow { title: string, url: string, domain: string, date: string, initial: string, brand: int, tint: color }
```

Alimentée par `presentation::site_appearance` :

- `brand = 0` → initiale colorée sur fond `tint @ 18%` ;
- `brand = 1..12` → logo SVG dans `icons/brands/` : 1 gmail, 2 youtube, 3 spotify, 4 github, 5 notion, 6 figma, 7 netflix, 8 wikipedia, 9 reddit, 10 google, 11 bing, 12 slint (index dans le tableau `logos` de `SiteLogo` : `logos[clamp(brand - 1, 0, 11)]`). **Ne pas changer l’ordre sans mettre à jour `presentation.rs`.**
- `tint` : une de 4 couleurs dérivées d’un hash FNV du domaine : `(91,155,218)`, `(143,132,218)`, `(80,177,178)`, `(201,145,111)`.

### 4.2 Composants

- `SiteLogo` : `Rectangle` rayon 12, logo `contain` ou initiale 26 px/600 centrée.
- `SiteCard` : `Rectangle` rayon 14, bordure 1 px (`accent` au focus, sinon `border`), fond `panel` ou `hover` (`hover @ 82%` hors mode léger) au survol/focus, animation 160 ms. Logo 40×40 (récent) ou 44×44 (raccourci) centré en haut (`y=20`/`24`), titre 12 px (centré pour un raccourci, à gauche pour un récent), date 10 px pour un récent, croix « × » 32×32 en haut à droite des raccourcis (`x=width-36, y=4`). Accessibilité : `accessible-role: button`, libellé « Ouvrir <url> » (récent) ou `<titre>` (raccourci), `Entrée`/`Espace`.
- `HomePanel` : `AmbientBackground` + `ScrollView`.
  - `inset` = 24 px si largeur < 600, sinon 36 ; `wide` = largeur ≥ 820.
  - En-tête : salutation `greeting` (28 px/500, y=38), puis « Explorez plus loin. » (26 px, `accent`, y=80). Salutation calculée par `presentation::greeting` : « Bonjour. » (5–11 h), « Bon après-midi. » (12–17 h), « Bonsoir. » sinon.
  - `Activité récente` : colonne gauche (56 % de la largeur moins marges et gouttière 28 px) si `wide`, sinon pleine largeur au-dessus. Colonnes internes 3 / 2 / 1 selon largeur ≥ 510 / ≥ 300 / sinon. Cartes 136 px de haut, pas vertical 150 px. État vide : panneau 100 px avec « Vos prochaines visites apparaîtront ici. » ou « Historique en pause. Aucune nouvelle visite enregistrée. ».
  - `Raccourcis` : colonne droite (ou sous l’activité) ; colonnes = `max(1, floor((width + 12) / 112))` ; cartes 118 px, pas 132 px ; dernière cellule = bouton `+` « Ajouter un raccourci » ; suppression par la croix de chaque carte.
  - Dialogue « Ajouter un raccourci » (superposé **uniquement sur l’accueil**, donc jamais au-dessus de la WebView) : voile `#030912aa`, panneau `min(440px, parent.width - 32px)` × 300 px, rayon 18, fond `Design.field`, bordure ; titre 20/600 ; `LineEdit` nom (facultatif) et URL ; `shortcut-status` ; boutons « Annuler » et « Ajouter » (`primary: true`, activé si URL non vide). Un clic sur le voile ferme le dialogue.

---

## 5. Panneau des onglets (`tabs.slint`)

```slint
export struct TabTreeRow { id: int, title: string, category: bool, collapsed: bool, count: int, selected: bool }
```

`BrowserTabPanel` (propriétés d’entrée : `rows`, `active-name`, `status`, couleurs `surface/foreground/muted/accent/field/hover/border` ; callbacks `new-tab`, `add-tab(string)`, `activate-tab(int)`, `close-tab(int)`, `toggle-group(int)`, `save-group(int,string)`, `delete-group(int)`, `move-to-group(int)` ; état privé `new-address`, `group-name`, `editing-group`).

- Cadre : `Rectangle` en retrait de 8 px (`x/y=8`, largeur/hauteur `parent - 16`), rayon 26, bordure 1 px, fond `surface` (couleur de panneau passée par `browser.slint`).
- Contenu : `VerticalLayout padding 18 spacing 10` :
  - en-tête « Onglets (n) » (bascule le panneau) + bouton `+` (Nouvel onglet Ctrl+T) ;
  - bouton « + Catégorie » ouvrant un modal interne au panneau (création/renommage, champ « Nom de la catégorie ») ; les anciens formulaires du bas du panneau ont été supprimés, de même que la ligne « Actif : … » ;
  - glisser-déposer : chaque ligne d’onglet est un `DragArea` (`simul-tab`) déposée sur un en-tête de catégorie (`DropArea`, surlignée pendant le survol du dépôt) — remplace l’ancien bouton « Ranger ici » ;
  - `ListView` extensible :
    - **catégorie** (hauteur 64 px) : ligne 32 px avec icône `folder.svg` 16×16 `accent` à `x=7 y=8`, texte `› Titre (n)` 12/600, focus + Entrée/Espace pour replier, zone de dépôt pour les onglets glissés ; rangée de boutons « ✎ » (renommer via le modal, sauf id 0), « × » (supprimer, sauf id 0) ;
    - **onglet** (hauteur 34 px) : zone `width - 32`, rayon 16, fond `hover` au survol/focus, bordure focus `accent`, texte `● Titre` (préfixe `●` et couleur `accent` si sélectionné), bouton « × » 30 px collé à droite (`x = parent.width - 30`). `hover-tab` et `leave-tab` transmettent l’identifiant et la position de la ligne ;
  - bas : `status` (11 px) uniquement.
- Ligne spéciale : l’id `0` est toujours « Sans catégorie ».

---

## 6. Email Gmail (`email.slint`)

### 6.1 Global `EmailService` (propriétés `in` sauf mention)

| Groupe | Propriétés |
| --- | --- |
| Service | `available`, `configured`, `busy`, `connecting: bool` ; `accounts: [string]`, `account: string`, `account-index: in-out int` ; `status` (défaut « Importez un client OAuth Google pour connecter un compte. ») |
| Liste | `folder` (défaut `"INBOX"`), `query: in-out string`, `labels: [EmailLabelRow]`, `messages: [EmailMessageRow]`, `next-page`, `previous-page: bool` |
| Message ouvert | `viewing`, `mail-subject`, `mail-metadata`, `mail-body: string`, `mail-unread`, `mail-starred`, `mail-trash`, `mail-spam`, `mail-draft: bool`, `attachments: [EmailAttachmentRow]` |
| Rédaction | `composing: bool`, `dirty: in-out bool`, `to`, `cc`, `bcc`, `subject`, `body`, `draft-id: in-out/in string`, `compose-attachments`, `label-name: in-out string` |

Structures : `EmailLabelRow { id, name, applied }`, `EmailMessageRow { id, subject, from, date, snippet, unread }`, `EmailAttachmentRow { index: int, name, size }`.

Callbacks : `import-config`, `connect`, `cancel-connect`, `remove-account`, `choose-account(string)`, `choose-folder(string)`, `refresh`, `page(bool forward)`, `open-mail(string)`, `mail-action(int)`, `compose(int)`, `save-draft`, `send`, `discard`, `add-attachment`, `remove-attachment(int)`, `download-attachment(int)`, `label-action(int, string)`, `worker-completed`.

**Codes `mail-action`** : `0` retour liste, `1` lu/non-lu, `2` favori, `3` corbeille, `4` restaurer, `5` archiver, `6` spam/non-spam, `7` supprimer le brouillon.
**Codes `compose`** : `0` nouveau, `1` répondre, `2` répondre à tous, `3` transférer, `4` modifier un brouillon.
**Codes `label-action`** : `0` créer (nom), `1` renommer (id + nom), `2` supprimer (id), `3` ajouter/retirer le libellé au message ouvert (id).
**Folder** : `INBOX`, `SENT`, `DRAFT`, `STARRED`, `ARCHIVE`, `ALL`, `SPAM`, `TRASH` ou id de libellé.

### 6.2 `EmailPanel`

`Rectangle` transparent, `VerticalLayout padding 24 spacing 12` :

1. En-tête : titre « Email · Gmail » (23/600), ressort, boutons « Configurer Google… », « Connecter Google », et « Annuler la connexion » si `connecting`.
2. Si `accounts.length > 0` : `ComboBox` des comptes (`current-index <=> account-index`, `selected → choose-account`) + bouton « Ouvrir ce compte » + adresse courante en `accent`.
3. `status` (muted, wrap).
4. Zone extensible conditionnelle :
   - `account == ""` → texte d’aide en 4 lignes numérotées (guide `docs/gmail-setup.md`) ;
   - `account != "" && !composing` → `EmailMailbox` ;
   - `composing` → `EmailComposer`.

### 6.3 `EmailMailbox`

`HorizontalLayout spacing 12` :

- **Colonne dossiers** (180 px, fond `panel`, rayon 14, bordure, `ScrollView`) : boutons « Nouveau message », « Boîte de réception », « Envoyés », « Brouillons », « Favoris », « Archives », « Tous les messages », « Spam », « Corbeille » ; titre « Libellés personnels » ; un bouton par libellé ; « Gérer les libellés » (bascule `manage-labels`) ; « Retirer ce compte » (confirmation `1`).
- **Colonne principale** (`VerticalLayout spacing 10`) :
  - bandeau de confirmation replié (`confirmation` : `1` retirer le compte, `2` corbeille message, `3` supprimer brouillon, `4` supprimer libellé) avec « Confirmer » / « Annuler » ;
  - panneau « Gérer les libellés » (200 px) : `LineEdit` nom, « Créer un libellé », « Fermer les libellés », liste des libellés avec « Renommer » / « Supprimer » (confirmation `4`) ;
  - vue `EmailMessageList` si `!viewing`, sinon `EmailMessageView`.

**`EmailMessageList`** : titre de dossier (Boîte de réception / Envoyés / Brouillons / Corbeille / Archives / Messages), `LineEdit` recherche Gmail + « Rechercher / Actualiser », état vide/chargement, `ScrollView` de cartes 95 px (rayon 14, `panel`, bordure) : objet (préfixe `●` et gras 700 si non lu), `from · date` 11 px, extrait, bouton « Ouvrir » ; boutons « Page précédente » / « Page suivante ».

**`EmailMessageView`** : deux rangées de boutons (Retour, Répondre, À tous, Transférer ou Modifier le brouillon ; Marquer lu/non lu, Favori, Archiver, Spam, Corbeille/Restaurer/Supprimer le brouillon), objet 20 px wrap, métadonnées 12 px muted, pièces jointes (`ScrollView max-height 95px`, bouton « Enregistrer… »), corps en `TextEdit` lecture seule, libellés (`ScrollView max-height 80px`, boutons « Ajouter : nom »/« Retirer : nom »).

### 6.4 `EmailComposer`

- Bandeau expéditeur + état brouillon (« Modifications non sauvegardées » / « Brouillon sauvegardé »).
- `EmailAddressFields` : `to` pleine ligne ; `cc` et `bcc` côte à côte (tout marque `dirty = true` et ferme les confirmations).
- `subject`, `body` (`TextEdit` extensible).
- Liste des pièces jointes en cours (max-height 100 px, bouton « Retirer »).
- Actions : « Pièce jointe… », « Sauvegarder le brouillon », « Envoyer » (ouvre confirmation `5`), « Fermer le message » (si `dirty` → confirmation `6`, sinon `discard`).
- Confirmation `5` (envoi : rappel compte, destinataires, Cc, Cci) / `6` (abandon des modifications) avec « Confirmer l’envoi » ou « Abandonner les modifications » + « Annuler ».

---

## 7. Fenêtres secondaires

### 7.1 `SuggestionsWindow` (`browser.slint`)

- `Window` `no-frame: true`, titre « Suggestions », fond opaque `Design.surface`, `default-font-size: 13px`.
- `rows: in [SuggestionRow]` (`title`, `url`), callbacks `choose(string url)` et `dismiss`, fonction publique `focus-list()`.
- `VerticalLayout padding 4` → `FocusScope` (`Échap → dismiss`) → `ListView` : lignes 28 px, rayon 6, fond `hover` au survol, titre élidé extensible + URL à droite (40 %, muted, alignée à droite).
- Position/taille calculées par le Rust (`refresh_suggestions`, `suggestion_popup_geometry`) à partir de `address-left/top/width/height`, de l’**origine cliente Win32** (`ClientToScreen`) et du nombre de lignes visibles (max 5) : `hauteur = 8 + lignes × 28` (min 36), largeur = largeur du champ (min 220), 4 px sous le champ et jamais au-dessus de la barre d’outils visible.

#### Aperçus et commandes multimédias

`TabPreviewWindow` apparaît au survol à droite du panneau d’onglets (320 × 238 px logiques). `CapturePreview` produit un PNG en mémoire, redimensionné à 300 × 150 maximum. Le cache est indexé par onglet et invalidé à la navigation et à la fermeture. L’aperçu sans image affiche le titre et l’adresse.

`MediaPlayerBar` réserve 64 px au bas de la zone web. `src/media.rs` synchronise la lecture, la position, le volume et la vitesse via les événements HTML5 du document principal. Le lecteur suit l’onglet actif et disparaît en plein écran.

### 7.2 `AssistantWindow` (`assistant.slint`)

- Titre `"Assistant IA — " + page-name`, `preferred-width: 620px`, `preferred-height: 700px`, min 460×480.
- Propriétés : `page-name`, `page-url`, `transcript`, `status: in string`, `busy: in bool`, `prompt: in-out string` ; callbacks `send(string)`, `settings`, `clear`.
- `AmbientBackground` ; `VerticalLayout padding 24 spacing 14` : nom de page 24/600 élidé, URL `accent` élidée, `TextEdit` transcript lecture seule (extensible), `status` muted, `TextEdit` prompt 80 px (désactivé si `busy`, `accessible-action-set-value`), rangée de boutons « Settings IA », « Nouvelle conversation » (désactivé si occupé), « Envoyer » (`primary`, désactivé si occupé ou vide).
- Alimentée par `Browser::sync_assistant()` depuis `ai-transcript`, `ai-status`, `ai-busy` de la fenêtre principale et l’état de la page active. La navigation remet la conversation à zéro.

### 7.3 `FindWindow` (`find.slint`)

- Titre « Rechercher dans la page », 400×160 min 360×160.
- `query: in-out string`, `status: in string`, callback `search(string, bool backwards)`, fonction `focus-query()`.
- `LineEdit` (`accepted → search(query, false)`), boutons « Précédent » (`true`) / « Suivant » (`false`), texte `status`.

### 7.4 `CredentialsWindow` (`credentials.slint`) et `PasswordEdit`

- `CredentialRow { id: int, origin, username }`.
- `PasswordEdit` : `Rectangle` (rayon 10, bordure focus `accent`, fond `field`) contenant un `TextInput` `input-type: InputType.password`, placeholder maison, `accessible-role: text-input`, **`accessible-value: ""`** (le secret n’est jamais exposé dans l’arbre d’accessibilité) et `accessible-placeholder-text`. Utiliser ce composant pour tout champ secret.
- `CredentialsWindow` : titre « Identifiants — SimulNavigator », 600×640 min 440×500.
  - Propriétés : `origin`, `rows`, `available`, `can-use-page`, `status: in` ; `username`, `password: in-out` ; `confirm-save: private bool` ; callbacks `capture`, `save`, `fill(int)`, `manage` ; fonction `clear-fields()`.
  - Contenu : titre « Identifiants du site » 23/600, origine (ou message d’aide) en `accent`, bouton « Lire les identifiants de la page », `LineEdit` identifiant, `PasswordEdit`, bouton « Enregistrer les identifiants », confirmation repliée (« Confirmer l’enregistrement » / « Annuler »), `status` muted, « Comptes enregistrés pour ce site » gras, état vide, `ScrollView` des comptes avec bouton « Remplir », bouton « Gérer les mots de passe » (ferme la fenêtre et ouvre Settings → Mots de passe).

---

## 8. Liaisons Rust ↔ Slint (qui pilote quoi)

### 8.1 Démarrage (`main.rs`)

1. `BrowserWindow::new()`, règle `Palette.color-scheme = Dark`.
2. Crée modèles `VecModel` (onglets, historique, téléchargements, raccourcis, récents, identifiants, suggestions) et les affecte aux propriétés `[Row]`.
3. Crée `AssistantWindow`, `FindWindow`, `SuggestionsWindow`, `TabPreviewWindow`, `CredentialsWindow` ; les fenêtres secondaires utilisent `on_close_requested → HideWindow`.
4. Charge les préférences et régle les propriétés `hide_*`, `lightweight_ui`, raccourcis clavier, `history_enabled`, `adblock_*`, dossier de téléchargement, paramètres IA.
5. `apply_visual_options()` propage le thème et `Design.lightweight` aux six fenêtres.
6. Raccorde les callbacks de `BrowserWindow` (dans `main.rs`, `browser_tabs.rs`, `credential_ui.rs`, `email_ui.rs`) et des fenêtres secondaires.
7. `ui.run()`.

### 8.2 Flux de mise à jour

- **`update_ui()`** (après navigation/chargement) règle : `page-title` (tronqué à 100 car. + « — SimulNavigator », suffixe « — Chargement… »), `can-go-back/forward`, `is-home`, `greeting` si accueil, `current-site-saved`, `can-summarize`, `markdown-page/rendered`, `loading`, `has-error`, `status`, `address` (si champ non focus), puis `sync_assistant()`, `sync_web_visibility()`, `sync_toolbar_monitor()`, `sync_credentials_page()`.
- **Modèles** (`ui_models::update_rows`) : mise à jour **différentielle** des `VecModel` (on modifie les lignes existantes au lieu de recréer la liste). Les identifiants d’accessibilité et les lignes doivent rester des `Rectangle`/contrôles simples dans un `ListView` avec `for row in root.rows`.
- **`select_tab(tab)`** : si `tab == 2` → `sync_assistant()`, `assistant.show()`, retour (l’onglet actif ne change pas). Sinon borne `0..5`, quitte le focus WebView si on ouvre un panneau, vide les lignes historique en quittant l’onglet 1, vide les lignes coffre en quittant l’onglet 3, règle `active-tab`, masque suggestions, `sync_web_visibility()`, rafraîchit accueil/historique/coffre/téléchargements selon l’onglet, `layout_content()`.
- **`toggle_theme()`** : inverse `dark` et adapte les six fenêtres et l’ensemble des WebViews.
- **`layout_content()` / `content_bounds_with_sidebar_and_bottom`** : les bornes tiennent compte du panneau latéral, de la barre d’outils et du lecteur lorsqu’ils sont visibles, avec conversion en pixels physiques.
- **`load_active_tab_inner()`** : si la persistance est activée, restaure l’état du contrôleur sélectionné, y compris un chargement en cours. Sinon, les contrôleurs inactifs sont libérés. Une navigation explicite reste possible vers la même URL.
- **`sync_web_visibility()`** (`web_lifecycle.rs`) : WebView visible seulement si non minimisée, `active-tab == 0`, URL non vide, chargement prêt (ou déjà peint) et aucune navigation en attente. Dès qu’un panneau est ouvert ou qu’on est sur l’accueil, la WebView est masquée et Slint peint le contenu.
- **Barre auto-masquée** : `update_fullscreen`/surveillance souris règlent `toolbar-visible` (masquée sur les sites si `hide-on-sites`, révélée près du bord haut ou si le champ d’adresse a le focus, ou en plein écran vidéo selon `hide-on-videos`). Comme `sidebar-width` dépend de `toolbar-visible`, le panneau d’onglets disparaît aussi quand la barre est masquée.
- **Suggestions** : `on_address_edited` arme un timer ; `refresh_suggestions` calcule les lignes, positionne et dimensionne `SuggestionsWindow`, l’affiche et refocalise l’adresse.

### 8.3 Où sont raccordés les callbacks

| Zone | Fichier(s) |
| --- | --- |
| Barre, navigation, onglets top-level, historique, téléchargements, Settings, adblock, IA, préférences, accueil | `src/main.rs` |
| Arbre d’onglets (`new-browser-tab`, `add-browser-tab`, `activate-browser-tab`, `close-browser-tab`, `toggle-tab-group`, `save-tab-group`, `delete-tab-group`, `move-tab-to-group`), `layout_content`, `toggle_markdown` | `src/browser_tabs.rs` |
| Bouton 🔑, section Mots de passe, `CredentialsWindow` | `src/credential_ui.rs` |
| Global `EmailService` et ses callbacks | `src/email_ui.rs` |
| `AssistantWindow` (`send`, `clear`, `settings`) | `src/main.rs` |
| `FindWindow.search`, `SuggestionsWindow.choose/dismiss` | `src/main.rs` |
| Raccourcis clavier → `invoke_action` | `src/input.rs` |

---

## 9. Contrat à préserver absolument (checklist de non-régression)

### 9.1 Noms exportés (ne pas renommer/supprimer)

- Depuis `browser.slint` (point d’entrée compilé par `build.rs`) : `Design`, `Palette`, `BrowserWindow`, `SuggestionsWindow`, `HistoryRow`, `SuggestionRow`, `DownloadRow`, `AssistantWindow`, `FindWindow`, `CredentialsWindow`, `CredentialRow`, `EmailService`, `EmailLabelRow`, `EmailMessageRow`, `EmailAttachmentRow`, `TabTreeRow`, `SiteRow`.
- Depuis `design.slint` : global `Design` (`lightweight`, `dark`, `surface`, `panel`, `field`, `foreground`, `muted`, `border`, `hover`, `accent`), `AmbientBackground`, `DesignButton` (`text`, `enabled`, `primary`, callback `clicked`).
- `PasswordEdit` (`text`, `enabled`, `placeholder-text`) ; `HomePanel`, `BrowserTabPanel`, `EmailPanel` et leurs propriétés/callbacks listés ci-dessus.
- **Tous les champs de structures** et **toutes les propriétés/callbacks/fonctions publiques** de `BrowserWindow`, `AssistantWindow`, `FindWindow`, `CredentialsWindow`, `SuggestionsWindow`, `EmailService`.

### 9.2 Comportements et astuces à conserver

1. **`text <=> root.champ`** sur les champs `in-out` (`address`, `history-filter`, `download-directory`, `credential-*`, `ai-*`, `EmailService.*`, `query`, etc.).
2. **Handlers `changed`** : `changed tabs-visible → tabs-layout-changed`, `changed lightweight-ui → visual-options-changed`, `changed ai-transcript/ai-status/ai-busy → ai-view-changed`, `changed credential-filter → filter-credentials`, `changed history-filter → filter-history`, `changed settings-section → clear-credential-editor`.
3. **Sorties de mise en page** : `toolbar-height` (76 px ou 0), `sidebar-width` (248 px ou 0), `media-visible`, `address-left/top/width/height`, `address-focused`. Vérifier les constantes `TOOLBAR_HEIGHT` et `MEDIA_BAR_HEIGHT` en cas de modification.
4. **WebView2 native** : pas d’élément Slint dessiné par-dessus la zone de contenu quand l’onglet 0 affiche un site ; pas de menus déroulants/popups Slint au-dessus de la WebView ; les dialogues superposés (ex. ajout de raccourci) ne sont autorisés que dans `HomePanel`.
5. **Fenêtres secondaires** : garder 4 `Window` séparées et `no-frame` pour les suggestions ; ne pas les fusionner en panneaux.
6. **Mode léger** : `Design.lightweight` désactive halos (`AmbientBackground`), transparences (`panel` opaque), animations (`0ms`). Toute nouvelle animation/dégradé doit être conditionné à `!Design.lightweight`.
7. **Thème** : utiliser `Design.*` (ou `Palette.color-scheme` pour les widgets standard). Le Rust règle `Palette` et `Design.lightweight` sur **chaque** fenêtre : chaque `.slint` de fenêtre doit continuer d’importer/utiliser `Design`.
8. **Listes longues virtualisées** : `ListView` + `for … in root.rows` direct (historique, téléchargements, onglets, identifiants, messages Email). Ne pas remplacer par un `for` dans un `VerticalLayout` pour ces listes.
9. **Découpage Email** : garder les sous-composants `EmailMessageList`, `EmailMessageView`, `EmailMailbox`, `EmailAddressFields`, `EmailComposer` (limite la taille des constructeurs Slint — la pile MSVC est limitée, `build.rs` réserve 8 Mio).
10. **Mot de passe** : utiliser `PasswordEdit` (jamais `LineEdit input-type: password` pour un secret du coffre) afin que `accessible-value` reste vide ; pour la clé API (Settings IA) le `LineEdit input-type: password` existant est accepté.
11. **Confirmations inline** : le motif « `Rectangle` replié avec `height: condition ? inner.min-height : 0px; clip: true; vertical-stretch: 0` » est utilisé partout (historique, identifiants, email, libellés). Le conserver ou le remplacer par un motif équivalent sans bloquer le flux.
12. **Accessibilité UIA** : conserver `accessible-role`, `accessible-label`, `accessible-value`, `accessible-action-default`, `accessible-action-set-value`, `forward-focus`, `FocusScope` avec `Entrée`/`Espace`. Les libellés principaux (boutons, titres, placeholders) servent aux scripts `diagnostics/test-*.ps1` ; si un libellé visible change, mettre à jour les diagnostics correspondants.
13. **Raccourcis intégrés aux composants** : `Échap` dans l’adresse → `focus-page()` ; `Échap` dans les suggestions → `dismiss` ; flèches du sélecteur de moteur ; `on_close_requested` géré côté Rust.
14. **Textes en français**, formats et limites actuels (ex. 5 suggestions visibles, 100 onglets, etc. sont gérés en Rust).
15. **Tailles minimales** : fenêtre principale 640×420, secondaires comme indiqué ; seuils responsive 850 px (libellés courts), 1200 px (nom de l’application), 820 px (accueil 2 colonnes), 600 px (marge accueil), 510/300 px (colonnes activité), 112 px (grille raccourcis).
16. **Ressources** : icônes SVG embarquées via `@image-url("icons/…")` (relatif à `src/ui/`), aucune police/ressource distante, aucun nouvelle dépendance Cargo.
17. **Slint 1.15.1** uniquement, fonctionnalités compatibles avec `compat-1-2`, rendu Skia (les ombres `drop-shadow-*` sont prises en charge ; le mode « Interface légère » désactive halos, ombres et animations).
18. **Syntaxe** : conserver les `;` en fin de ligne dans les blocs Slint et les blocs `if` séparés ; `browser.slint` compile tous les fichiers importés.

### 9.3 Ce qui peut être modifié librement pour le restyle

- Valeurs des jetons dans `Design` (couleurs, ajout de jetons si nécessaire — sans retirer/renommer les existants).
- Formes, rayons, ombres simulées (bordures/dégradés), espacements, tailles typographiques, icônes (remplacer le contenu des SVG en gardant les mêmes chemins de fichiers ; ajouter des fichiers si les composants les référencent).
- Regroupement visuel des contrôles, hiérarchie des titres, états vides, états hover/focus/disabled, transitions (conditionnées à `lightweight`).
- Remplacement des widgets standard par des composants maison **à condition** de conserver les mêmes propriétés liées, callbacks, libellés d’accessibilité et comportements clavier (ex. créer un `DesignLineEdit` qui expose `text <=>`, `placeholder-text`, `accepted`, `edited`, `accessible-label`, `accessible-value`…).
- Ajout de sections/décorations purement visuelles sans modifier la logique.

---

## 10. Guide pas à pas pour l’IA de restyle

1. **Lire** `design.slint`, `browser.slint`, puis le fichier de la zone à restyler.
2. **Sauvegarder** l’état actuel de `src/ui/` (pas de dépôt git dans ce dossier) pour comparer.
3. **Définir la nouvelle direction visuelle dans `design.slint`** : palette claire/sombre, échelle d’espacement, rayons, typographie, composants de base (bouton, champ, carte, titre de section, badge). Garder `Design.dark` dérivé de `Palette.color-scheme` et `Design.lightweight`.
4. **Restyler dans cet ordre** : barre d’outils → panneaux (Historique, Téléchargements, Settings) → accueil → panneau d’onglets → fenêtres secondaires → Email (le plus dense).
5. **Vérifier après chaque fichier** :
   - aucun nom exporté/propriété/callback/fonction/champ supprimé ou renommé (§9.1) ;
   - `TOOLBAR_HEIGHT` Rust toujours égal à `toolbar-height` Slint ;
   - `sidebar-width` toujours `248px` ou `0px` (valeur exacte utilisée par le Rust pour les bornes WebView) ;
   - les `out property` de position d’adresse toujours présentes et alimentées par le vrai champ ;
   - `Design.lightweight` respecté ;
   - accessibilité conservée.
6. **Vérification statique possible sur Linux** (sans compiler) :

   ```bash
   # Liste de référence des symboles du contrat à comparer avant/après
   grep -rhoE "(export (component|struct|global)|global|component) [A-Za-z0-9_-]+" src/ui/*.slint | sort -u
   grep -rhoE "callback [a-z0-9-]+" src/ui/*.slint | sort -u
   grep -rhoE "(in-out|in|out) property <[^>]+> [a-z0-9-]+" src/ui/*.slint | sed -E 's/.* ([a-z0-9-]+)$/\1/' | sort -u
   ```

   Comparer avec une copie de référence : les symboles utilisés par Rust (`grep -rn "get_\|set_\|invoke_\|on_" src/*.rs`) doivent tous exister.
7. **Validation complète (Windows)** :

   ```powershell
   cargo build --release
   cargo test
   cargo clippy --all-targets -- -D warnings
   .\diagnostics\test-restyle.ps1 -ExecutablePath .\target\release\SimulNavigator.exe
   .\diagnostics\test-downloads-history.ps1 -ExecutablePath .\target\release\SimulNavigator.exe
   .\diagnostics\test-credentials.ps1 -ExecutablePath .\target\release\SimulNavigator.exe
   .\diagnostics\test-email.ps1 -ExecutablePath .\target\release\SimulNavigator.exe
   .\diagnostics\test-browser-tabs.ps1 -ExecutablePath .\target\release\SimulNavigator.exe
   .\diagnostics\test-web-lifecycle.ps1 -ExecutablePath .\target\release\SimulNavigator.exe
   ```

   `test-restyle.ps1` produit les captures `diagnostics/restyle-*.png` (thèmes, tailles, états vides, confirmations, assistant) et vérifie l’accessibilité UIA.
8. **Livrable attendu** : fichiers `src/ui/*.slint` (et SVG éventuels), liste des changements, confirmation que le contrat §9.1 est intact, et si possible captures avant/après.

### Pistes d’amélioration (suggestions, non obligatoires)

- Hiérarchie plus nette dans Settings (séparateurs, cartes par thème, boutons de section avec état actif visible — actuellement l’onglet de section n’est pas mis en évidence).
- Un vrai style primaire pour les actions de confirmation (« Confirmer la suppression », « Confirmer l’envoi », « Enregistrer ») via `primary: true`.
- Uniformiser les en-têtes de panneaux (titre + sous-titre + actions alignées à droite) et les états vides illustrés.
- Remplacer les `LineEdit`/`CheckBox` standard par des composants thémés cohérents avec `Design` (en conservant l’accessibilité).
- Ajouter des icônes aux boutons de navigation principaux (onglets, historique, email, téléchargements, settings) sans alourdir la barre.
- Meilleure utilisation de l’espace dans Email (colonne de dossiers avec état actif, cartes de messages plus lisibles, composer structuré).
- Prévoir les états de survol/focus/désactivé cohérents et un mode léger réellement sans animations.

---

## 11. Aide-mémoire « où modifier quoi »

| Je veux changer… | Fichier / emplacement |
| --- | --- |
| Couleurs, rayons, boutons communs, halos | `src/ui/design.slint` |
| Barre d’outils, champ d’adresse, sélecteur moteur, `SuggestionsWindow` | `src/ui/browser.slint` (`NavButton`, bloc `toolbar := Rectangle`) |
| Accueil (cartes, grille, dialogue raccourci) | `src/ui/home.slint` |
| Panneau d’onglets/catégories | `src/ui/tabs.slint` |
| Historique, Téléchargements, Settings | `src/ui/browser.slint` (blocs `if root.active-tab == 1/4/3`) |
| Email | `src/ui/email.slint` |
| Assistant IA | `src/ui/assistant.slint` |
| Recherche dans la page | `src/ui/find.slint` |
| Fenêtre Identifiants / champ mot de passe | `src/ui/credentials.slint` |
| Icônes | `src/ui/icons/*.svg`, `src/ui/icons/brands/*.svg` |
| Position/taille de la WebView | `content_bounds_with_sidebar` et `TOOLBAR_HEIGHT` dans `src/main.rs` |
| Affichage/masquage des panneaux et fenêtres | `Browser::select_tab`, `sync_web_visibility`, `sync_assistant` (Rust) |
| Textes/données de l’accueil | `presentation.rs`, `refresh_home` (`main.rs`) |
| Placeholder/couleur de `home.html` (ancienne page embarquée) | `src/ui/home.html` (hors UI Slint) |

---

*Document généré à partir du code source du 22 décembre 2026. En cas de divergence entre ce document et le code, le code fait foi ; toute restructuration Slint doit préserver le contrat de la §9.*
