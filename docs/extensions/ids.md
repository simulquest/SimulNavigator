# Identifiants, propriétés et emplacements

Les identifiants sont stables et en français/anglais kebab-case. Une extension
ne peut cibler que les ids listés dans « Ids modifiables » avec les propriétés
indiquées. Les autres ids sont **protégés** ou inconnus.

## Zones protégées (jamais modifiables)

Tout ciblage direct invalide le manifeste ; ces zones ne sont jamais exposées
dans un slot d'insertion et restent rendues au-dessus des nœuds ajoutés.

- **Barre d'adresse** : `address`, `engine`, `toolbar.address`,
  `toolbar.capsule-address`, `address.input`, `address.engine`, `address.star`
  et tout id préfixé par `address.`.
- **Sécurité et gestion** : `settings.page`, `settings.rail`,
  `settings.section.permissions` (Settings → Autorisations),
  `settings.section.extensions` (Settings → Extensions),
  `settings.return-defaults`, `app.settings`.
- **Divers** : `protected`, tout id préfixé par `protected.` ou `core.`.
- **Slots protégés** : `toolbar.address`, `toolbar.protected`,
  `settings.protected`, `overlay.protected`, `overlay.fullscreen`,
  `protected.*`.

La page Settings reste toujours atteignable (bouton de la capsule des vues ou
raccourci **Ctrl+,**, ce dernier ne pouvant pas être masqué) ; même en masquant
les sections non protégées, Autorisations et Extensions restent visibles.

## Ids modifiables

| Id | Propriétés autorisées | Bornes / remarques |
| --- | --- | --- |
| `toolbar` | `height`, `gap` | hauteur 44–120 px, écart 0–32 px |
| `toolbar.capsule-nav` | `visible`, `width`, `radius` | largeur 0–600 px, rayon 0–32 px |
| `toolbar.capsule-views` | `visible`, `width`, `radius` | idem |
| `toolbar.loading` | `visible`, `color` | barre de chargement |
| `toolbar.star` | `visible`, `order`, `after`, `before`, `size`, `icon`, `color` | taille 16–48 px ; `icon` = image locale |
| `toolbar.md`, `toolbar.key`, `app.browser`, `app.history`, `app.downloads` | `visible`, `order`, `after`, `before`, `size`, `icon`, `color` | idem |
| `nav.back`, `nav.forward`, `nav.reload`, `nav.home`, `nav.tabs-toggle` | `visible`, `order`, `after`, `before`, `size`, `icon`, `color` | ordre : `order` (−100 à 100) ou relation `after`/`before` |
| `home.greeting` | `visible`, `text` | texte 120 caractères max |
| `home.shortcuts`, `home.recent` | `visible` | |
| `home.shortcut-tile` | `radius`, `size` | rayon 0–40 px, taille 32–128 px |
| `home.recent-row` | `radius` | 0–40 px |
| `tabs.panel` | `visible`, `width` | largeur 180–420 px |
| `tabs.header`, `tabs.list`, `tabs.add`, `tabs.groups` | `visible` | |
| `tabs.row` | `height`, `radius` | hauteur 24–96 px, rayon 0–32 px |
| `history.title`, `downloads.title` | `visible`, `text` | texte 120 caractères max |
| `history.filter`, `history.list`, `history.clear` | `visible` | |
| `downloads.directory`, `downloads.list`, `downloads.progress` | `visible` | |
| `history.row`, `downloads.row` | `height`, `radius` | historique : hauteur 48–200 px, rayon 0–40 px ; téléchargements : hauteur 64–240 px, rayon 0–40 px |
| `settings.section.general`, `settings.section.adblock`, `settings.section.appearance`, `settings.section.shortcuts`, `settings.section.videos`, `settings.section.ai`, `settings.section.passwords` | `visible` | Les sections Autorisations et Extensions ne sont pas listées : protégées |
| `settings.option.<clé>` | `visible` | clés ci-dessous uniquement |

`order` peut être une valeur numérique ; `after` / `before` référencent un autre
bouton de la barre (`nav.home`, `app.settings`, …). Une référence inconnue est
signalée par un avertissement et ignorée. Les surcharges s'appliquent dans
l'ordre du registre des extensions (voir Réordonner dans Settings → Extensions) :
la dernière extension active l'emporte.

### Clés `settings.option.<clé>`

`interface-legere`, `suggestions-adresse`, `barre-sites`, `suspendre-pages`,
`onglets-persistants`, `video-plein-ecran`, `theme-personnalise`,
`theme-clair-sombre`, `raccourci-ia`, `raccourci-recherche`.

## Emplacements d'insertion (`slot`)

Seuls ces slots acceptent des nœuds ajoutés :

| Slot | Zone |
| --- | --- |
| `toolbar.extra` | Dans la barre d'outils (coordonnées relatives à la barre), **derrière** les capsules protégées : barre d'adresse, navigation et vues restent toujours au-dessus. Utilisez de préférence la hauteur étendue de la barre (`toolbar.height`) pour loger un nœud sous la rangée de capsules. |
| `home.extra` | Superposé à la page d'accueil. |
| `tabs.extra` | Superposé au panneau latéral des onglets (visible si le panneau est affiché). |
| `history.extra` | Superposé au panneau Historique (masqué pendant la confirmation de suppression). |
| `downloads.extra` | Superposé au panneau Téléchargements. |
| `settings.extra` | Superposé à la zone de contenu de Settings, à droite de la navigation des réglages. Le slot est masqué sur les sections protégées Autorisations (2) et Extensions (8), pendant les confirmations d'identifiants, et ne recouvre jamais le bouton « Revenir à l'interface par défaut ». |

Les slots protégés (`toolbar.address`, `toolbar.protected`,
`settings.protected`, `overlay.protected`, `overlay.fullscreen`) sont refusés.

Les nœuds ajoutés ne peuvent pas utiliser un id déjà réservé par un élément
existant, un id protégé, un id en double dans l'extension, ni dépasser
2 000 × 2 000 px. Chaque slot découpe ses enfants à ses propres bornes et les
zones protégées (barre d'adresse, navigation Settings, sections Autorisations et
Extensions, consentement, confirmations) restent rendues au-dessus : un nœud
ne peut ni les masquer ni intercepter leurs clics.

## Commandes intégrées

Utilisables dans `command` d'un bouton ou via `ctx.commands.execute` :

`open-home`, `open-history`, `open-downloads`, `open-settings`,
`open-extensions`, `toggle-theme`, `toggle-tabs`, `toggle-lightweight`,
`next-tab`, `previous-tab`, `back`, `forward`, `reload`, `focus-address`,
`toggle-markdown`, `reset-defaults`.

Ces noms, ainsi que les préfixes `core.` et `protected.`, sont réservés et ne
peuvent pas être déclarés ni enregistrés par une extension.

## Onglets et sections Settings

- `active-tab` : `0` Navigateur, `1` Historique, `2` Assistant (fenêtre),
  `3` Settings, `4` Téléchargements.
- Sections Settings : `0` Général, `1` Bloqueur, `2` Autorisations (protégée),
  `3` Apparence, `4` Raccourcis, `5` Vidéos, `6` Intégration IA,
  `7` Mots de passe, `8` Extensions (protégée).
