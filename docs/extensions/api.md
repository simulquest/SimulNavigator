# API JavaScript V1 (`main.js`)

Le module JavaScript est exécuté dans **QuickJS** (`rquickjs`) sur un **thread
worker dédié par extension active**, en mode **`events` uniquement**. Aucun
appel JavaScript n'a lieu sur le thread de rendu. Une extension désactivée ou
en mode sans échec n'a ni contexte ni thread : son coût est nul.

```js
export function activate(ctx) {
  ctx.events.on("ready", () => ctx.log.info("prêt"));
}

export function deactivate() {
  // optionnel
}
```

`activate(ctx)` est appelé une fois au démarrage du worker ; s'il lève une
exception ou si le module n'exporte pas `activate`, l'extension est désactivée
avec un message dans Settings → Extensions. `deactivate()` est appelé à la
désactivation ou au rechargement.

## Instantané d'état en lecture

Le worker lit un instantané JSON en lecture seule, mis à jour par le thread
principal (`SharedState.snapshot`). Les événements reçoivent `event.type` et
`event.snapshot`. Forme générale :

```json
{
  "tabs": {
    "count": 2,
    "active": 1,
    "list": [{ "id": 1, "title": "Accueil", "url": "https://…", "active": true }]
  },
  "history": {
    "count": 42,
    "entries": [{ "url": "https://…", "title": "Titre", "visitedAt": 1730000000 }]
  },
  "downloads": {
    "count": 1,
    "list": [{ "id": 3, "name": "fichier.pdf", "details": "…", "progress": 40,
               "knownSize": 1000, "active": true, "failed": false }]
  },
  "settings": {
    "theme_index": 0, "lightweight_ui": false, "hide_on_sites": true,
    "hide_on_videos": true, "persistent_tabs": false, "adblock_enabled": true
  },
  "theme": { "index": 0, "custom": false, "dark": true, "lightweight": false },
  "ui": { "nodes": [{ "id": "toolbar.compteur", "slot": "toolbar.extra", "kind": 3,
                      "visible": true, "enabled": true, "text": "Onglets : 2",
                      "toggleOn": false, "color": "#7cc8ff", "background": "#7cc8ff",
                      "owner": "exemple.onglets-actifs" }] },
  "commands": [{ "id": "onglets.suivant", "title": "Onglet suivant", "owner": "exemple.onglets-actifs" }]
}
```

L'historique est plafonné dans l'instantané (300 entrées les plus récentes) et
`ctx.history.search` renvoie au plus 100 résultats.

## `ctx.ui`

| Fonction | Permission | Effet |
| --- | --- | --- |
| `set(id, props)` | `ui.elements` pour un nœud ajouté, `ui.layout` pour un id existant | Applique des propriétés autorisées. |
| `show(id)` / `hide(id)` | idem | Raccourci pour `{ visible: true/false }`. |
| `setVisible(id, bool)` | idem | Modifie la visibilité. |
| `node(id)` | — | Retourne la description de l'instantané du nœud ajouté, ou `undefined`. |

Propriétés dynamiques acceptées par `set` : `visible`, `enabled`, `text` (ou
`title`), `color`, `background`, `toggleOn` (`toggle-on`/`toggle_on`), `opacity`.
Pour un id existant, seules les propriétés listées dans [`ids.md`](ids.md) sont
acceptées. Un id protégé ou inconnu lève une erreur JavaScript (ou est
journalisé) sans modifier l'interface. Une valeur refusée laisse la dernière
valeur valide en place.

```js
ctx.ui.set("toolbar.compteur", { text: "3 onglets", enabled: true });
ctx.hide("home.note");
```

## `ctx.tabs`

| Fonction | Permission | Retour / effet |
| --- | --- | --- |
| `count()` | `tabs.read` | Nombre d'onglets. |
| `active()` | `tabs.read` | Id numérique de l'onglet actif, ou `null`/`undefined`. |
| `list()` | `tabs.read` | Liste `{ id, title, url, active }`. |
| `select(id)` | `tabs.manage` | Active un onglet existant (sans navigation libre). |
| `close(id)` | `tabs.manage` | Ferme un onglet existant ; peut perdre des données non enregistrées. |

Aucune API V1 ne permet d'ouvrir une URL arbitraire ou de naviguer vers une
adresse composée.

## `ctx.history`

| Fonction | Permission | Retour / effet |
| --- | --- | --- |
| `count()` | `history.read` | Nombre d'entrées. |
| `search(query)` | `history.read` | Jusqu'à 100 entrées dont le titre ou l'URL contient `query` (insensible à la casse ; vide = tout). |
| `clear()` | `history.control` | Efface tout l'historique. |

## `ctx.downloads`

