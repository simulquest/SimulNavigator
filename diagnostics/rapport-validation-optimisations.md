# Validation des optimisations — 22 novembre 2026

## Résultat

Six diagnostics UI réussis sur `target/release/mini-navigator.exe` : **316 vérifications** au total. Profils temporaires isolés dans `C:\Windows\Temp\opencode`, serveurs loopback, identifiants/comptes fictifs et messages clavier/souris ciblés exclusivement vers les fenêtres de test. Aucun compte Google réel utilisé.

| Diagnostic | Vérifications réussies | Rapport JSON |
| --- | ---: | --- |
| Téléchargements/historique | 69 | `downloads-history-test-results.json` |
| Identifiants | 80 | `credentials-test-results.json` |
| Email | 27 | `email-test-results.json` |
| Onglets | 36 | `browser-tabs-test-results.json` |
| Habillage | 55 | `restyle-test-results.json` |
| Lifecycle | 49 | `web-lifecycle-test-results.json` |

Compilation release corrigée, formatage, **81/81 tests unitaires** et **Clippy strict sans avertissement** réussis sur le code final. Validation automatisée terminée.

## Scénarios couverts

- Accueil sans WebView2, moteur unique créé à la première navigation et dialogue COM utilisable avant sa création.
- Navigation par adresse et onglets, retour/avance indépendants, catégories, onglets non chargés, nouvelles fenêtres transformées en onglets et événements périmés ignorés.
- Historique asynchrone, pause/reprise, filtrage, confirmation de suppression, sauvegardes et redémarrage.
- Téléchargements de plus de 10 secondes avec suspension activée, progression, taille inconnue, annulation, collisions de noms et changement de dossier/navigation.
- Coffre chiffré, capture/remplissage explicites, formulaires risqués refusés, isolation des origines, mises à jour/suppression et fichier corrompu préservé.
- Email sans connexion réelle, configuration/coffre protégés, sélection multi-comptes et coffre corrompu.
- Trois tailles de fenêtre au DPI réel, thèmes, attribution Slint, sous-vues Settings et fenêtre assistant.
- Suspension désactivée par défaut ; délais, arrêt/reprise des battements JavaScript locaux, minimisation/restauration, exclusions cadres et vidéo muette. Persistance de la suspension et du mode léger, retour au mode normal.
- Tests unitaires supplémentaires : sauvegardes regroupées/vidage, erreurs/réessai, budget en octets et navigation des onglets, snapshots sans historique, préférences et paramètres IA.

## Corrections issues de la validation

La création différée du moteur avait supprimé l'événement qui initialisait le titre/état d'accueil. `update_ui()` est désormais appelé avant la boucle UI, sans créer de WebView.

Les scripts ont été adaptés : attente du premier fichier sauvegardé, délai de navigation incluant l'initialisation WebView2, défilement vers Enregistrer, renouvellement/réveil de l'arbre UIA et clic natif ciblé pour les sous-vues conditionnelles. Le nouveau diagnostic lifecycle utilise UTF-8 avec BOM, évite une collision de variables PowerShell et ne crée le flux vidéo qu'au clic pour ne pas bloquer le chargement du document.

Quatre avertissements Clippy ont également été corrigés, sans changement fonctionnel.

## Limites

Ces vérifications sont fonctionnelles : **aucune mesure CPU/RAM avant/après ni économie chiffrée revendiquée**. Les anciens rapports CPU/RAM concernent une autre architecture.

Restent à compléter : Gmail/OAuth avec un vrai compte, plein écran et masquage de barre en interaction réelle, lecteurs d'écran/navigation clavier des très grandes listes, tests interactifs d'erreurs disque et ensembles de sites/médias variés. Les tests d'erreur de sauvegarde et les fixtures Gmail/MIME ne remplacent pas ces validations de bout en bout.
