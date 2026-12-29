# Manifeste d'extension (`extension.json`)

Une extension V1 est un dossier contenant obligatoirement `extension.json`, et
facultativement un module JavaScript déclaré dans `contributes.scripts.main`,
des images locales (icônes, fonds) et d'autres ressources statiques. Le module
JS est un module ES (`export function activate(ctx)`).

```
mon-extension/
  extension.json
  main.js
  images/fond.png
  icons/bouton.svg
```

L'extension est installée dans `extensions/<id>/` du dossier de données
(`%LOCALAPPDATA%\SimulNavigator\extensions\` par défaut, ou
`SIMUL_NAVIGATOR_DATA_DIR`). Elle peut être importée depuis Settings → Extensions
(dossier ou archive ZIP) ou copiée manuellement puis chargée en relançant le
navigateur.

## Champs de premier niveau

| Champ | Obligatoire | Règles |
| --- | --- | --- |
| `id` | oui | `^[a-z0-9][a-z0-9._-]{1,63}$` ; unique parmi les extensions installées. |
| `name` | oui | 1 à 80 caractères, sans caractère de contrôle. |
| `version` | oui | 1 à 32 caractères (chaîne libre, par exemple `1.0.0`). |
| `apiVersion` | oui | Doit valoir `1` (nombre ou chaîne numérique). Toute autre valeur refuse l'extension. |
| `description` | non | 300 caractères maximum. |
| `author` | non | 80 caractères maximum. |
| `permissions` | non | Liste de permissions V1 connues ; les doublons sont fusionnés. |
| `contributes` | non | Objet décrit ci-dessous. |

Les clés inconnues dans `contributes` sont ignorées avec un avertissement dans
le journal des extensions ; elles ne rendent pas l'extension invalide.

## `contributes`

### `tokens` — permission `ui.layout`

Surcharge les jetons de style globaux, au-dessus du thème clair/sombre et du
thème personnalisé :

```json
"tokens": {
  "accent": "#7cc8ff",
  "accent_dark": "#ffb86b",
  "accent_light": "#a34d00",
  "surface_dark": "#17100a",
  "surface_light": "#fdf3e3",
  "halo1": "#d97706",
  "halo2": "#f43f5e",
  "radius": 18,
  "toolbar_height": 62,
  "toolbar_gap": 6,
  "font_scale": 1.0
}
```

- `accent` s'applique aux deux thèmes ; `accent_dark` / `accent_light` (ou
  `accent-dark`, `accentDark`) ne s'appliquent qu'au thème correspondant.
- `surface` / `surface_dark` / `surface_light` : surface principale.
- `halo1`, `halo2` : halos d'ambiance (désactivés en Interface légère).
- `radius` : 0 à 48 px (rayon des panneaux en verre).
- `toolbar_height` : 44 à 120 px ; `toolbar_gap` : 0 à 32 px.
- `font_scale` : 0,8 à 1,4.
- Les variantes kebab-case et les alias `halo_1` / `halo_2` sont acceptés.
- Un jeton inconnu rend le manifeste invalide. Les couleurs acceptent
  `#RRGGBB`, `#RGB`, `#RRGGBBAA`, `RRGGBB` et `transparent`.

### `background` — permission `ui.background`

Quatre types (le type par défaut est `theme`, qui laisse le fond du thème) :

```json
"background": { "type": "theme" }
"background": { "type": "solid", "color": "#102030" }
"background": { "type": "gradient", "from": "#0b1020", "to": "#3b1d4a", "angle": 135 }
"background": { "type": "image", "image": "images/fond.png", "fit": "cover", "dim": 0.35 }
"background": {
  "type": "carousel",
  "images": ["images/a.png", "images/b.png", "images/c.png"],
  "interval_ms": 6000,
  "fit": "cover",
  "dim": 0.25
}
```

- `fit` : `cover` (défaut), `contain` ou `fill`/`stretch` ; alias français
  `couvrir`, `contenir`, `etirer`.
- `dim` : voile sombre de 0 à 0,9.
- `angle` : 0 à 360 degrés.
- `interval_ms` : 1 500 à 600 000 ms (défaut 8 000) ; 1 à 12 images.
- Les images sont **locales au dossier de l'extension**, en PNG, JPEG ou SVG,
  4 Mio maximum chacune. Les URL `http(s)`, `data:`, `file:`, chemins absolus
  et `..` sont refusés.
- En **Interface légère**, le carrousel est figé sur sa première image et les
  halos du thème restent désactivés.

### `layout` — permission `ui.layout`, et `ui.elements` pour les nœuds ajoutés

Objet dont chaque clé est soit un **id modifiable** (voir
[`ids.md`](ids.md)) avec ses propriétés autorisées, soit un **nœud ajouté**
reconnaissable à sa clé `kind` et placé dans un emplacement autorisé :

```json
"layout": {
  "toolbar": { "height": 56, "gap": 6 },
  "toolbar.star": { "visible": false },
  "toolbar.md": { "after": "app.settings" },
  "toolbar.compteur": {
    "kind": "button",
    "slot": "toolbar.extra",
    "x": 16, "y": 70, "width": 150, "height": 24,
    "text": "Onglets : 1",
    "command": "onglets.suivant"
  }
}
```

Une surcharge sur un id protégé (`address`, `settings.section.extensions`,
`settings.section.permissions`, …) **invalide le manifeste**. Une propriété non
autorisée sur un id connu est ignorée avec un avertissement. Un id inconnu est
ignoré avec un avertissement.

### `elements` — permission `ui.elements`

Liste de nœuds ajoutés (32 maximum par extension), chacun avec un `id` unique
non réservé et un `slot` parmi : `toolbar.extra`, `home.extra`, `tabs.extra`,
`history.extra`, `downloads.extra`, `settings.extra`.

Types (`kind`) : `rectangle` (`bloc`, `block`), `text` (`texte`), `image`,
`button` (`bouton`), `input` (`champ`), `toggle` (`interrupteur`),
`separator` (`separateur`), `spacer` (`espace`), `list` (`liste`).

Propriétés d'un nœud :

| Propriété | Détails |
| --- | --- |
| `id`, `slot`, `kind` | Obligatoires. |
| `x`, `y`, `width`, `height` | Nombre en px, chaîne `"24px"`, ou pourcentage `"50%"` ; unité explicite `x-unite`: `0`/`"px"` ou `1`/`"%"`. |
| `text` (ou `title`, `label`) | Jusqu'à 2 000 caractères ; sur un bouton, sert aussi de libellé accessible. |
| `color`, `background`, `border-color` | Couleurs hexadécimales ou `transparent`. |
| `radius`, `border-width`, `font-size`, `opacity` | Bornes : rayon 0–64, bordure 0–8, police 8–72, opacité 0–1. |
| `bold`, `align` | `align` : `left`/`gauche`, `center`/`centre`, `right`/`droite`. |
| `visible`, `enabled` | Booléens. |
| `command` | Obligatoire pour un bouton : commande intégrée ou déclarée/enregistrée par l'extension. |
| `toggle-on` | État initial d'un interrupteur. |
| `icon` / `image` | Image locale (icône ou contenu d'un nœud `image`). |
| `source` | Pour un nœud `list` : `tabs`, `history`, `downloads` ou `commands`. |

Les nœuds ajoutés sont dessinés par le catalogue fermé `UiNodeRenderer` dans
le slot choisi. Le JS peut ensuite modifier dynamiquement `visible`, `enabled`,
`text`/`title`, `color`, `background`, `toggleOn`, `opacity`.

### `commands` — permission `commands`

Liste de commandes déclaratives (32 maximum) :

```json
"commands": [
  { "id": "onglets.suivant", "title": "Onglet suivant" },
  { "id": "onglets.fermer", "title": "Fermer l'onglet actif" }
]
```

Les identifiants suivent `^[a-z0-9][a-z0-9._-]{0,63}$`. Les commandes intégrées
(`open-home`, `toggle-theme`, …) et les préfixes `core.` / `protected.` sont
réservés. Une commande non intégrée peut être implémentée par `ctx.commands.register`
dans `main.js`.

### `scripts` — permission libre (le script utilise les permissions accordées)

```json
"scripts": { "main": "main.js" }
```

Le chemin doit rester dans le dossier de l'extension, finir par `.js` et faire
1 Mio maximum. Le module doit exporter `activate(ctx)` ; `deactivate()` est
appelé à la désactivation s'il est exporté. Sans script, l'extension est
purement déclarative.

## Bornes et validation

- Manifeste : 64 Ko maximum.
- Script principal : 1 Mio maximum.
- Image : 4 Mio maximum, 256 fichiers et 16 Mio maximum pour tout le dossier.
- Liens symboliques refusés dans une extension.
- Identifiant d'extension et de nœud : 2 à 64 caractères, premier caractère
  minuscule ou chiffre.
- Toute erreur (JSON invalide, champ manquant, permission inconnue ou réservée
  V2, id protégé, chemin hors dossier, taille dépassée, commande inconnue sans
  script, etc.) rend l'extension **invalide** : elle reste visible dans
  Settings → Extensions avec son message d'erreur, n'est jamais activée et ne
  fait jamais planter le navigateur. Après correction, **Recharger** relit le
  manifeste.

## Exemple minimal

```json
{
  "id": "exemple.barre-compacte",
  "name": "Barre compacte",
  "version": "1.0.0",
  "apiVersion": 1,
  "permissions": ["ui.layout"],
  "contributes": {
    "layout": {
      "toolbar": { "height": 62, "gap": 6 },
      "toolbar.star": { "visible": false }
    }
  }
}
```

Voir [`exemples.md`](exemples.md) pour les fichiers complets et
[`api.md`](api.md) pour le module JavaScript.
