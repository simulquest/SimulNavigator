# Migration des thèmes personnalisés vers les extensions

Le format historique des thèmes personnalisés reste **entièrement valide** :
`themes/exemple.json` et le chargement depuis **Settings → Général → Apparence →
Thème personnalisé** continuent de fonctionner sans modification (voir
[`../themes.md`](../themes.md)). Aucune migration n'est obligatoire.

## Format thème V1 (toujours accepté)

```json
{
  "name": "Crépuscule",
  "accent_dark": "#ffb86b",
  "accent_light": "#a34d00",
  "surface_dark": "#17100a",
  "surface_light": "#fdf3e3",
  "halo1": "#d97706",
  "halo2": "#f43f5e"
}
```

Priorité : défauts du thème intégré < thème personnalisé chargé < extensions
actives (dans l'ordre du registre) < réglages utilisateur explicites.

## Équivalent en extension

Les six couleurs du thème deviennent des `tokens` d'extension, avec en plus les
possibilités de rayon, hauteur de barre, échelle de police et fond :

```json
{
  "id": "exemple.theme-crepuscule",
  "name": "Thème Crépuscule",
  "version": "1.0.0",
  "apiVersion": 1,
  "permissions": ["ui.layout", "ui.background"],
  "contributes": {
    "tokens": {
      "accent_dark": "#ffb86b",
      "accent_light": "#a34d00",
      "surface_dark": "#17100a",
      "surface_light": "#fdf3e3",
      "halo1": "#d97706",
      "halo2": "#f43f5e",
      "radius": 18
    },
    "background": {
      "type": "image",
      "image": "images/crepuscule.png",
      "fit": "cover",
      "dim": 0.35
    }
  }
}
```

Correspondance des champs :

| Thème JSON V1 | Jeton d'extension (`contributes.tokens`) |
| --- | --- |
| `accent_dark` (ou `accent-dark`) | `accent_dark` (ou `accent` pour les deux thèmes) |
| `accent_light` | `accent_light` |
| `surface_dark` | `surface_dark` |
| `surface_light` | `surface_light` |
| `halo1` | `halo1` |
| `halo2` | `halo2` |

Différences importantes :

- Le thème V1 se charge depuis un simple fichier dans Apparence ; une extension
  s'installe dans `extensions/<id>/`, demande un consentement pour `ui.layout`
  (et `ui.background` si elle change le fond) et apparaît dans Settings →
  Extensions.
- Un thème JSON V1 ne s'applique qu'aux six couleurs ; une extension peut en
  plus modifier la barre, les pages, les nœuds et le fond (uni, dégradé, image,
  carrousel).
- Charger un thème personnalisé n'est pas affecté par les extensions : les deux
  se cumulent, l'extension étant prioritaire sur le thème personnalisé.
- `themes/exemple.json` reste l'exemple de référence du format V1 ; l'extension
  `exemples/theme-crepuscule` est son équivalent enrichi avec fond local.
- « Retirer » dans Apparence efface le thème personnalisé ; pour retirer une
  extension, la désactiver ou utiliser **Revenir à l'interface par défaut**
  dans Settings → Extensions.
