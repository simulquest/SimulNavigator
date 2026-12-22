# Diagnostic RAM / CPU : Mini Navigator et Microsoft Edge

> **Référence historique, avant la barre native.** Ces chiffres concernent l'ancienne version à deux WebViews. Ils ne mesurent pas le gain du remplacement de la barre HTML ; le renderer de 14 Mio n'est pas une économie garantie.

Mesure effectuée le **16 novembre 2026**, sur votre ordinateur : AMD 3015e, **4 processeurs logiques**, environ **5,86 Gio de RAM**. Bing est le moteur de recherche ; le navigateur comparé est **Microsoft Edge**.

## Résultat principal

Sur la même page de recherche Bing, **Mini Navigator utilise environ 17 % de RAM privée en moins**, soit **35 Mio économisés**, par rapport à Edge sans extensions. En revanche, **il ne consomme pas moins de CPU au repos dans cette mesure**.

| Phase | RAM privée moyenne : Mini | RAM privée moyenne : Edge | CPU moyen : Mini | CPU moyen : Edge |
|---|---:|---:|---:|---:|
| Démarrage + chargement, environ 20 s | 175,88 Mio | 281,98 Mio | 30,16 % | 47,15 % |
| Page chargée, observation d'environ 45 s | 168,59 Mio | 203,73 Mio | 2,13 % | 1,38 % |

| Pic observé | Mini | Edge |
|---|---:|---:|
| RAM privée au démarrage | 189,17 Mio | 339,03 Mio |
| CPU au démarrage | 68,37 % | 62,97 % |
| CPU pendant l'observation au repos | 15,09 % | 5,48 % |

Un pic CPU est une moyenne sur l'intervalle d'échantillonnage, pas un maximum instantané. Une consommation CPU moyenne inférieure au chargement ne prouve pas un chargement plus rapide : les durées de navigation n'ont pas été chronométrées séparément.

## Ce qui a été compté

- Pour Mini Navigator : **l'exécutable Rust et tous ses processus WebView2**, y compris le rendu, le GPU et les services réseau.
- Pour Edge : tous les processus de son **instance de test isolée**.
- RAM principale : somme des **jeux de travail privés**, donc de la mémoire physique non partagée. Elle évite de compter plusieurs fois les pages mémoire partagées. Ce n'est pas toute la mémoire résidente, ni la mémoire engagée, ni la mémoire vidéo.
- CPU : temps processeur cumulé rapporté à la durée réelle et aux **4 processeurs logiques**. Les pourcentages portent sur l'ordinateur entier.

À la fin de l'observation, le programme Rust seul utilisait **2,79 Mio de RAM privée**, mais le navigateur complet tournait autour de **169 Mio**. L'exécutable d'environ 1 Mo sur disque ne signifie donc pas une consommation RAM de 1 Mo. La majorité de la mémoire sert au moteur web et au site affiché ; la barre HTML dispose aussi de son propre moteur de rendu, environ **14 Mio de RAM privée** dans cet échantillon.

## Conditions et limites

- Même URL : `https://www.bing.com/search?q=apprendre+Rust`.
- Profils temporaires distincts, fenêtres redimensionnées à la même taille extérieure.
- Un seul onglet Edge, vérifié avant et après l'observation. Extensions Edge désactivées **uniquement pour le test**.
- Tests successifs, sans interaction automatisée pendant l'observation ; attente supplémentaire de **45 secondes** après la phase initiale, puis observation pendant environ 45 secondes.
- Les onglets, extensions et réglages de votre profil Edge habituel n'ont pas été modifiés.
- Edge : `157.0.4341.60` ; WebView2 : `157.0.4341.46`.
- Deux essais exploratoires ne servent **pas** de référence : ils étaient affectés par l'initialisation du profil, puis par l'installation automatique de SetupVPN et des onglets supplémentaires.
- Le passage final est **indicatif, pas statistiquement conclusif**. Bing peut afficher des scripts, publicités ou animations variables ; la mise en cache, l'activité du système et l'état des fenêtres peuvent aussi influencer les chiffres. Les subprocessus très courts entre deux échantillons peuvent ne pas être entièrement capturés.

## Conclusion

Votre navigateur est plus léger en RAM dans ce scénario, mais il utilise le même type de moteur Chromium qu'Edge : **Rust ne supprime pas le coût du moteur web**. Le gain observé reste modéré face à un Edge propre à un seul onglet. Les extensions et les onglets supplémentaires peuvent faire augmenter nettement la consommation d'Edge ; ce n'est alors plus une comparaison à fonctionnalités égales.

Aucune optimisation du navigateur n'a été appliquée pendant ce diagnostic.

## Données et reproduction

Passage de référence :

- `diagnostics/ram-cpu-results-20261116-151140.json`
- `diagnostics/ram-cpu-samples-20261116-151140.csv`

Pour refaire une mesure :

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\diagnostics\measure-browsers.ps1 -DisableEdgeExtensions -LoadSeconds 20 -WarmupSeconds 45 -IdleSeconds 45 -CurrentSeconds 0
```

Le script ouvre puis ferme ses propres fenêtres de test, conserve les profils temporaires sous `C:\Windows\Temp\opencode`, et enregistre des résultats horodatés. Vérifiez `SingleTabComparisonValid` dans le JSON avant d'interpréter une nouvelle comparaison.
