# Journal des nouveautés de SimulNavigator

Ce journal sert de secours hors ligne à l’onglet **Nouveautés** ouvert après une mise à jour. Les notes publiées sur GitHub restent prioritaires lorsqu’elles sont disponibles.

## 0.5.1 — 1 janvier 2027

### Nouveautés
- **Dialogue des sessions au raccourci Ctrl+B** : **Ctrl+B** ouvre un dialogue plein fenêtre qui liste les profils créés, avec création d'une session par nom, suppression confirmée et bascule confirmée (redémarrage de l'application) sur place. Échap, un clic sur le voile ou le bouton « Fermer » le referme. Le raccourci est configurable et désactivable dans **Settings → Raccourcis → Sessions** (lettre au choix, jamais une lettre réservée ni la même que celles des raccourcis IA et de recherche dans la page) et fonctionne aussi depuis une page web.

## 0.5.0 — 1 janvier 2027

### Nouveautés
- **Profils & sessions (multi-session)** : **Settings → Général → Profils & sessions** permet de créer plusieurs profils nommés (Travaux, Perso…), de basculer de l'un à l'autre par un redémarrage propre de l'application et de supprimer un profil inactif. Chaque profil possède ses propres cookies et cache de sites, onglets, catégories, historique, préférences, raccourcis, réglages du bloqueur et de l'IA, extensions et mots de passe enregistrés — aucun cookie ni onglet ne passe d'un profil à l'autre. Le profil existant devient le profil **Principal**, sans déplacement ni perte de données. Le profil se choisit aussi au lancement avec `--profile <nom>` (ou la variable `SIMUL_NAVIGATOR_PROFILE`) ; sans indication, le dernier profil utilisé s'ouvre. Le profil Principal ne peut pas être supprimé.

## 0.4.8 — 31 décembre 2026

### Nouveautés
- **Suppression des suggestions d’adresse** : au survol d’une proposition sous la barre d’adresse, une croix permet de la supprimer. L’entrée correspondante est retirée de l’historique et, pour une proposition issue d’un onglet sauvegardé, masquée sans fermer l’onglet.

### Corrections
- **Bloqueur de publicités Spotify et Twitch** : Spotify utilise désormais les scriptlets de la liste uBlock Lite qui neutralisent les pistes publicitaires (`spotify:ad:`), et Twitch charge le script communautaire vaft pour contourner les publicités vidéo insérées pendant les directs. La liste uBlock Lite est ajoutée automatiquement aux listes par défaut des installations existantes.

## 0.4.7 — 30 décembre 2026

### Nouveautés
- **Actions sur les téléchargements** : chaque téléchargement terminé propose trois boutons côte à côte — **Ouvrir** le fichier, **Ouvrir l’emplacement** dans l’Explorateur et **Supprimer** le fichier, retiré du disque et de la liste.
- **Mise en veille par onglet** : au survol d’un onglet, un bouton lune/soleil permet de le mettre en veille (adresse conservée, WebView libérée) ou de le garder en mémoire individuellement. Le choix est sauvegardé dans `tabs.json` ; modifier le réglage global des onglets persistants s’applique à tous les onglets.

## 0.4.6 — 30 décembre 2026

### Corrections
- **Suppression des raccourcis** : la croix « × » sur une tuile de raccourci enregistré est désormais cliquable. Elle reste affichée tant que le pointeur la survole, ce qui permet de supprimer le site ajouté.

### Nouveautés
- **Molette sur les raccourcis** : quand le pointeur est dans la zone des raccourcis de l’accueil, la molette fait défiler les pages de raccourcis vers la gauche ou la droite au lieu de faire défiler la page.

## 0.4.5 — 29 décembre 2026

### Nouveautés
- **Onglet « Nouveautés » après une mise à jour** : dès le redémarrage dans la nouvelle version, SimulNavigator ouvre un nouvel onglet qui présente les fonctionnalités ajoutées et les corrections de la version installée.
- **Présentation claire et lisible** : les notes de version sont mises en forme dans une page dédiée, adaptée aux thèmes clair et sombre, avec un accès direct à la release complète sur GitHub.
- **Fonctionne hors ligne** : les notes de la release sont enregistrées pendant l’installation ; si elles sont absentes, le journal local intégré prend le relais. Une installation neuve n’ouvre pas l’onglet ; un profil déjà utilisé par une version antérieure est reconnu comme une mise à jour.
- **Sans répétition** : l’onglet n’est ouvert qu’une seule fois après la mise à jour. Il reste accessible comme un onglet normal et peut être rouvert depuis l’historique des onglets restaurés.

## 0.4.4 — 29 décembre 2026

### Nouveautés
- **Mise à jour automatique** : au démarrage, SimulNavigator interroge la dernière release GitHub et propose de télécharger la nouvelle version. Après accord, l’exécutable est téléchargé avec vérification SHA-256, l’application se ferme proprement, remplace son exécutable puis redémarre.
- **Réglages des mises à jour** : **Settings → Général → Mises à jour** permet de vérifier, télécharger, annuler ou relancer l’installation.
- **Historique et téléchargements** : actions « Ouvrir » compactes et alignées à droite.
- **Microphone et caméra** : explications sur l’accès des applications de bureau dans les paramètres Windows.
