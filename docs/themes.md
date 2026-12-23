# Thèmes personnalisés

Dans **Settings → Général → Apparence → Thème personnalisé**, le bouton **Charger un thème…** ouvre un sélecteur de fichier et applique immédiatement un thème JSON. Le thème choisi et son état actif sont conservés dans `preferences.json`.

Un fichier de thème contient six couleurs hexadécimales (`#RRGGBB`, `RRGGBB` ou `#RGB`) et un nom facultatif :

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

- `accent_dark` / `accent_light` : couleur d'accent (boutons, liens, focus) en thème sombre / clair.
- `surface_dark` / `surface_light` : fond principal en thème sombre / clair.
- `halo1` / `halo2` : couleurs des deux halos d'ambiance.

Les variantes kebab-case (`accent-dark`, `surface-light`…) et `halo_1` / `halo_2` sont aussi acceptées. Un exemple prêt à charger se trouve dans `themes/exemple.json`.

Les six thèmes intégrés (Menthe, Forêt, Océan, Nébuleuse, Ambre, Corail) restent disponibles ; cliquer sur l'un d'eux désactive le thème personnalisé sans le supprimer. **Retirer** efface le thème personnalisé enregistré.
