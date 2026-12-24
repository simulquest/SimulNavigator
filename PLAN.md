# SimulNavigator 0.4.3 — Plan d’implémentation et validation

## Actions compactes et accès micro des applications de bureau (0.4.3)

- [x] **Historique** : l’action « Ouvrir » de chaque ligne est remplacée par un bouton d’icône seul `NavButton` 30 × 30 (`icons/open.svg`), identique pour toutes les lignes et aligné à l’extrémité droite grâce au texte extensible ; le libellé accessible « Ouvrir <adresse> » et l’activation clavier sont conservés.
- [x] **Téléchargements** : l’action « Ouvrir le dossier » devient le même bouton d’icône compact 30 × 30 (`icons/folder.svg`), aligné à droite de la rangée après un espace extensible, avec libellé accessible conservé.
- [x] **Microphone et caméra** : SimulNavigator est une application de bureau Win32 classique et n’apparaît pas dans la liste des applications individuelles de Windows ; les réglages, statuts et le README expliquent désormais qu’il faut activer l’interrupteur global « Laisser les applications de bureau accéder au microphone » (ou à la caméra) en bas de Confidentialité et sécurité → Microphone / Caméra. Les URI `ms-settings:privacy-microphone` et `ms-settings:privacy-webcam` sont vérifiées par un test unitaire.
- [x] `cargo fmt --check`, `git diff --check` et Clippy Windows strict (`--all-targets -D warnings`) réussis localement.
- [x] [Validation Windows 0.4.3](https://github.com/simulquest/SimulNavigator/actions/runs/51652725766) : 131 tests unitaires Windows réussis, compilation native et 61 contrôles d’interface (dont actions Ouvrir compactes, icône seule et alignées à droite pour l’historique et le dossier de téléchargement, puis `getUserMedia` simulé et navigation).
- [x] Compilation release Windows x64 (`cargo xwin build --locked --release`) et copie de `SimulNavigator.exe` : SHA-256 `143a412190f0512c24a3ba4cea9744c348142082b3d48896056b4bb0e305fa41`.
- [x] Publier [SimulNavigator.exe 0.4.3](https://github.com/simulquest/SimulNavigator/releases/download/v0.4.3/SimulNavigator.exe) (version stable la plus récente) : SHA-256 `143a412190f0512c24a3ba4cea9744c348142082b3d48896056b4bb0e305fa41`, identique au fichier local et au téléchargement.
- [x] [Validation du téléchargement 0.4.3](https://github.com/simulquest/SimulNavigator/actions/runs/51654052792) : empreinte confirmée et 61 contrôles d’interface réussis sur l’exécutable publié (dont actions Ouvrir compactes de l’historique et du dossier de téléchargement).

## Correctifs autorisations et barre d’onglets (0.4.2)

- [x] **Micro et caméra réellement accessibles** : quand un accès est activé dans Settings, la réponse WebView2 passe de `Default` à `Allow` (avec `SavesInProfile(false)` pour que la désactivation reprenne effet) ; les autres permissions restent refusées.
- [x] **Bouton de pliage des onglets près de Retour** : la capsule de navigation garde toujours le bouton `panel.svg` à côté de la flèche Retour, avec les libellés « Masquer les onglets (n) » / « Afficher les onglets (n) » ; en dehors du navigateur, il ouvre celui-ci avec la barre latérale.
- [x] [Validation Windows 0.4.2](https://github.com/simulquest/SimulNavigator/actions/runs/51625158369) : 130 tests unitaires Windows réussis, compilation native et 55 contrôles d’interface (onglets pliables/dépliables près de Retour, `getUserMedia` refusé par défaut puis autorisé après activation, préférences et navigation).
- [x] Publier [SimulNavigator.exe 0.4.2](https://github.com/simulquest/SimulNavigator/releases/download/v0.4.2/SimulNavigator.exe) (version stable la plus récente) : SHA-256 `6d67806037f4d3a28257d1c0cc98670f19c27b0a6631cb8f8f3b6eab2109d11d`, identique au fichier local et au téléchargement.
- [x] [Validation du téléchargement 0.4.2](https://github.com/simulquest/SimulNavigator/actions/runs/51626525821) : empreinte confirmée et 55 contrôles d’interface réussis sur l’exécutable publié.

## Barre de recherche unifiée (0.4.1)

- [x] La barre de recherche propre aux Settings est supprimée : la barre d’adresse par défaut devient « Rechercher un paramètre » uniquement dans les Settings (placeholder, libellé accessible, saisie et Entrée adaptés, sélecteur de moteur et étoile masqués), avec ses suggestions ancrées sous le champ. Hors des Settings, la même barre redevient l’adresse web. Ctrl+L reste dans les Settings pour focaliser la recherche sans quitter la page.
- [x] **Navigation latérale repliable** : bouton dans l’en-tête de la barre latérale des Settings pour la masquer, bouton en tête du contenu pour la réafficher.
- [x] [Validation Windows 0.4.1](https://github.com/simulquest/SimulNavigator/actions/runs/51620513722) : 130 tests unitaires Windows réussis, compilation native et scénarios onglets persistants / MP4 local / préférences.
- [x] Publier [SimulNavigator.exe 0.4.1](https://github.com/simulquest/SimulNavigator/releases/download/v0.4.1/SimulNavigator.exe) (version stable la plus récente) : SHA-256 `270d6a14c4460bd72bba3235b4a23b584d077a06e1234f31047b04ecdceb1a7e`, identique au fichier local.
- [x] [Validation du téléchargement 0.4.1](https://github.com/simulquest/SimulNavigator/actions/runs/51620319130) : empreinte confirmée et 47 contrôles d’interface réussis (barre unique de recherche de paramètres, suggestions « micro », « océan », « interface légère » avec focus, navigation latérale masquable/réaffichée au clic).

## Réglages cherchables, navigation latérale et panneau d’onglets retravaillé

- [x] **Recherche de paramètres** : champ en tête des Settings avec suggestions dynamiques sous le champ au fil de la frappe (index Rust insensible aux accents et à la casse, `src/settings_search.rs`). Choisir une suggestion — clic ou Entrée — ouvre la section, surligne le réglage (3,5 s) et lui donne le focus, par exemple « interface légère ».
- [x] **Navigation latérale des Settings** : les huit sections passent dans une barre latérale de gauche à boutons de taille uniforme, à la place des rangées supérieures.
- [x] **Panneau d’onglets épuré** : suppression du champ « Adresse ou recherche… » et du bouton « Ajouter sans charger » du panneau, et suppression de la ligne « Actif : … ».
- [x] **Catégories en modal** : création (« + Catégorie ») et renommage (« ✎ ») dans un modal interne au panneau, au lieu des formulaires en bas du panneau.
- [x] **Glisser-déposer** : le bouton « Ranger ici » est remplacé par un glisser-déposer des onglets vers les en-têtes de catégories (Slint `DragArea`/`DropArea`, surlignage de la cible, dépôt aussi sur « Sans catégorie »), sans changer l’onglet actif.
- [ ] Contrôle manuel du glisser-déposer à la souris et du rendu du modal sur grand écran / thème clair.

## Correctifs 0.3.1

- [x] **Mini lecteur sur les sites** : la barre ne s’affiche plus pour un élément video/audio seulement préchargé, caché ou jamais lu. Sur un site, elle apparaît quand le média est réellement en lecture (et reste ensuite disponible en pause). Les fichiers média ouverts directement conservent la barre dès le chargement.
- [x] **Arrière-plan** : les halos sont désormais de grands dégradés radiaux centrés sur les coins, qui atteignent le transparent avant les bords (fondu continu, sans couture carrée) ; le second fond de l’accueil, qui découpait les halos, est supprimé.
- [x] **Réglages découpés** : huit sections — Général, Bloqueur, Autorisations, Apparence, Raccourcis, Vidéos, Intégration IA, Mots de passe — au lieu de quatre ; « Général » ne contient plus que l’historique, la barre de navigation et le navigateur par défaut.

## Correctif « verre liquide » (theme-correctif/)

- [x] **Fond et verre** : composant `Glass` (dégradé translucide, liseré supérieur, ombre douce) dans `design.slint`, halos haut-droit/bas-gauche conservés, mode léger plein sans ombre ni liseré.
- [x] **Barre** : trois capsules de verre de 44 px séparées de 10 px avec marges de 16 px (hauteur totale 76 px synchronisée avec `TOOLBAR_HEIGHT`) ; boutons d’icône 30 × 30. Le bouton « Onglets (n) » reste en tête du panneau et un bouton « Masquer/Afficher les onglets (n) » est toujours placé près de Retour dans la capsule de navigation.
- [x] **Onglets** : panneau de verre de 216 px (zone réservée 248 px), lignes de 38 px, onglet actif en carte claire, « × » compact, actions de catégorie renforcées au survol/focus, formulaire de catégorie replié derrière « + Catégorie ».
- [x] **Accueil** : colonne centrée, salutation 46 px en graisse 200, tuiles de raccourcis 64 × 64 (rayon 22, espace 30, libellé dessous), liste récente de 520 px en cartes de rayon 20 espacées de 12 px, dialogue d’ajout et défilement conservés.
- [x] **Historique et téléchargements** : colonne centrée de 760 px, titres 34 px en graisse 200, cartes de verre de rayon 20, barre de progression de 4 px en dégradé.
- [x] **Réglages** : colonne centrée de 760 px, sections en capsules, chaque option dans une carte translucide avec interrupteur à droite ; sélecteur de thème et thème personnalisé conservés.
- [x] **Finitions** : email, assistant, recherche dans la page et identifiants habillés avec les mêmes composants de verre ; aperçus d’onglets et suggestions arrondis.
- [ ] Contrôle visuel manuel à 640 × 420, en thème clair et au clavier (voir §6).

Les cases cochées indiquent les travaux réalisés. Les contrôles manuels restant à effectuer sont distingués des tests automatisés.

## Interface et thèmes

- [x] Reprendre l’interface Slint fournie : rendu Skia, barre de 48 px et panneau d’onglets de 248 px.
- [x] Propager les six palettes, le mode clair/sombre et le mode léger aux fenêtres secondaires.
- [x] Charger une palette `.json` ou `.theme` avec le sélecteur Windows, valider les couleurs et conserver le choix dans `preferences.json`. Voir [le format des thèmes](docs/themes.md) et [l’exemple](themes/exemple.json).
- [x] Sélectionner Océan dans Settings sous Windows et vérifier l’enregistrement de cette palette.
- [ ] Contrôle visuel : importer puis remplacer une palette, redémarrer, vérifier les fenêtres secondaires et retirer la palette.

## 1. Suggestions

- [x] Ancrer la liste à l’origine cliente Win32 (`ClientToScreen`), sous le champ et la barre d’outils, avec une marge de 4 px logiques.
- [x] Borner la largeur, recalculer la position après déplacement ou redimensionnement et masquer la liste à la perte du contexte de saisie.
- [x] Tester les calculs de géométrie à différentes échelles dans `src/main.rs`.
- [x] Sous Windows, cliquer dans la barre, saisir une lettre et mesurer les limites de la fenêtre de suggestions pour vérifier qu’elle commence sous le champ et couvre sa largeur.
- [ ] Contrôle visuel : déplacer la fenêtre entre deux écrans à 125 % et 150 %, poursuivre la saisie et choisir une suggestion.

## 2. Autorisations

- [x] Refuser les nouvelles demandes de micro et caméra par défaut. Le bouton de Settings active les deux et enregistre ce choix. Les interrupteurs permettent de les gérer séparément.
- [x] Pour un accès activé, accorder directement la permission au site (`Allow`) : WebView2 ne présente pas de dialogue fiable pour le micro et la caméra dans ce contexte. `SavesInProfile(false)` empêche l’accord ou le refus de devenir permanent dans le profil du site. Fournir des raccourcis vers la confidentialité Windows et un réglage indépendant de partage d’écran (`ScreenCaptureStarting` sur les runtimes compatibles).
- [x] Tester les décisions et la sérialisation des préférences.
- [x] Activer le bouton dans Settings sous Windows et vérifier que les préférences enregistrées autorisent le micro et la caméra et laissent le partage d’écran désactivé.
- [ ] Essayer `getUserMedia` avec des périphériques réels, avant et après activation, puis avec l’accès refusé par Windows. Fermer la page pour arrêter un flux existant. (Le diagnostic Windows vérifie déjà `getUserMedia` avec un périphérique simulé : refus par défaut puis autorisation après activation.)

## 3. Onglets persistants

- [x] Charger chaque page lors de sa première sélection. L’option est désactivée par défaut ; la désactiver libère les contrôleurs inactifs.
- [x] Conserver les WebViews, navigations, chargements et états média par onglet quand l’option est activée. Séparer les états du bloqueur de publicités. Réserver la suspension facultative aux pages cachées éligibles.
- [x] Tester les métadonnées et la navigation en arrière-plan. Vérifier sous Windows avec deux pages locales sans cache : A → B → A, une requête par page, puis fermeture de B sans recharger A.
- [ ] Contrôle manuel : formulaire non envoyé, position de défilement, vidéo en arrière-plan et bascule du réglage en cours de session.

## 4. Mini lecteur

- [x] Détecter les URL locales et les éléments HTML5 du document principal. Échanger des états bornés via `SIMULMEDIA:` et des commandes prédéfinies.
- [x] Réserver 64 px sous la page pour la lecture/pause, la position, le volume, le mode muet, la vitesse, le plein écran et le masquage.
- [x] Tester les extensions, les messages et les commandes dans `src/media.rs`.
- [x] Vérifier sur un fichier local `Vidéo locale.mp4` : titre, affichage des commandes, vitesse 1,25×, sourdine, lecture, pause et fermeture du mini lecteur. Vérifier au retour que l’onglet précédent est rechargé lorsque la persistance est désactivée.
- [ ] Contrôle manuel : déplacer les curseurs de position et de volume pendant la lecture, essayer le plein écran et F11, puis une vidéo HTML5 en ligne.

## 5. Aperçus au survol

- [x] Utiliser `CapturePreview` après le chargement et au survol. Réduire les PNG en mémoire à 300 × 150 maximum et conserver au plus une miniature par onglet.
- [x] Afficher le titre et l’adresse dans `TabPreviewWindow` à droite du panneau, avec une indication lorsque la capture manque. Ignorer les captures périmées et vider le cache à la fermeture de l’onglet.
- [x] Vérifier sous Windows la présence d’une image à droite de la ligne, le maintien de la fenêtre pendant le survol et sa fermeture à la sortie du pointeur.
- [ ] Contrôle visuel : comparer les aperçus après navigation, changement rapide d’onglet et fermeture, avec et sans persistance.

## 6. Validation et distribution Windows x64

- [x] `cargo fmt --check`, `git diff --check`, Clippy sur toutes les cibles Windows avec `-D warnings`.
- [x] [Validation Windows 0.2.2](https://github.com/simulquest/SimulNavigator/actions/runs/51476212032) : 124 tests unitaires réussis, compilation native et deux scénarios d’interface sur profil isolé.
- [x] `cargo xwin build --locked --release --target x86_64-pc-windows-msvc -j 4` avec `Cargo.lock`, Slint et Skia. Vérifier le format PE32+ GUI x86-64 et copier `SimulNavigator.exe` à la racine du projet.
- [x] Pousser les sources et la documentation sur `origin/main` en excluant `target/`, la copie de référence `SimulNavigator-themes/` et les binaires de Git.
- [x] Publier [SimulNavigator.exe 0.2.2](https://github.com/simulquest/SimulNavigator/releases/download/v0.2.2/SimulNavigator.exe) et comparer le SHA-256 à celui du fichier local : `93b8546a2f2b9975844ca54d476b80697468a205e5cfded8b408bfc4d9a33c16`.
- [x] [Validation du téléchargement sous Windows](https://github.com/simulquest/SimulNavigator/actions/runs/51476212022) : empreinte confirmée et 40 contrôles réussis, dont 18 avec `-Persistent` et 22 avec `-Media` (étapes de démarrage communes).
- [x] [Validation Windows 0.3.0](https://github.com/simulquest/SimulNavigator/actions/runs/51596056145) : 124 tests unitaires réussis, compilation native et scénarios onglets persistants / MP4 local / préférences sur la nouvelle interface.
- [x] Publier [SimulNavigator.exe 0.3.0](https://github.com/simulquest/SimulNavigator/releases/download/v0.3.0/SimulNavigator.exe) (version stable la plus récente) et comparer le SHA-256 au fichier local : `e81ed76c3075d570e5a5e1196fabcde9ad1bc751b56f426916692c7d5bdd1f4f`.
- [x] [Validation du téléchargement 0.3.0](https://github.com/simulquest/SimulNavigator/actions/runs/51596103245) : empreinte confirmée et 40 contrôles d’interface réussis sur l’exécutable publié.
- [x] [Validation Windows 0.3.1](https://github.com/simulquest/SimulNavigator/actions/runs/51602319553) : 125 tests unitaires réussis (dont le garde-fou du mini lecteur), compilation native et scénarios onglets persistants / MP4 local / préférences avec les huit sections.
- [x] Publier [SimulNavigator.exe 0.3.1](https://github.com/simulquest/SimulNavigator/releases/download/v0.3.1/SimulNavigator.exe) (version stable la plus récente) : SHA-256 `e3d5cb33db51e2c0ff59b755dcc5495fb20678ef04a85858bf8da7c689bcea7f`, identique au fichier local.
- [x] [Validation du téléchargement 0.3.1](https://github.com/simulquest/SimulNavigator/actions/runs/51602319561) : empreinte confirmée et 40 contrôles d’interface réussis sur l’exécutable publié.
- [x] [Validation Windows 0.4.0](https://github.com/simulquest/SimulNavigator/actions/runs/51607871703) : 130 tests unitaires réussis (dont la recherche de réglages et `move_tab`), compilation native et scénarios onglets persistants / MP4 local / préférences.
- [x] Publier [SimulNavigator.exe 0.4.0](https://github.com/simulquest/SimulNavigator/releases/download/v0.4.0/SimulNavigator.exe) (version stable la plus récente) : SHA-256 `8c1d3cda297bb852ddac7f789a21f368593563b6e7dc9a1b61ce216021094a85`, identique au fichier local.
- [x] [Validation du téléchargement 0.4.0](https://github.com/simulquest/SimulNavigator/actions/runs/51607871896) : empreinte confirmée et 43 contrôles d’interface réussis, dont la navigation par la recherche de paramètres (« océan », « interface légère » focalisé après suggestion).
