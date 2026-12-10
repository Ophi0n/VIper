# VIper Autolab — RX 6700 XT

Campagne 17 lancée le 10 décembre 2026 au commit 97ade3e et arrêtée après l’étape 2. Le résultat de la campagne est le [classement des cinq programmes de calcul de l’étape 1](01-programs.md).

## Mesuré

- A-1 donne 25,0 FPS natifs médians sur 180 s. Sa file de pipelines reste à zéro pendant la mesure.
- A-2 donne 25,2 FPS natifs médians sur 180 s. Un relevé sur 35, à **174,9 s**, indique **un pipeline en cours de création**. À la demande du propriétaire, la passe et ce relevé sont conservés dans le classement commun de l’étape 1.
- Les fenêtres utilisées excluent le menu et l’arrêt du jeu. Le nombre de relevés où apparaît chaque programme figure dans le classement.
- La [capture de diagnostic](02-capture.md) a tourné 226 s en jeu sur le build de diagnostic, avec zéro pipeline en création dans les relevés. Aucun paquet rejouable n’a été écrit.

| Programme | Issue de la capture |
| --- | --- |
| 191ecaed66eea3b1 | Aucun événement de capture observé. Programme absent des relevés des temps GPU de la capture. |
| 90f66a7ce8cd6085 | Aucun événement de capture observé. Programme absent des relevés des temps GPU de la capture. |
| 915ed81ea580a276 | Aucun événement de capture observé. Programme présent dans 32 relevés des temps GPU de la capture. |
| f8425d3c03df62a0 | Quatre avertissements de refus identiques. La ressource du descripteur différait de la ressource liée. |
| df3aef23e6df0b24 | Aucun événement de capture observé. Programme absent des relevés des temps GPU de la capture. |

## Étapes non exécutées

- **Étape 3, rejeu.** Aucun paquet de capture disponible pour générer et rejouer des variantes.
- **Étape 4, vérification en jeu.** Aucun paquet de capture et aucune variante qualifiée par rejeu à vérifier.

## Estimé

Aucun gain de variante n’a été estimé.

## Analyse post-campagne

Le [diagnostic technique de l’échec de capture](analyse-echec-capture.md) documente la résolution des descripteurs temporaires, la couverture des dispatchs indirects, la visibilité des cinq programmes et la surcharge du build diagnostic. Il repose sur les données locales et des vérifications hors jeu. Le classement de l’étape 1 reste le résultat de la campagne.
