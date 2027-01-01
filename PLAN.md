# SimulNavigator — Plan d’implémentation et validation

## Version 0.5.0 — Profils & sessions (multi-session)

- [x] `src/profiles.rs` : registre `profiles.json` à la racine des données (profil « Principal » implicite, à la racine existante — aucun fichier déplacé ; profils secondaires sous `profiles\<id>\`), résolution `--profile` > `SIMUL_NAVIGATOR_PROFILE` > dernier profil utilisé > Principal, identifiants slug validés (anti-traversal), plafond de 16 profils, suppression refusée pour le Principal et le profil actif. Tests unitaires (slug/accents, arguments, persistance du registre, refus de suppression, plafond).
- [x] `main.rs` : le dossier du profil actif devient le `data_dir` de toute la session (onglets, historique, préférences, coffre, IA, bloqueur, extensions, `WebContext` WebView2) ; la valeur de `--profile` n'est plus confondue avec une URL transmise par Windows ; le marqueur « Nouveautés » reste global à la racine.
- [x] UI **Settings → Général → Profils & sessions** (`browser.slint`) : liste des profils avec badge « Actif », création par nom, confirmation de bascule (redémarrage propre : flush des sauvegardes, nouveau processus `--profile <id>`, puis fermeture) et confirmation de suppression ; cible « profils » dans la recherche de réglages.
- [ ] Validation Windows : isolation des cookies entre deux profils (connexion sur un site dans l'un, déconnexion constatée dans l'autre), onglets/historique/préférences/coffre séparés, bascule par l'UI et par `--profile`, lancement par défaut avec URL, suppression d'un profil inactif, relance après mise à jour sur le dernier profil.
- [x] Compilation release Windows x64 (`cargo xwin build --locked --release`) : `SimulNavigator.exe`, 40 719 872 octets, SHA-256 `5b65e7c60615ac61bf2542e73c2c20719628c54f52e96ebd7f23eba7acbc89d3`.
- [x] Publication de la release GitHub `v0.5.0` avec `SimulNavigator.exe` (Latest) : https://github.com/simulquest/SimulNavigator/releases/tag/v0.5.0 ; SHA-256 du fichier téléchargé identique (`5b65e7c60615ac61bf2542e73c2c20719628c54f52e96ebd7f23eba7acbc89d3`). La validation Windows manuelle ci-dessus reste à effectuer.

## Version 0.5.1 — dialogue des sessions au raccourci Ctrl+B

- [x] Raccourci configurable `profiles_shortcut_enabled/key` (défaut Ctrl+B) dans `preferences.rs`, même validation que les raccourcis IA/recherche (`input::configured_ai_key`), doublons entre les trois lettres refusés à l'enregistrement ; action clavier 13 dans le hook commun Slint/WebView2, appliquée au démarrage, à chaque création de WebView et à l'enregistrement des préférences. Test unitaire du déclenchement et des cas désactivé/sans Ctrl/avec Alt.
- [x] Dialogue plein fenêtre (`profile-dialog-open`, masque la WebView2 comme les dialogues de catégorie et de mise à jour) : liste des sessions avec badge « Actif », création par nom (Entrée ou bouton), suppression et bascule confirmées sur place, Échap/clic sur le voile pour fermer, Ctrl+B rouvre et referme. Réglage dans **Settings → Raccourcis → Sessions** avec cibles de recherche associées.
- [ ] Validation Windows : Ctrl+B depuis une page web et depuis l'interface, création/suppression/bascule dans le dialogue, lettre personnalisée via Settings → Raccourcis, refus des lettres réservées et des doublons, Échap et clic sur le voile.
- [x] Compilation release Windows x64 (`cargo xwin build --release`) : `SimulNavigator.exe`, 41 895 424 octets, SHA-256 `d3190d3e5d6a2206953d8aa48b221663ce903441a5b9e577a6d3112cdde53c47`.
- [x] Publication de la release GitHub `v0.5.1` avec `SimulNavigator.exe` (Latest) : https://github.com/simulquest/SimulNavigator/releases/tag/v0.5.1 ; SHA-256 du fichier téléchargé identique (`d3190d3e5d6a2206953d8aa48b221663ce903441a5b9e577a6d3112cdde53c47`). La validation Windows manuelle ci-dessus reste à effectuer.

## Version 0.4.8 — Spotify, Twitch et suppression des suggestions

- [x] Bloqueur Spotify : ajout de la liste officielle `ubo_lite` aux listes par défaut et à la migration des préférences existantes, avec scriptlets `trusted-*` pour neutraliser les pistes `spotify:ad:` ; cache moteur porté en `v7`.
- [x] Bloqueur Twitch : téléchargement/mise en cache validée du script communautaire vaft (fork Helli24, MIT) et injection document-start sur `twitch.tv`, avec rechargement unique des onglets Twitch lors d’une mise à jour du script.
- [x] Suggestions d’adresse : croix de suppression au survol d’une proposition ; retrait ciblé de l’historique, masquage des propositions issues des onglets sans fermer ces onglets, retour du focus au champ d’adresse.
- [x] Tests unitaires ajoutés pour le script Twitch, l’injection supplémentaire et la suppression ciblée d’une entrée d’historique.
- [x] `cargo fmt --check`, `git diff --check`, `cargo xwin check --offline --target x86_64-pc-windows-msvc --all-targets` et compilation release Windows x64 réussis.
- [x] Compilation release Windows x64 (`cargo xwin build --locked --release --target x86_64-pc-windows-msvc -j 4`) : `SimulNavigator.exe`, 39 956 992 octets, SHA-256 `6d879ce8cb6c843cd4fe8c9f760ba508e93263983caa18b2702d9ea8bd4985f2`.
- [x] Publication de la release GitHub `v0.4.8` avec `SimulNavigator.exe` (Latest) : https://github.com/simulquest/SimulNavigator/releases/tag/v0.4.8 ; SHA-256 du fichier téléchargé identique (`6d879ce8cb6c843cd4fe8c9f760ba508e93263983caa18b2702d9ea8bd4985f2`).

## Version 0.4.7 — téléchargements et veille par onglet

- [x] Actions des téléchargements terminés : boutons côte à côte **Ouvrir**, **Ouvrir l’emplacement** et **Supprimer** ; suppression du fichier sur le disque et de la ligne de la liste, erreurs affichées dans le statut.
- [x] Mise en veille individuelle des onglets au survol (lune/soleil) : adresse et historique conservés, WebView libérée immédiatement pour un onglet inactif ou au prochain changement pour l’onglet affiché ; préférence par onglet sauvegardée dans `tabs.json`, réglage global appliqué à tous les onglets.
- [x] Compilation Windows validée (`cargo xwin check --target x86_64-pc-windows-msvc --all-targets`) et `cargo fmt --check`.
- [x] Compilation release Windows x64 (`cargo xwin build --locked --release --target x86_64-pc-windows-msvc`) : `SimulNavigator.exe`, 39 894 016 octets, SHA-256 `a23ed84a7231c794cfec38a4bc69cd6bfa6e6e312a5afed076163959772f6b41`.
- [x] Publication de la release GitHub `v0.4.7` avec `SimulNavigator.exe` (Latest) : https://github.com/simulquest/SimulNavigator/releases/tag/v0.4.7 ; SHA-256 du fichier téléchargé identique (`a23ed84a7231c794cfec38a4bc69cd6bfa6e6e312a5afed076163959772f6b41`).

## Version 0.4.6 — raccourcis de l’accueil

- [x] Croix de suppression des raccourcis cliquable : la croix reste visible lorsque le pointeur la survole et son `TouchArea` n’est plus désactivé quand elle est masquée.
- [x] Molette dans la zone des raccourcis : pagination horizontale des raccourcis (accumulation d’environ 50 px par page, défilement vertical et horizontal du trackpad), sans défilement vertical de l’accueil ; une seule page laisse le défilement normal.
- [x] Compilation Slint validée (`cargo check` du harnais Slint).
- [x] Compilation release Windows x64 (`cargo xwin build --locked --release --target x86_64-pc-windows-msvc`) : `SimulNavigator.exe`, 39 672 320 octets, SHA-256 `e544f142dfc13af6db173ca7a9a645cd0b9d881ac8f976b179a36bca168f67ce`.

## Version 0.4.5 — onglet « Nouveautés » après mise à jour

- [x] `src/whats_new.rs` + `CHANGELOG.md` : notes de la release GitHub (`body`) récupérées par l’updater et enregistrées dans `whats-new.json` au moment de l’installation ; marqueur consommé une seule fois au premier démarrage de la nouvelle version ; journal local et dernière version lancée (`last-version.txt`) comme secours pour les mises à jour manuelles ; un profil déjà utilisé sans `last-version.txt` (parcours 0.4.4 → 0.4.5) est aussi reconnu comme une mise à jour ; sections « Installation » et empreintes retirées de l’affichage.
- [x] Page interne `simulnavigator://nouveautes` : document HTML sans script (CSP `default-src 'none'`), thèmes clair/sombre, Markdown assaini par `markdown::render_fragment`, lien vers la release GitHub ; `about:blank` distingué de l’accueil via `Browser::resolve_embedded_url`.
- [x] Ouverture automatique d’un nouvel onglet actif après la mise à jour (ou en arrière-plan si Windows lance SimulNavigator avec une URL) ; un onglet « Nouveautés » déjà restauré est réactivé et rechargé au lieu d’être dupliqué.
- [x] `src/search.rs` autorise l’adresse interne (non saisissable), `tabs.rs` la valide pour la restauration, l’historique ne l’enregistre pas.
- [x] Tests unitaires `whats_new.rs` (journal local, filtrage de l’installation, marqueur consommé une fois, mise à jour manuelle, page sûre) et `updater.rs` (lecture du `body`) validés dans le harnais Linux isolé ; `cargo fmt --check`, `cargo xwin check` et Clippy ciblé.
- [x] Compilation release Windows x64 et publication de la release GitHub `v0.4.5` (`SimulNavigator.exe`, 39 667 712 octets, SHA-256 `c7fc54979fdfab530a9de8ce5786b4f8bcdc33329e48f4bf6920b99c478fe9b3`, Latest) pour tester la mise à jour depuis la 0.4.4 ; commit `4851536` et tag `v0.4.5` poussés sur `main`.
- [ ] Validation Windows : la 0.4.4 propose la 0.4.5, l’installe, redémarre et ouvre l’onglet « Nouveautés » présentant les fonctionnalités ; l’onglet ne se rouvre pas au lancement suivant.

## Version 0.4.4 — test de la mise à jour automatique

- [x] Version portée à `0.4.4` (`Cargo.toml`, `Cargo.lock`) et exécutable release Windows x64 reconstruit : SHA-256 `d3472fef39219cdd21c5ffe2dbfdeb1a6ce877e5601f008e7d1ba6d285047ce5` (39 621 632 octets).
- [x] Publication de la release GitHub `v0.4.4` avec l’asset `SimulNavigator.exe` pour tester le parcours complet depuis la version 0.4.3 installée (détection, dialogue, téléchargement vérifié SHA-256, fermeture, remplacement et relance).
- [ ] Validation Windows : confirmer que l’application 0.4.3 propose la 0.4.4, l’installe puis redémarre en 0.4.4 sans nouvelle proposition de mise à jour.

## Mise à jour automatique (updater)

- [x] `src/updater.rs` : interrogation de `releases/latest` sur GitHub en HTTPS (thread d’arrière-plan, redirections contrôlées, délais bornés), comparaison numérique des versions avec pré-versions (`v0.4.3-beta` < `v0.4.3`), lecture de l’asset `SimulNavigator.exe` et de son `digest` SHA-256 GitHub.
- [x] Téléchargement en streaming avec progression, limite de taille, vérification de la taille et du SHA-256, écriture `.part` puis renommage, annulation par `AtomicBool`, nettoyage des fichiers temporaires et des anciens exécutables `.old`.
- [x] Installation par script PowerShell détaché (`-WindowStyle Hidden`, `CREATE_NO_WINDOW`) qui attend la fin du PID, sauvegarde l’exécutable en `.old`, le remplace, relance la nouvelle version puis nettoie ; vérification préalable du dossier modifiable et signalement des échecs.
- [x] Intégration `main.rs` : vérification silencieuse différée au démarrage (sautée sur profil isolé sauf `SIMUL_NAVIGATOR_UPDATE_API`), polling UI par `Timer` 80 ms via `UpdateShared`, fermeture propre de la boucle Slint avant sauvegarde, `update_installing` contre les doubles installations.
- [x] `src/ui/browser.slint` : ligne **Settings → Général → Mises à jour** (vérifier / mettre à jour / réessayer installation ou téléchargement), dialogue modal français avec phases vérification, disponible, téléchargement annulable, installation/redémarrage et erreur, focus initial sur l’action principale, Tab piégé dans le dialogue et Échap hors téléchargement/installation ; WebView2 masquée quand le dialogue est ouvert.
- [x] `src/settings_search.rs` : cible « mises-a-jour » et test de recherche « mise à jour » / « update » ; `sha2 = "0.10"` ré-ajouté dans `Cargo.toml`.
- [x] Tests unitaires `updater.rs` (comparaison de versions, parsing release/digest, API mockée 200/403/URL non sécurisée, téléchargement SHA-256/taille/annulation/nettoyage) validés dans un harnais Linux isolé ; `cargo xwin check`, `cargo fmt --check` et Clippy sur les fichiers modifiés réussis localement.
- [ ] Validation Windows : vérification GitHub réelle, dialogue, téléchargement + empreinte, remplacement de l’exécutable et relance ; contrôle visuel clavier/souris du dialogue et du thème clair.

## Glisser-déposer de fichiers dans la fenêtre

- [x] Dépôt sur l’interface Slint (barre, accueil, panneaux) : `WindowEvent::DroppedFile`/`HoveredFile` de winit, regroupement des fichiers d’un même dépôt puis ouverture du premier via `Browser::search` (validation `resolve_target`, même chemin que la saisie) et des suivants en onglets d’arrière-plan.
- [x] Dépôt sur la page WebView2 sans zone de dépôt HTML : interception de `NewWindowRequested` pour les URL `file:` (`search::is_local_file_url`) et ouverture dans l’onglet actif ; `AllowExternalDrop` reste actif et le drop HTML des sites (`<input type="file">`, zones de dépôt) n’est pas modifié.
- [x] Test unitaire `recognizes_local_file_urls_from_drops` dans `src/search.rs`.
- [x] `cargo fmt --check`, `git diff --check` et compilation Windows (`cargo xwin check`) réussis localement.
- [x] Compilation release Windows x64 (`cargo xwin build --target x86_64-pc-windows-msvc --locked --release`) et copie de `SimulNavigator.exe` : SHA-256 `7d1af875c6448e317de3b091cdb1d2b827e4fb6d5aa5e6e3e7811b37d80e7440` (36 228 608 octets).
- [ ] Contrôle manuel Windows : dépôt d’un PDF/texte sur la barre et sur une page, dépôt sur un `<input type="file">` et une zone de dépôt web, dépôt multiple, fichier non affichable (erreur affichée).

## Suppression complète de l’onglet Email

- [x] Suppression de toute la fonctionnalité Email : `src/email_*.rs`, `src/ui/email.slint`, `src/ui/icons/mail.svg`, `docs/gmail-setup.md`, `diagnostics/test-email.ps1`, `diagnostics/email-test-results.json` et `diagnostics/restyle-email.png`.
- [x] Nettoyage de l’interface et du code : onglet et panneau Email retirés de `browser.slint`, module et contrôleur Email retirés de `main.rs`, bornes d’onglets ramenées à `0..4`, callbacks et références supprimés.
- [x] Dépendances `mailparse`, `html2text` et `sha2` (devenue inutile) retirées de `Cargo.toml` et `Cargo.lock`.
- [x] Documentation et diagnostics mis à jour (`README.md`, `docs/interface-slint.md`, `docs/adblock.md`, `diagnostics/test-restyle.ps1` et rapports historiques).
- [x] `cargo fmt --check`, `git diff --check`, Clippy Windows strict et compilation des tests réussis localement.
- [x] Compilation release Windows x64 (`cargo xwin build --locked --release`) et copie de `SimulNavigator.exe` : SHA-256 `65a89f2be139ba68e5d32a7acdc9020c36ae399c7b10c20e65d3d1ec018cd5d7` (31 136 768 octets).

## Catégories et barre de navigation

- [x] Capsule de navigation droite réajustée après le retrait d’Email : 182 px (216 px avec le bouton Markdown), sans espace vide.
- [x] Les boutons renommer/supprimer d’une catégorie ne s’affichent qu’au survol ou au focus clavier.
- [x] La catégorie par défaut « Sans catégorie » peut être renommée et supprimée comme les autres (déplacement de ses onglets vers la première autre catégorie) ; modal de création avec sentinelle `-1`, persistance du nom et de l’état masqué.
- [x] `cargo fmt --check`, `git diff --check`, Clippy Windows strict et compilation release réussis.


## Barre de recherche intégrée à la page

- [x] **Ctrl+F** n’ouvre plus de fenêtre Slint séparée (`src/ui/find.slint`, `FindWindow`, `find-page`/`find-result` supprimés) : une barre de recherche est injectée directement dans le document WebView (`src/find.rs`, `src/find.js`), isolée dans un Shadow DOM pour ne pas subir les styles du site.
- [x] **Fonctionnalités** : champ de saisie, compteur `n / total` (`Aucun` sans résultat), surbrillance de toutes les occurrences (CSS Custom Highlight API), occurrence active prioritaire, boutons précédent/suivant/fermer, **Entrée** / **Maj+Entrée**, **Échap**, défilement de la page et des conteneurs internes conservé. La barre suit le thème actif (clair/sombre, six palettes, thème personnalisé et mode Interface légère).
- [x] Textes mis à jour dans le README et `docs/interface-slint.md` ; `cargo fmt --check`, `cargo xwin clippy --target x86_64-pc-windows-msvc --all-targets -- -D warnings` et vérification de syntaxe/logique du script (`node --check`, harnais JS) réussis localement.
- [ ] Contrôle visuel Windows et validation des tests d’interface (Ctrl+F sur une page réelle, thèmes clair/sombre, Interface légère).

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
- [x] **Finitions** : assistant, recherche dans la page et identifiants habillés avec les mêmes composants de verre ; aperçus d’onglets et suggestions arrondis.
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

## 4. Mini lecteur (retiré le 25/12/2026)

Le mini lecteur vidéo/audio a été retiré à la demande de l’utilisateur ; seules
les autorisations micro/caméra/capture et la détection des fichiers médias locaux
sont conservées.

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
