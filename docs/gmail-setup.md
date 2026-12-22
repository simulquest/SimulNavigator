# Connecter Gmail à Mini Navigator

La section **Email** utilise l'API Gmail officielle. Aucun mot de passe Google n'est demandé dans l'application. Il faut configurer une fois un projet Google Cloud et importer son client OAuth de bureau ; aucun client partagé ni secret Google réel n'est fourni dans le code.

## Configuration Google

1. Ouvrez [Google Cloud Console](https://console.cloud.google.com/), puis créez ou sélectionnez un projet.
2. Dans **API et services → Bibliothèque**, cherchez **Gmail API** et activez-la.
3. Ouvrez **Google Auth Platform** et configurez l'écran de consentement : nom de l'application et adresses de contact. Pour des comptes Gmail personnels, choisissez une audience **Externe**.
4. Dans **Audience**, laissez l'application en **Test** pour votre usage personnel et ajoutez **chaque adresse Google** que vous voulez connecter à la liste des utilisateurs de test.
5. Dans **Accès aux données**, ajoutez l'autorisation `https://www.googleapis.com/auth/gmail.modify`. Elle permet lecture, envoi, brouillons, gestion des libellés et corbeille. L'application ne demande pas l'autorisation plus large `https://mail.google.com/` nécessaire à la destruction définitive des emails ordinaires.
6. Dans **Clients → Créer un client**, choisissez impérativement **Application de bureau**, pas **Application Web**. Téléchargez son fichier JSON.
7. Lancez `cargo run`, ouvrez **Email → Configurer Google…** et sélectionnez ce JSON. La configuration est chiffrée dans le coffre local.
8. Cliquez **Connecter Google**. Le navigateur système s'ouvre ; choisissez le compte et accordez l'autorisation Gmail. Revenez dans Mini Navigator lorsque Google termine. L'écoute locale est limitée à cinq minutes ; **Annuler la connexion** permet de l'interrompre.
9. Répétez **Connecter Google** pour les autres comptes. Choisissez un compte dans la liste pour afficher sa boîte. Jusqu'à **20 comptes** sont pris en charge.

Un avertissement d'application non vérifiée peut apparaître pour votre propre projet en Test. N'accordez l'accès que si le nom du projet et les permissions correspondent à votre configuration. Ne contournez pas un blocage de votre organisation : contactez son administrateur.

**En mode Test, Google peut faire expirer les jetons de renouvellement après sept jours.** Reconnectez alors le compte. Pour une diffusion publique, `gmail.modify` est une autorisation restreinte : les exigences de vérification Google et, selon l'architecture, d'évaluation de sécurité doivent être examinées avant publication. Une application personnelle en Test n'est pas une application publique vérifiée.

## Gérer les emails

- **Boîte de réception, Envoyés, Brouillons, Favoris, Archives, Tous les messages, Spam, Corbeille** et libellés personnels.
- **Rechercher / Actualiser** : syntaxe Gmail (`from:alice@example.com`, `subject:facture`, `has:attachment`, etc.) dans le dossier sélectionné. Pagination par 20 messages ; pages précédente/suivante.
- **Ouvrir** : texte lisible, en-têtes et pièces jointes. L'ouverture ne change pas l'état lu/non lu ; utilisez **Marquer lu / Marquer non lu**.
- **Répondre, À tous, Transférer** : vérifier les destinataires avant l'envoi. Les réponses sont associées au fil Gmail d'origine ; un transfert reprend les pièces jointes.
- **Nouveau message** : À, Cc, Cci, objet, texte et pièces jointes. L'expéditeur est toujours le compte sélectionné. L'envoi exige une confirmation affichant le compte et les destinataires.
- **Sauvegarder le brouillon** : création ou mise à jour dans Gmail, disponible après redémarrage et dans Gmail Web. La sauvegarde est explicite, pas automatique. Modifier un brouillon HTML le convertit en texte simple. **Fermer le message** conserve le dernier brouillon distant et demande confirmation avant d'abandonner les modifications locales.
- **Corbeille** : déplacement réversible. **Restaurer** retire le message de la corbeille. La suppression d'un **brouillon** est définitive et demande confirmation ; il n'y a pas de bouton de destruction définitive des emails ordinaires. La politique de nettoyage automatique de Gmail continue de s'appliquer.
- **Gérer les libellés** : saisissez un nom, puis créez ou renommez un libellé personnel ; suppression confirmée sans supprimer les messages. Depuis un email, ajoutez/retirez un libellé. Les libellés système ne sont pas modifiables.
- **Pièces jointes** : ajout/retrait à la composition, enregistrement via un dialogue Windows à la lecture. Aucun fichier n'est exécuté ou ouvert automatiquement. Maximum : 50 pièces jointes, 18 Mo cumulés en envoi, email MIME de 25 Mo, texte de 2 Mo.
- **Retirer ce compte** : supprime uniquement l'autorisation enregistrée localement, pas les emails. Pour révoquer l'accès côté Google, utilisez [Connexions tierces du compte Google](https://myaccount.google.com/connections).

Les opérations réseau sont effectuées hors du thread d'interface. Un seul travail Email est lancé à la fois ; la navigation reste utilisable. Les changements de compte sont bloqués pendant une opération ou une composition, afin d'éviter de mélanger destinataires, brouillons et autorisations. La fermeture de l'application demande confirmation si un message a des modifications non sauvegardées et attend la fin d'une opération Email. Les changements non sauvegardés ne survivent pas à l'arrêt : sauvegardez le brouillon dans Gmail avant de quitter.

## Confidentialité et limites

`%LOCALAPPDATA%\SimulNavigator\email-accounts.json` contient un document chiffré par **Windows DPAPI**, lié à votre compte Windows : configuration OAuth, adresses des comptes et jetons. Un coffre illisible est préservé et désactivé. Les messages ne sont pas mis en cache sur disque par le module Email ; les pièces jointes enregistrées explicitement sont des fichiers ordinaires à l'emplacement choisi. Le document OAuth JSON original reste à l'emplacement où vous l'avez téléchargé.

Les emails ne sont pas transmis à l'IA. Le HTML reçu est converti en texte, sans scripts ni chargement d'images distantes. L'envoi produit du texte simple, pas une mise en page HTML. DPAPI protège les données au repos, pas contre un logiciel exécuté sous votre propre compte Windows. Il n'y a ni boîte hors ligne, synchronisation automatique, notification de nouvel email, règles de filtrage Gmail, configuration de signatures ou gestion des alias d'expédition. Les autres fournisseurs que Gmail ne sont pas pris en charge.

Les requêtes utilisent exclusivement les endpoints Google intégrés au code ; les URL présentes dans le JSON importé sont ignorées. OAuth utilise PKCE S256, un `state` aléatoire et une écoute `127.0.0.1` à port aléatoire. Aucune connexion OAuth dans la WebView intégrée. Les erreurs et journaux n'affichent ni jetons ni contenu de réponse privé.

**Si une réponse d'envoi n'est pas reçue**, Gmail a pu accepter le message : vérifiez **Envoyés** ou Gmail Web avant de réessayer. Aucune mutation n'est relancée automatiquement. Cette précaution s'applique aussi aux créations de brouillons et aux libellés.

## Dépannage

| Problème | Vérification |
|---|---|
| `redirect_uri_mismatch` | Le client importé doit être de type **Application de bureau**. Réimportez le bon JSON. |
| Accès refusé / HTTP 403 | API Gmail activée, compte ajouté aux utilisateurs de test, permission `gmail.modify` accordée, politiques Workspace. |
| Autorisation expirée ou révoquée | Reconnectez le même compte avec **Connecter Google**. Cela remplace son autorisation locale, sans créer de doublon. |
| Retour OAuth impossible | Navigateur système par défaut configuré, boucle locale autorisée, tentative terminée dans les cinq minutes. |
| Coffre illisible | Même compte Windows requis. Le fichier est conservé ; ne le remplacez pas sans décider quoi faire de vos données. |

## Validation

`cargo test` couvre MIME, encodage Unicode, pièces jointes, validation de destinataires, PKCE, contrôle du retour OAuth, coffre DPAPI et protocole Gmail via serveur local simulé. `diagnostics/test-email.ps1` vérifie l'interface sans compte réel. Ces tests ne remplacent pas une validation OAuth et envoi/réception avec votre propre compte de test Google. Aucun compte réel ni email externe n'est utilisé par ces tests automatisés.

Validation locale du 20 novembre 2026 : compilation, Clippy sans avertissement et formatage réussis ; 69 tests unitaires, 27 vérifications d'interface Email, 76 vérifications des identifiants et 34 vérifications téléchargements/historique réussis. Résultats d'interface : `diagnostics/email-test-results.json`. La connexion OAuth et les échanges avec un véritable compte Google restent à valider selon la liste ci-dessous.

Références : [OAuth pour applications de bureau](https://developers.google.com/identity/protocols/oauth2/native-app), [autorisations Gmail](https://developers.google.com/workspace/gmail/api/auth/scopes), [brouillons Gmail](https://developers.google.com/workspace/gmail/api/guides/drafts).

### Vérification finale avec deux comptes de test

Après votre configuration OAuth, utilisez des comptes de test et des messages sans données sensibles :

1. Connectez A et B, puis relancez l'application : les deux comptes doivent rester disponibles sans nouveau consentement tant que leurs autorisations restent valides.
2. Depuis A, envoyez à B un message avec accents, Cc/Cci et une petite pièce jointe. Vérifiez le compte et les destinataires dans la confirmation avant l'envoi.
3. Dans B, actualisez, lisez le message, enregistrez sa pièce jointe et testez Répondre / À tous / Transférer. Vérifiez l'expéditeur de chaque réponse.
4. Sauvegardez un brouillon dans A, relancez, modifiez-le et envoyez-le : le dernier texte doit être envoyé et le brouillon doit disparaître de Gmail.
5. Créez un libellé dans A, appliquez-le à un message, renommez-le, retirez-le et supprimez-le. Vérifiez que ces actions ne modifient pas les libellés de B.
6. Testez lu/non lu, favori, archivage, spam/non-spam, corbeille et restauration. La mise à la corbeille ne doit pas supprimer définitivement le message.
7. Révoquez l'accès de B dans Google, puis actualisez B : un message de reconnexion doit apparaître. Reconnectez B et vérifiez qu'il n'est pas ajouté en doublon.

Cette vérification nécessite votre autorisation Google et n'est pas effectuée automatiquement par les scripts du projet.
