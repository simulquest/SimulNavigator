# SimulNavigator

Un petit navigateur de bureau en **Rust**, conçu pour faire des recherches internet sous **Windows 10/11**. Le moteur WebView2 affiche les vrais sites dans la fenêtre, sans serveur ni application Node.js.

**[Télécharger SimulNavigator pour Windows x64](https://github.com/simulquest/SimulNavigator/releases/latest/download/SimulNavigator.exe)** · [Notes de version](https://github.com/simulquest/SimulNavigator/releases/latest) · [Plan et validation](PLAN.md)

Utilisez une version à jour du [runtime Edge WebView2](https://developer.microsoft.com/microsoft-edge/webview2/). Si Windows signale qu'une bibliothèque `MSVCP140` ou `VCRUNTIME140` manque, installez le [redistribuable Visual C++ x64 de Microsoft](https://aka.ms/vs/17/release/vc_redist.x64.exe).

## Intégration Windows

**Settings → Général → Définir SimulNavigator par défaut** enregistre l'application (navigateur HTTP/HTTPS et « Ouvrir avec » pour PDF, images, audio, vidéos, fichiers texte et code source) puis ouvre les Paramètres Windows : le choix final du navigateur par défaut revient toujours à l'utilisateur, Windows protégeant ce réglage.

Un clic droit sur un fichier local → **Ouvrir avec → SimulNavigator** lance le navigateur directement sur une URL `file:` ; un lien web ouvert avec SimulNavigator s'affiche aussi directement.

## Fonctionnalités

- **Mise à jour automatique** : au démarrage (sauf profil de test isolé), SimulNavigator interroge la dernière release publiée sur GitHub (`simulquest/SimulNavigator`) et compare le numéro de version à celui de l'application. Si une version plus récente existe, un dialogue demande « Voulez-vous télécharger la dernière version ? ». Après accord, l'exécutable `SimulNavigator.exe` est téléchargé dans le dossier temporaire avec contrôle de la taille et de l'empreinte SHA-256 publiée par GitHub, puis un script PowerShell détaché attend la fermeture propre de l'application (sauvegarde comprise), remplace l'exécutable et relance la nouvelle version. Au redémarrage, un nouvel onglet **Nouveautés** (`simulnavigator://nouveautes`) présente les fonctionnalités et corrections de la version installée : les notes de la release GitHub sont enregistrées pendant l'installation puis affichées hors ligne dans une page adaptée aux thèmes clair et sombre, avec un lien vers la release complète ; le journal local `CHANGELOG.md` sert de secours, y compris pour une mise à jour manuelle ou depuis une version antérieure à 0.4.5 (profil existant sans dernière version mémorisée). **Settings → Général → Mises à jour** permet aussi de vérifier, télécharger, annuler un téléchargement ou relancer l'installation. Les échecs (réseau, empreinte incorrecte, dossier non modifiable) sont signalés en français dans le dialogue. Variables réservées aux tests : `SIMUL_NAVIGATOR_UPDATE_API` (URL de l'API mockée, autorise aussi la vérification automatique sur profil isolé), `SIMUL_NAVIGATOR_UPDATE_DIR` (dossier de téléchargement) et `SIMUL_NAVIGATOR_UPDATE_TARGET` (exécutable à remplacer).
- **Bloqueur de publicités intégré** : listes EasyList, EasyPrivacy, Liste FR et listes uBlock officielles (filtres, Quick fixes, Unbreak — mises à jour automatiques en arrière-plan), blocage réseau des publicités et traceurs tiers, masquage cosmétique des éléments dans les pages, scriptlets anti-publicité avec permission « trusted » (y compris les règles YouTube de uBlock Quick fixes), garde anti-redirections pour les chaînes de pages publicitaires, mode renforcé, exceptions par site, sélecteur « cliquer pour masquer » et listes personnalisées — réglages dans **Settings → Bloqueur**. YouTube modifie régulièrement ses défenses : les pubs vidéo sont réduites par les scriptlets uBlock, sans garantie absolue ; certaines publicités intégrées au flux vidéo peuvent encore échapper au blocage réseau.
- Barre unique pour rechercher ou ouvrir une adresse web.
- Google par défaut ; Bing au choix.
- Retour, avance, actualisation et page d'accueil.
- Indicateur de chargement et interface en français.
- Interface **Slint**, avec boutons compacts, adresse arrondie et thème clair/sombre.
- Les pages web s'affichent dans WebView2. Slint dessine la barre d'outils et les panneaux.
- Bouton du moteur : clic ou flèches pour passer de Google à Bing.
- **Multi-onglets légers** : panneau **Onglets**, création (**+ / Ctrl+T**), fermeture (**× / Ctrl+W**) et navigation précédente/suivante indépendante pour chaque onglet pendant la session.
- **Catégories repliables** : créer et renommer via un modal interne au panneau (« + Catégorie » ou « ✎ »), replier/déplier, et **glisser-déposer** un onglet sur l'en-tête d'une catégorie pour l'y ranger (y compris « Sans catégorie »). Supprimer une catégorie conserve ses onglets dans **Sans catégorie**.
- **Chargement à la demande** (défaut) : les onglets inactifs ne conservent que leur titre et leur adresse. Une seule WebView2 affiche la page sélectionnée ; changer d'onglet décharge l'ancienne page et recharge la nouvelle. Activez **Settings → Général → Onglets persistants** pour garder une WebView2 par onglet : la page n'est pas rechargée au changement d'onglet et conserve vidéo, défilement et formulaires. Désactiver l'option libère les WebViews inactives. Au survol d'un onglet, le bouton lune/soleil permet aussi de le **mettre en veille** individuellement (adresse conservée, WebView libérée) ou de le **garder en mémoire** à l'inverse du réglage global ; ce choix est sauvegardé dans `tabs.json` et le changement du réglage global s'applique à tous les onglets. Replier une catégorie ne ferme pas la page active.
- **Aperçu au survol** : à droite du panneau, retrouvez le titre, l'adresse et la dernière capture disponible. Une page encore jamais ouverte reste déchargée. Les miniatures sont conservées en mémoire et supprimées à la fermeture de l'onglet.
- Les liens demandant une nouvelle fenêtre créent un onglet non chargé ; son nom affiché est celui du domaine avant la première visite, le titre réel est mémorisé après le chargement.
- Les titres, adresses, catégories et leur état replié sont sauvegardés dans `tabs.json` (200 onglets et 32 catégories maximum). Au redémarrage, aucune page sauvegardée n'est chargée automatiquement : cliquez sur un onglet pour l'ouvrir. Le bouton **Onglets** de l'en-tête du panneau ou celui placé près de la flèche **Retour** masque ou affiche la barre latérale.
- La pause de l'historique ne désactive pas la sauvegarde des onglets ouverts : leurs titres et adresses restent dans `tabs.json`. Fermer un onglet retire ces métadonnées de ce fichier, sans effacer l'historique, les cookies ni le cache.
- **Profils & sessions (multi-session)** : **Settings → Général → Profils & sessions** permet de créer des profils nommés (16 maximum), de basculer entre eux par un redémarrage propre de l'application et de supprimer un profil inactif. Chaque profil a son propre dossier (cookies/cache WebView2, onglets, historique, préférences, mots de passe, réglages IA et bloqueur, extensions) : deux comptes sur le même site ne se mélangent pas d'un profil à l'autre. Le profil historique devient **Principal** et reste à la racine `%LOCALAPPDATA%\SimulNavigator` (aucune donnée déplacée) ; les autres vivent dans `profiles\<id>\` avec le registre `profiles.json` à la racine. Au lancement, `--profile <nom>` (ou `SIMUL_NAVIGATOR_PROFILE`) choisit un profil ; sans indication, le dernier utilisé s'ouvre. L'onglet « Nouveautés » après mise à jour reste global (une seule fois, quel que soit le profil). Les fichiers téléchargés sur le disque (dossier Windows Téléchargements) sont partagés : seul le réglage du dossier de destination est propre à chaque profil. Supprimer un profil inactif efface son dossier entier ; le Principal ne peut pas être supprimé. **Ctrl+B** (configurable et désactivable dans **Settings → Raccourcis → Sessions**, lettre au choix sauf réservées et différentes de celles de l'IA et de la recherche dans la page) ouvre un dialogue plein fenêtre listant les sessions : création par nom, suppression confirmée et bascule confirmée (redémarrage) s'y font sur place, Échap ou un clic sur le voile ferme le dialogue.
- Vidéos en plein écran : barre masquée, révélée en approchant la souris du bord supérieur, puis masquée lorsque la souris quitte la barre.
- Outils de développement de la page : **F12** (fenêtre séparée).
- Habillage « verre liquide » : barre en trois capsules translucides, panneaux et cartes en verre (dégradé, liseré supérieur et ombre douce, sans flou d'arrière-plan), halos colorés et survols animés. Six thèmes intégrés (Menthe, Forêt, Océan, Nébuleuse, Ambre, Corail), thème clair/sombre et chargement de thèmes personnalisés au format JSON dans **Settings → Apparence** (voir [docs/themes.md](docs/themes.md)). Le mode **Interface légère** remplace le verre par des panneaux pleins, sans ombres, halos ni animations.
- **Recherche de réglages** : dans **Settings**, la barre d'adresse devient « Rechercher un paramètre » (il n'y a pas de second champ) ; tapez par exemple « vidéo », « interface légère » ou « micro » — les suggestions correspondantes s'affichent sous la barre au fil de la frappe. Choisir une suggestion (clic ou Entrée) ouvre la bonne section, surligne le réglage et lui donne le focus. Hors des Settings, la même barre redevient l'adresse web. Les sections sont regroupées dans une barre latérale à boutons de taille uniforme, qu'un bouton en tête permet de masquer puis de réafficher.
- **Extensions et personnalisation** : **Settings → Extensions** permet d'importer un dossier ou une archive ZIP, d'activer/désactiver, réordonner, recharger et supprimer les extensions installées, avec un écran de consentement par permission, un journal de console et le bouton **Revenir à l'interface par défaut**. Les extensions V1 (manifeste `extension.json` + module JavaScript optionnel exécuté dans un worker QuickJS isolé) peuvent modifier la barre, l'accueil, les onglets, l'historique, les téléchargements, Settings, le mini-lecteur, le fond (uni, dégradé, image ou carrousel local) et ajouter des nœuds dans des emplacements dédiés, sans jamais toucher à la barre d'adresse, à Settings → Autorisations, à Settings → Extensions ni aux dialogues de consentement. Le lancement avec `--safe-mode` ignore toutes les extensions. Quatre exemples sont fournis dans `exemples/` et documentés dans [docs/extensions/manifeste.md](docs/extensions/manifeste.md) (voir aussi [API](docs/extensions/api.md), [identifiants](docs/extensions/ids.md), [permissions](docs/extensions/permissions.md), [exemples](docs/extensions/exemples.md) et [migration des thèmes](docs/extensions/migration-themes.md)).
- **Ctrl+I** sur une sélection dans la page ouvre l'IA et préremplit le message, sans envoi automatique. Activable et configurable en **Settings → Raccourcis** (Ctrl + une lettre non réservée). Les champs de mot de passe sont exclus ; les sélections dans les cadres inter-origines ne sont pas accessibles.
- **Ctrl+F** affiche une barre de recherche intégrée directement à la page (compteur d'occurrences, précédent/suivant, **Entrée** / **Maj+Entrée**, **Échap** pour fermer), aux couleurs du thème actif. Le raccourci est configurable dans **Settings → Raccourcis**. **Ctrl+← / Ctrl+→** et **Alt+← / Alt+→** naviguent dans l'historique ; chacune des deux combinaisons peut être désactivée dans ces réglages.
- La recherche surligne toutes les occurrences et fait défiler la page et ses conteneurs défilants pour révéler l'occurrence active, en la centrant lorsqu'elle est hors de l'écran.
- Accueil avec salutation horaire, **Activité récente** (six dernières visites, indépendante du filtre Historique) et grille de **Raccourcis**. Logos SVG stylisés intégrés pour douze services ; initiale colorée pour les autres, sans téléchargement de favicon ni capture de page. **+** ajoute une adresse sans la charger ; **×** supprime un raccourci. Pas de bouton IA dans la barre ; accès par raccourci ou **Settings → Intégration IA → Ouvrir l'assistant**.
- Masquage de la barre sur les sites, configurable dans **Settings → Général**. Réglage indépendant pour le plein écran dans **Settings → Vidéos** ; désactivez l'option pour une barre toujours visible. Le haut de la fenêtre la révèle et Ctrl+L garde la saisie visible.
- Raccourcis sur l'accueil : cliquez sur l'étoile au bout de la barre d'adresse pour sauvegarder le site affiché avec son titre. Suppression depuis l'accueil. Les préférences et raccourcis sont conservés dans `preferences.json` dans le dossier de données de l'application.
- Onglet **Historique** : dernières pages, filtre titre/adresse, réouverture et suppression avec confirmation. Les actions de réouverture par ligne sont des boutons d'icône compacts 30 × 30 alignés à droite, sans texte visible (libellé accessible « Ouvrir <adresse> »). Les 1 000 dernières adresses distinctes sont conservées entre les lancements. Pendant la saisie dans la barre, jusqu'à huit entrées correspondantes sont proposées, issues de l'historique **et** des onglets sauvegardés, sans doublon (cinq visibles, le reste défile) ; **Échap** ou un clic sur la page ferme la liste.
- Un chemin Windows (`C:\Users\…\rapport.pdf`, `\\serveur\partage\film.mp4`, `C:\projet\requete.sql`) ou une URL `file:` saisi dans la barre ouvre directement le PDF, l'image, l'audio, la vidéo ou le fichier texte/code dans WebView2. Les autres types de fichiers sont refusés. La lecture des fichiers dépend des codecs de WebView2 et de Windows ; **F11** permet de sortir du plein écran.
- **Glisser-déposer un fichier** sur la fenêtre (barre, accueil, panneaux ou page web) ouvre directement ce fichier dans l'onglet actif, comme s'il avait été saisi dans la barre ; plusieurs fichiers déposés ensemble ouvrent le premier dans l'onglet actif et les suivants en arrière-plan. Les sites qui acceptent des fichiers en glisser-déposer (`<input type="file">`, zones de dépôt HTML) continuent de les recevoir normalement.
- **Fichiers Markdown** (`.md`, `.markdown`) : un bouton **MD** apparaît dans la barre près de l'adresse et interprète le fichier (titres, listes, tableaux, blocs de code, liens, images relatives) ; un second clic revient au code brut. Le rendu est local, sans changer l'adresse ni l'historique, et n'exécute ni le HTML brut ni les scripts contenus dans le fichier.
- **Settings → Général → Mettre l'historique en pause / Activer l'historique** : changement immédiat, conservé entre les lancements. La pause ne modifie pas les entrées existantes et les pages consultées pendant la pause ne sont pas ajoutées rétroactivement.
- Onglet **Téléchargements** : progression réelle (pourcentage et octets reçus), états terminé/annulé/interrompu et annulation. Chaque transfert terminé propose trois boutons côte à côte : **Ouvrir** le fichier, **Ouvrir l'emplacement** dans l'Explorateur et **Supprimer** le fichier (retiré du disque et de la liste). Le compteur de l'onglet indique les transferts actifs, qui continuent pendant la navigation et dans les autres onglets.
- Dossier de téléchargement : dossier Windows **Téléchargements** par défaut ; **Parcourir…** ou saisie du chemin puis **Enregistrer le dossier** pour le changer. L'action **Ouvrir le dossier** est un bouton d'icône compact aligné à droite de la rangée. Le choix est conservé dans `preferences.json` et s'applique aux prochains transferts, sans déplacer ceux en cours. Les noms déjà utilisés reçoivent un suffixe, sans écraser les fichiers existants. La liste conserve les 100 derniers transferts terminés de la session ; aucun fichier téléchargé n'est ouvert automatiquement.
- **Identifiants et mots de passe** : icône de clé dans la barre pour lire un formulaire rempli, confirmer sa sauvegarde ou remplir un compte enregistré. **Settings → Mots de passe** permet aussi l'ajout manuel, l'import d'un CSV Edge/Chrome, le filtre, la modification du mot de passe et la suppression confirmée.
- **Assistant IA** : fenêtre séparée avec titre et adresse de la page courante, accessible par **Ctrl+I** ou **Settings → Intégration IA → Ouvrir l'assistant**. Chaque message relit et transmet le texte de cette page (100 000 caractères maximum). La navigation réinitialise la conversation et les réponses de l'ancienne page sont ignorées.
- **Caméra et microphone** : les demandes sont refusées par défaut. Dans **Settings → Autorisations**, cliquez sur **Autoriser le micro et la caméra** pour activer les deux, ou choisissez les accès séparément puis cliquez sur **Enregistrer**. Une fois un accès activé, les sites qui le demandent sont autorisés directement ; désactivez-le pour refuser à nouveau les demandes suivantes. SimulNavigator est une application de bureau Windows classique (Win32) : elle n'apparaît normalement **pas** dans la liste des applications individuelles de **Paramètres → Confidentialité et sécurité → Microphone** (ni Caméra). Son accès dépend de l'interrupteur global **« Laisser les applications de bureau accéder au microphone »** (Windows 10 : « Autoriser les applications de bureau à accéder au microphone » ; équivalent pour la caméra), placé en bas de cette page : s'il est désactivé, aucun réglage de l'application ne peut débloquer le micro. Les boutons **Paramètres Windows — microphone/caméra** ouvrent la bonne page ; sur les versions récentes de Windows où un réglage par application de bureau est proposé, SimulNavigator peut y apparaître après sa première demande. Un changement concerne les prochaines demandes ; fermez la page pour arrêter une capture en cours.
- **Partage d'écran** : réglage indépendant désactivé par défaut. Le blocage nécessite un runtime WebView2 récent exposant `ScreenCaptureStarting`. Le choix de la fenêtre à partager reste dans WebView2.
- Onglet **Settings** : endpoint personnalisé, modèle et clé API pour un service compatible **OpenAI Chat Completions**. La clé est chiffrée par Windows et conservée entre les lancements dans `ai-key.json` ; laisser le champ vide supprime la clé enregistrée.

## Sauvegarder les identifiants

Sur une page de connexion, saisissez votre identifiant et votre mot de passe, puis cliquez sur la **clé → Lire les identifiants de la page → Enregistrer les identifiants → Confirmer l'enregistrement**, avant de soumettre la connexion. Vous pouvez aussi les saisir directement dans cette fenêtre ou dans **Settings → Mots de passe**. Un même site peut avoir plusieurs comptes ; enregistrer à nouveau le même identifiant remplace son mot de passe.

La clé propose **Remplir** pour chaque compte du site exact : protocole, domaine et port doivent correspondre, sans partage avec les sous-domaines. HTTPS est obligatoire, sauf HTTP loopback (`localhost`, `127.0.0.1`, `::1`) pour les tests locaux. Lecture et remplissage sont limités aux formulaires simples de la page principale : un identifiant, un seul champ mot de passe, envoi POST vers la même origine. Les cadres, formulaires ambigus et champs de création de mot de passe sont exclus. **Aucun enregistrement, remplissage ou envoi de formulaire automatique** ; les pages de connexion en plusieurs étapes peuvent nécessiter une saisie manuelle.

Le fichier `%LOCALAPPDATA%\SimulNavigator\credentials.json` contient uniquement des entrées chiffrées par **Windows DPAPI**, y compris le site et l'identifiant, et des identifiants numériques. Le déchiffrement dépend du compte Windows ; copier ce fichier sur une autre machine ou un autre compte ne constitue pas une sauvegarde portable. Un fichier illisible est préservé et le coffre est désactivé, sans écrasement. Jusqu'à 500 comptes peuvent être enregistrés, dans la limite de taille du fichier. Le coffre n'est pas envoyé à l'IA et les champs de saisie masquent les secrets, y compris dans l'accessibilité. Le mot de passe saisi est vidé après sauvegarde ; fermer la fenêtre, charger une nouvelle page ou quitter le panneau vide les champs concernés.

Cette protection concerne les données au repos, pas un logiciel malveillant exécuté sous votre compte Windows. Le site et ses scripts peuvent lire les identifiants une fois remplis dans sa page. Le remplissage déclenche les événements de saisie du site : vérifiez la page avant de l'utiliser. Aucun mot de passe maître, synchronisation ou export en clair n'est proposé.

## Configurer l'IA

Dans **Settings → Intégration IA**, renseigne l'endpoint, le modèle exact proposé par ton service et sa clé API, puis clique sur **Enregistrer les paramètres**.

Exemples d'endpoints : `https://api.openai.com/v1`, `https://openrouter.ai/api/v1`, `http://localhost:1234/v1` (LM Studio) ou `http://localhost:11434/v1` (Ollama). Une URL complète terminant par `/chat/completions` est aussi acceptée. HTTP est limité aux adresses locales loopback ; pour un service distant, utilise HTTPS. Les API non compatibles Chat Completions ne sont pas prises en charge.

L'endpoint et le modèle sont enregistrés dans `%LOCALAPPDATA%\SimulNavigator\ai-settings.json`. **La clé est masquée et chiffrée par Windows dans `ai-key.json`** : elle est retrouvée au prochain lancement ; laisser le champ vide puis enregistrer la supprime. Elle est envoyée au seul endpoint configuré, via `Authorization: Bearer` ; les redirections HTTP ne sont pas suivies. Aucun appel IA n'est effectué avant une action explicite.

Utilise **Ctrl+I** ou **Settings → Intégration IA → Ouvrir l'assistant**, écris un message puis clique sur **Envoyer**. Le texte de la page courante est automatiquement joint à chaque message, limité à 100 000 caractères (sans images ni contenu des cadres). Ne discute pas depuis une page confidentielle sans l'accord nécessaire pour son envoi au fournisseur IA. Aucun envoi n'a lieu simplement en ouvrant la fenêtre ou en naviguant. Chaque navigation remet la conversation à zéro ; le titre de la nouvelle page est affiché en haut. La conversation reste en mémoire et **Nouvelle conversation** la vide. Les réponses peuvent contenir des erreurs et doivent être vérifiées.

## Optimisations CPU / RAM (code implémenté, validation en attente)

- Le moteur peut être préparé en arrière-plan sur l'accueil. Les pages enregistrées attendent leur première sélection.
- Plein écran détecté par événement ; surveillance de la souris uniquement pour le masquage actif de la barre, arrêtée sur l'accueil, les panneaux et lors de la minimisation.
- Listes Historique / Onglets / Téléchargements / Identifiants virtualisées ; filtre Historique différé de 150 ms et modèles mis à jour sans remplacement systématique.
- Onglets, historique, préférences et paramètres IA : sauvegardes regroupées sur un worker, écriture atomique conservée et file vidée à la fermeture. Une fermeture forcée peut perdre les derniers changements en attente. Le coffre reste sauvegardé transactionnellement.
- **Settings → Général → Suspendre les pages cachées après 10 secondes** : option désactivée par défaut. Reprise à l'affichage ou avant navigation, pas de suspension pendant un chargement, un téléchargement, un média détecté ou en présence de cadres (par prudence pour les médias inter-origines). Une page suspendue ne réalise plus ses mises à jour en direct. Le budget mémoire est réduit seulement si le runtime le permet.
- **Interface légère** : fond uni, panneaux opaques et animations personnalisées de l'habillage désactivées ; cliquer sur **Enregistrer** pour conserver ce choix. Les sites et les widgets standard gardent leurs propres effets.
- Clients HTTPS et worker IA réutilisés.
- Progression des téléchargements regroupée (environ quatre affichages par seconde), opérations terminées libérées et mises en cache comme données simples.
- Historique de navigation des onglets limité à **100 entrées par onglet** et **8 Mio de buffers d'adresses au total**, avec élagage prioritaire des onglets inactifs. Cela peut réduire les possibilités de retour dans les longues sessions.
- Profil release orienté vitesse (`opt-level = 3`, LTO). Utiliser le binaire release pour les mesures, pas le mode debug.

Le suivi des optimisations est dans [`update.md`](update.md). Les gains de performances restent à mesurer. Les onglets persistants consomment davantage de mémoire.

## Lancer

Prérequis : [Rust](https://rustup.rs/) **1.93 ou supérieur**, les **Visual Studio Build Tools** avec « Développement Desktop en C++ », et le [runtime Microsoft Edge WebView2](https://developer.microsoft.com/microsoft-edge/webview2/). WebView2 est généralement déjà installé sous Windows 11.

Slint est épinglé à **1.15.1**, avec le backend Winit et le rendu Skia. La première compilation télécharge ses dépendances et peut prendre plusieurs minutes. `.cargo/config.toml` limite la compilation à un processus pour les machines avec peu de mémoire.

Le binaire MSVC réserve une pile virtuelle de 8 Mo pour les constructeurs de l'interface, particulièrement volumineux sans optimisation. Cette réserve n'est pas une allocation immédiate de 8 Mo de RAM.

Depuis ce dossier :

```powershell
cargo run
```

Saisissez par exemple `météo à Paris`, `apprendre Rust` ou `wikipedia.org`, puis appuyez sur **Entrée**. Les adresses sans protocole sont ouvertes en HTTPS ; pour un serveur local HTTP, indiquez explicitement `http://localhost:3000`.

## Créer l'exécutable

```powershell
cargo build --release
.\target\release\SimulNavigator.exe
```

L'exécutable nécessite WebView2 sur la machine où il est lancé. L'interface Slint, les icônes et la page d'accueil HTML sont intégrées au binaire : aucun fichier d'interface à copier.

Raccourcis : **Ctrl+L** pour la recherche, **Entrée** pour valider, **F5 / Ctrl+R** pour actualiser, **F11** pour basculer en plein écran, **Alt+← / Alt+→** pour naviguer, **Alt+Début** pour l'accueil. **Tab** parcourt les contrôles Slint ; **Échap** depuis l'adresse rend le focus à la page. Les raccourcis de navigation fonctionnent aussi depuis WebView2.

## Vérifier le projet

```powershell
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

Diagnostics de l'interface actuelle, à exécuter successivement (profils isolés, serveurs locaux si nécessaires, aucune frappe clavier globale) :

```powershell
.\diagnostics\test-downloads-history.ps1
.\diagnostics\test-credentials.ps1
.\diagnostics\test-browser-tabs.ps1
.\diagnostics\test-browser-tabs.ps1 -Persistent
.\diagnostics\test-browser-tabs.ps1 -Media
.\diagnostics\test-restyle.ps1
.\diagnostics\test-web-lifecycle.ps1
```

Ces scripts utilisent l'accessibilité Windows. Pour tester le binaire distribué, ajouter `-ExecutablePath .\SimulNavigator.exe`. `-Persistent` compte les requêtes lors du passage entre deux onglets. `-Media` utilise une mire vidéo locale de 15 s (`diagnostics/test-video.mp4`, générée avec `testsrc2` de FFmpeg), un périphérique audio/vidéo simulé (`SIMUL_NAVIGATOR_FAKE_MEDIA_DEVICE`) pour vérifier le refus puis l'autorisation de `getUserMedia`, et un profil isolé.

`test-web-lifecycle.ps1` observe les battements JavaScript d'un serveur local : création différée, suspension facultative après 10 secondes, reprise, minimisation, exclusions cadres/vidéo muette et persistance du mode léger.

La migration initiale de la barre Slint avait été validée avec **14 tests unitaires** et **63 vérifications interactives**, clavier/souris et recherches en ligne inclus, à **150 % (144 DPI)**. Ces résultats historiques ne couvrent pas les nouveaux onglets. Les calculs de taille sont aussi couverts par tests unitaires à 100, 125 et 200 %.

`test-restyle.ps1` vérifie le nouvel accueil, les raccourcis, les états vides et la pause de l'historique, les thèmes, la confirmation et l'annulation de la suppression d'historique, et l'ouverture de l'assistant. Il teste trois tailles de fenêtre au DPI réel de la machine, dans les limites de l'écran disponible. Il utilise des données de démonstration dans un profil temporaire et produit les captures `diagnostics/restyle-*.png`, sans clavier global ni chargement des sites de démonstration.

Le [bilan historique du restylage](diagnostics/rapport-restyle.md) documente une version antérieure et ses **246 vérifications interactives réussies** ; il ne valide pas les optimisations actuelles.

La validation du 22 novembre 2026 sur le release optimisé compte **316 vérifications UI réussies** dans les six diagnostics ci-dessus. Le [bilan des optimisations](diagnostics/rapport-validation-optimisations.md) détaille les résultats, corrections et limites. Ces tests fonctionnels ne sont pas des mesures de gains CPU/RAM.

Les scripts `test-native-toolbar.ps1`, `measure-native-toolbar.ps1` et `test-slint-toolbar.ps1` restent des diagnostics historiques : ils ciblent les anciennes barres et ne conviennent pas à l'habillage actuel. Les chiffres de `diagnostics/rapport-ram-cpu.md` concernent **l'ancienne barre HTML**, pas cette version. Aucune économie de RAM n'est revendiquée pour Slint.

## Périmètre

Ce projet affiche une page web à la fois, avec plusieurs onglets web (chargés à la demande, ou persistants en mémoire si l'option est activée) regroupés en catégories, des panneaux Navigateur / Historique / Téléchargements / Settings, un mini lecteur multimédia et une fenêtre IA séparée. Pas d'extensions. Les téléchargements sont pris en charge par WebView2 ; la caméra, le microphone et la capture d'écran ne sont accordés que si vous les avez activés dans Settings (Windows peut aussi exiger son autorisation), tandis que la géolocalisation, les notifications et la lecture du presse-papiers restent refusées.

Ce n'est **pas un navigateur privé** : WebView2 conserve les cookies, le cache et les données des sites dans `%LOCALAPPDATA%\SimulNavigator`. Lorsque l'historique est actif, les adresses visitées sont également enregistrées dans `history.json` ; effacer ou mettre en pause cet historique n'efface pas les cookies ni le cache. Les recherches sont envoyées au moteur choisi, et les messages IA au service configuré. Les messages reçus des pages concernent le filtrage cosmétique et l'état du lecteur HTML5. Les commandes du lecteur sont définies dans l'application. `SIMUL_NAVIGATOR_DATA_DIR` (ou l'ancienne variable `MINI_NAVIGATOR_DATA_DIR`) permet d'isoler les données applicatives pour les tests ; choisissez également un dossier de téléchargement isolé.

## Organisation

- `src/main.rs` : fenêtre, moteur web et commandes.
- `src/tabs.rs` : métadonnées des onglets, catégories, navigation indépendante et sauvegarde locale.
- `src/browser_tabs.rs`, `src/ui/tabs.slint` : panneau d'onglets, chargement à la demande ou persistant (une WebView2 par onglet), aperçus au survol.
- `src/media.rs` : autorisations micro/caméra/capture et détection des fichiers vidéo/audio locaux.
- `src/search.rs` : détection des adresses et construction des recherches, avec tests.
- `src/input.rs` : raccourcis Windows communs à Slint et WebView2.
- `src/history.rs` : historique local, filtre et persistance.
- `src/downloads.rs` : suivi WebView2, destinations et sélecteur de dossier Windows.
- `src/credentials.rs` : coffre DPAPI, validation des sites et scripts de formulaire.
- `src/credential_import.rs` : import CSV Edge/Chrome, analyse locale et sélection de fichier.
- `src/credential_ui.rs` : actions de sauvegarde, import, gestion et remplissage des identifiants.
- `src/ui/credentials.slint` : fenêtre des identifiants et champ de mot de passe masqué.
- `src/preferences.rs` : préférences, pause de l'historique et dossier de téléchargement.
- `src/profiles.rs` : profils (sessions) séparés — registre `profiles.json`, résolution `--profile`, dossiers par profil sous `profiles\` (le Principal reste à la racine).
- `src/ai.rs`, `src/api_key.rs` : paramètres, client HTTP Chat Completions et clé chiffrée conservée entre les lancements.
- `src/updater.rs` : vérification des releases GitHub, comparaison de versions, téléchargement vérifié SHA-256 et script d'installation/relance.
- `src/whats_new.rs` + `CHANGELOG.md` : onglet « Nouveautés » après mise à jour (marqueur `whats-new.json`, dernière version lancée, rendu Markdown assaini et page interne `simulnavigator://nouveautes`).
- `src/storage.rs` : lecture bornée et écriture atomique des fichiers JSON.
- `src/background_save.rs` : sauvegardes regroupées hors interface et remontée des erreurs.
- `src/web_lifecycle.rs`, `src/com_apartment.rs` : moteur à la demande, plein écran, visibilité/suspension et initialisation COM.
- `src/ui_models.rs` : mise à jour différentielle des modèles Slint.
- `src/ui/browser.slint` : barre de navigation, onglets applicatifs et thèmes.
- `src/ui/design.slint` : palette commune, halos et boutons accessibles.
- `src/ui/home.slint`, `src/presentation.rs` : accueil adaptatif, logos, salutation et dates relatives calculées localement.
- `src/ui/icons/` : icônes SVG intégrées.
- `src/ui/icons/brands/` : signes de marque stylisés pour les raccourcis, sans ressource externe ni affiliation avec ces services.
- `src/ui/home.html` : document technique intégré à la WebView2 lorsqu'elle est masquée sur l'accueil Slint.
