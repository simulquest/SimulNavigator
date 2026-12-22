# Validation du nouvel habillage

Validation Windows du 21 novembre 2026, avec des profils temporaires isolés des données habituelles.

## Exécutable final

- `target/release/mini-navigator.exe` : **15 304 192 octets** (14,6 Mio).
- Construction : `cargo build --release`, réussie avec DevTools conservé.
- Pile virtuelle MSVC : 8 Mio, pour éviter le débordement des constructeurs Slint en mode debug.
- SHA-256 : `EF6D5ECD3BCAD3751A910C17CF7ECBBED6D5EDC38F6547DDD156B16F3A2F0F5E`.
- Le runtime Microsoft Edge WebView2 doit être installé sur la machine de destination.

## Diagnostics sur le binaire release

Chaque script a été lancé avec `-ExecutablePath .\target\release\mini-navigator.exe`.

| Diagnostic | Vérifications réussies |
| --- | ---: |
| `test-restyle.ps1` : accueil, tailles, thèmes, raccourcis, confirmations et assistant | 55 |
| `test-credentials.ps1` : coffre, consentement, masquage, origine exacte et persistance | 77 |
| `test-downloads-history.ps1` : transferts, progression, annulation, dossier et pause | 53 |
| `test-email.ps1` : configuration, comptes, absence d'accès implicite et coffre corrompu | 27 |
| `test-browser-tabs.ps1` : navigation indépendante, catégories et chargement différé | 34 |
| **Total** | **246** |

Les rapports détaillés sont dans les fichiers `*-test-results.json`. Les captures `restyle-*.png` montrent les thèmes, trois tailles de fenêtre, les états vides, les panneaux et l'assistant, à **144 DPI** (150 %).

## Vérification du code

- `cargo test` : **73 tests réussis**, aucun échec, sur la version finale.
- `cargo fmt --check` : réussi.
- `cargo clippy --all-targets -- -D warnings` : réussi, sans avertissement.

## Limites

- Aucun vrai compte Google ni fournisseur IA externe n'a été contacté par ces diagnostics.
- Les confirmations Email ont aussi été vérifiées avec un reproducer UI isolé, sans envoi.
- L'effet de verre utilise des transparences et des gradients Slint, pas un flou natif Windows.
- Les treize logos SVG sont intégrés ; aucun favicon distant ni capture de site n'est chargé.
- Aucune mesure comparative de RAM ou de CPU n'est revendiquée.
