# Extensions d'exemple

Le dossier `exemples/` contient quatre extensions V1 prêtes à importer ou à
copier dans le dossier `extensions/` du navigateur.

| Dossier | Permissions | Effet |
| --- | --- | --- |
| `theme-crepuscule` | `ui.layout`, `ui.background` | Jeton de style crépuscule (ambre/rose, surfaces sombres et claires, rayon 18) et image de fond locale avec voile. |
| `barre-compacte` | `ui.layout` | Barre de 62 px, capsules resserrées et arrondies, étoile et bouton Markdown masqués, bouton clé déplacé après Settings et coloré, icônes Accueil/Onglets plus compactes. |
| `fond-carrousel` | `ui.layout`, `ui.background` | Accent bleu, rayon 20 et carrousel de trois images locales (aube, jour, nuit) toutes les 6 secondes. |
| `onglets-actifs` | `ui.layout`, `ui.elements`, `tabs.read`, `tabs.manage`, `commands`, `events` | Barre étendue à 96 px avec bouton « Onglets : N » dans `toolbar.extra`, compteur sur l'accueil, salutation personnalisée, commandes `onglets.suivant` et `onglets.fermer`. |

## Installation et essai

1. Ouvrir **Settings → Extensions** (via le bouton Settings de la barre puis la
   section « Extensions » de la navigation des réglages, ou la recherche de
   réglages « extensions »).
2. Cliquer sur **Importer un dossier…** et choisir par exemple
   `exemples/theme-crepuscule`, ou copier le dossier dans `extensions/` puis
   redémarrer. L'import ZIP est aussi disponible (archive contenant
   `extension.json` ou un dossier racine qui le contient).
3. Activer l'extension : l'écran de consentement liste ses permissions ;
   cliquer sur **Autoriser et activer**.
4. Pour `onglets-actifs` : le bouton « Onglets : N » apparaît sous la barre,
   change de libellé à chaque ouverture/fermeture d'onglet et, cliqué, passe à
   l'onglet suivant. Le journal (Settings → Extensions → Journal des
   extensions) montre les messages `ctx.log.info`, dont « Onglets actifs
   prêt ». Les commandes `onglets.suivant` et `onglets.fermer` sont
   exécutables depuis l'extension ou par un nœud `button`.
5. Désactiver l'extension, cliquer sur **Recharger** après avoir modifié un
   fichier, ou utiliser **Revenir à l'interface par défaut** pour tout
   remettre à zéro. Tester `--safe-mode` pour vérifier que tout est ignoré.

## Détail de `onglets-actifs`

`extension.json` déclare les commandes, le bouton `toolbar.compteur`
(`kind: "button"`, `slot: "toolbar.extra"`, `command: "onglets.suivant"`), le
texte `home.compteur-onglets` (`slot: "home.extra"`, positions en pourcentage)
et le script `main.js`.

`main.js` :

- exporte `activate(ctx)` et `deactivate()` ;
- enregistre les gestionnaires de `onglets.suivant` (sélection de l'onglet
  suivant dans `ctx.tabs.list()`) et `onglets.fermer` (fermeture de l'onglet
  actif, refusée s'il n'en reste qu'un) ;
- écoute `ready`, `tabs.changed` et `tab.closed` ;
- met à jour le texte et l'état `enabled` du bouton et du compteur d'accueil
  via `ctx.ui.set` ;
- journalise via `ctx.log`.

Un gestionnaire peut être volontairement cassé : l'erreur apparaît dans le
journal et l'interface conserve la dernière valeur valide. Cinq erreurs
désactivent automatiquement l'extension.

## Bonnes pratiques

- Garder les permissions minimales : une extension purement déclarative n'a
  pas de script et ne coûte aucun thread.
- Les images doivent rester locales, petites et au format PNG/JPEG/SVG.
- Ne pas recouvrir la barre d'adresse avec un nœud `toolbar.extra` ; préférer
  les zones libres ou les autres slots.
- Tester la désactivation/rechargement et le mode `--safe-mode` avant de
  partager une extension.
