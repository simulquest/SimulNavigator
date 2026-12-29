# Permissions et sécurité

## Modèle de consentement

Les permissions déclarées dans `extension.json` sont **demandées** ; elles ne
sont **accordées** qu'après validation de l'écran de consentement affiché lors
de la première activation dans Settings → Extensions. Cet écran liste chaque
permission avec son libellé et sa portée. Refuser n'active pas l'extension.

L'état `extensions.json` conserve, par extension : `enabled`, `order` et
`granted`. Une extension activée dont les permissions ne sont plus toutes
accordées (après modification du manifeste ou import) reste inactive et son
état indique « Consentement requis ». Le bouton **Revenir à l'interface par
défaut** désactive toutes les extensions et révoque toutes les permissions.
L'import d'une extension efface ses permissions accordées et la désactive.

Toute permission inconnue rend le manifeste invalide. Les permissions réservées
à une V2 sont refusées avec un message explicite ; elles ne sont jamais
accordées en V1.

## Permissions V1

| Permission | Portée |
| --- | --- |
| `ui.layout` | Modifier les éléments existants autorisés : masquer, redimensionner, réordonner, restyler ; appliquer des jetons de style. Jamais la barre d'adresse ni les réglages de sécurité. |
| `ui.elements` | Ajouter des nœuds (texte, image, bouton, champ, interrupteur, liste, bloc, séparateur, espaceur) dans les slots autorisés. |
| `ui.background` | Changer l'arrière-plan : uni, dégradé, image locale ou carrousel. |
| `tabs.read` | Lire le nombre d'onglets, l'actif et la liste (titre, URL). |
| `tabs.manage` | Sélectionner ou fermer un onglet existant. Pas d'ouverture d'URL arbitraire. |
| `history.read` | Compter et rechercher dans l'historique local. |
| `history.control` | Effacer tout l'historique. |
| `downloads.read` | Lire la liste et la progression des téléchargements (sans chemins locaux). |
| `downloads.control` | Annuler un téléchargement ou ouvrir le dossier de téléchargement. |
| `settings.read` | Lire uniquement la liste blanche ci-dessous. |
| `storage` | Stockage JSON local borné propre à l'extension. |
| `commands` | Déclarer et exécuter des commandes. |
| `events` | S'abonner aux événements V1. |

### Liste blanche `settings.read`

`theme_index`, `lightweight_ui`, `hide_on_sites`, `hide_on_videos`,
`persistent_tabs`, `adblock_enabled`.

Sont exclus et inaccessibles : endpoint/modèle/clé API IA, coffre
d'identifiants, jetons OAuth, dossier de téléchargement, permissions, réglages
du bloqueur autres que `adblock_enabled`, thème personnalisé brut et tout autre
champ de `preferences.json` ou `ai-settings.json`.

## Permissions réservées V2 (refusées en V1)

`network`, `pages.script`, `pages.style`, `settings.write`, `clipboard`,
`notifications`, `tabs.open`.

Elles documentent la direction future (par exemple l'extension Gmail de
démonstration V2) mais aucun code V1 ne les accorde. Toute déclaration dans un
manifeste V1 est une erreur de validation.

## Fermeture des canaux de sortie de données

En V1 :

- aucune API n'ouvre ni ne compose une URL arbitraire (`tabs.open` n'existe
  pas) ;
- aucune ressource distante n'est chargée : images d'icônes, de fond et de
  nœuds strictement locales au dossier de l'extension, formats PNG/JPEG/SVG,
  URL `http(s)`, `data:`, `file:`, chemins absolus et `..` refusés ;
- `settings.write` n'existe pas ; la configuration passe par `tokens`/`layout`
  et `ctx.storage` ;
- pas d'accès au réseau, au presse-papiers, aux notifications, au système de
  fichiers ni au coffre ;
- `ctx.log` et la console Settings n'ont pas de canal de lecture réseau.

## Zones protégées

Voir la liste complète dans [`ids.md`](ids.md). En résumé, ne peuvent jamais
être ciblés : la barre d'adresse et ses composants, Settings → Autorisations,
Settings → Extensions et le bouton « Revenir à l'interface par défaut », la
page Settings comme point d'accès (toujours accessible par le bouton de la
capsule des vues ou **Ctrl+,**), les dialogues de consentement et de sécurité,
ainsi que les slots protégés. Les nœuds ajoutés sont confinés à leur slot et
rendus derrière ces zones. Un manifeste qui tente de cibler un id
protégé est refusé à la validation. Les commandes intégrées et préfixes
`core.` / `protected.` sont réservés.

Les nœuds ajoutés ne peuvent pas être placés en overlay plein écran : taille
maximale 2 000 × 2 000 px, position bornée, slot dans une liste fermée, rendu
par le catalogue `UiNodeRenderer` (pas de HTML/CSS/JS d'interface, pas de
WebView d'interface, pas de vidéo/particules/shaders/canvas en fond). Les
contrôles système conservent leurs libellés et rôles d'accessibilité UIA.

## Isolement d'exécution

- Un contexte QuickJS et un thread worker par extension active uniquement.
- Mémoire 32 Mio, pile 512 Kio, délai de 2 secondes par gestionnaire avec
  interruption, microtâches plafonnées.
- Gestionnaire en erreur journalisé et isolé ; les autres événements et
  l'interface continuent avec la dernière valeur valide.
- Désactivation automatique après 5 erreurs, avec motif dans Settings.
- Aucun accès disque ni Slint depuis le worker : il lit un instantané JSON et
  dépose des messages drainés par le thread principal.
- Stockage par extension limité à 128 clés / 16 Kio par entrée / 64 Kio au total.

## Mode sans échec

Lancer `SimulNavigator.exe --safe-mode` ignore toutes les extensions pendant la
session : aucun worker n'est lancé, aucune surcharge, aucun fond ni jeton
d'extension n'est appliqué, et l'activation est refusée depuis Settings avec un
message. L'état enregistré n'est pas modifié. Retirer l'option (ou utiliser
**Revenir à l'interface par défaut**) restaure l'interface par défaut.