| Fonction | Permission | Retour / effet |
| --- | --- | --- |
| `count()` | `downloads.read` | Nombre de téléchargements de la session. |
| `list()` | `downloads.read` | Lignes `{ id, name, details, progress, knownSize, active, failed }` — sans chemin local. |
| `cancel(id)` | `downloads.control` | Annule un téléchargement actif existant. |
| `openFolder()` | `downloads.control` | Ouvre le dossier de téléchargement dans l'Explorateur. |

## `ctx.settings`

`get(key)` (permission `settings.read`) lit **uniquement** une clé de la liste
blanche :

`theme_index`, `lightweight_ui`, `hide_on_sites`, `hide_on_videos`,
`persistent_tabs`, `adblock_enabled`.

Toute autre clé (endpoint IA, clé API, dossier de téléchargement, coffre,
permissions, etc.) lève une erreur. Il n'existe pas de `settings.write` en V1.

## `ctx.storage`

Permission `storage`. `get(key)`, `set(key, value)`, `remove(key)` manipulent un
stockage JSON propre à l'extension, persisté dans
`extensions-data/<id>/storage.json` sur le thread principal.

- Clé : 1 à 64 caractères `[A-Za-z0-9._-]`.
- 128 clés maximum, 16 Kio par entrée, 64 Kio au total.
- `get` retourne `undefined` si la clé est absente ; `remove` retourne un booléen.
- En cas de dépassement, `set` lève une erreur et le stockage précédent est
  restauré.

```js
let visites = ctx.storage.get("visites") || 0;
ctx.storage.set("visites", visites + 1);
```

## `ctx.commands`

Permission `commands`.

- `register(id, fn)` enregistre une commande déclarée dans le manifeste (ou
  une commande valide non réservée) et associe la fonction `fn()`. L'identifiant
  est refusé s'il est réservé par le navigateur (`open-home`, `core.*`, …).
- `execute(id)` appelle directement le gestionnaire local s'il existe, sinon
  transmet la commande au navigateur (commande intégrée ou commande d'une autre
  extension). Les commandes intégrées utiles sont listées dans [`ids.md`](ids.md).

Un nœud `button` avec `command` déclenche `execute` de la même manière, et émet
l'événement `ui.click` avant sa commande.

## `ctx.events`

Permission `events`. `on(name, fn)` et `off(name, fn)` ; les noms d'événements
sont fermés :

| Événement | Émis quand |
| --- | --- |
| `ready` | Le worker est prêt (juste après `activate`). |
| `tabs.changed` | La liste, l'ordre, le titre, l'URL ou l'onglet actif change. |
| `tabs.navigated` | L'URL de l'onglet actif change vers une URL non vide. |
| `tab.closed` | Un onglet existant disparaît. |
| `history.changed` | L'historique change (ajout, suppression, effacement). |
| `downloads.changed` | La liste ou la progression des téléchargements change. |
| `settings.changed` | Un réglage de la liste blanche change. |
| `theme.changed` | Le thème (index, personnalisé, sombre, léger) change. |
| `ui.click` | Un nœud ajouté a été activé (bouton, interrupteur). |
| `command.executed` | Une commande vient d'être exécutée via l'hôte. |

Chaque gestionnaire reçoit `{ type, snapshot }`. Un gestionnaire qui lève une
exception est journalisé (`ctx.log.error` implicite) et isolé ; les autres
gestionnaires et l'interface continuent. `ready` est le bon moment pour
synchroniser l'état initial.

## `ctx.log`

`info(...args)`, `warn(...args)`, `error(...args)` : écrit dans le journal de
Settings → Extensions (300 dernières lignes globales, 200 par extension). Les
arguments sont joints par un espace (les objets sont sérialisés en JSON). Le
journal est aussi affiché dans la console de la section Extensions.

## Limites d'exécution

- Délai maximal par gestionnaire : 2 secondes (interruption du moteur).
- Mémoire QuickJS : 32 Mio ; pile : 512 Kio.
- Microtâches (`Promise`) exécutées après chaque gestionnaire (plafond
  100 000).
- Sortie worker tamponnée à 1 024 messages par extension ; les messages en trop
  sont ignorés pour protéger l'interface.
- Après **5 erreurs** (`ctx.log.error`, erreur non rattrapée ou gestionnaire
  interrompu), l'extension est automatiquement désactivée et le motif est
  affiché. Un worker qui s'arrête (par exemple si `activate` échoue) est aussi
  désactivé avec son erreur dans le journal.
- `ctx.log.info` / `warn` ne comptent pas comme des échecs.

## Exemple complet

Voir `exemples/onglets-actifs/main.js` : compteur d'onglets réagissant à
`tabs.changed`, bouton dans la barre et commandes `onglets.suivant` /
`onglets.fermer`.
