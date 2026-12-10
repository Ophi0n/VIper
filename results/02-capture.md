# Campagne 17 — Capture de diagnostic

Le paquet de diagnostic du commit 97ade3e a chauffé dans un cache isolé. Après un palier avant l’entrée en ville, la file est repartie et a atteint trois relevés consécutifs à zéro en jeu. La capture a ensuite redémarré sur le même paquet.

La session de capture a enregistré 42 relevés en jeu, répartis sur 226 s. La médiane est de **4,7 FPS** et le maximum de pipelines en cours de création dans ces relevés est zéro. Aucun retrait de périphérique n’est signalé. Les journaux du build de diagnostic étaient déjà limités dans cette session aux messages informatifs et aux traces ciblées du recorder. Les réglages graphiques et le profil Series S ont été conservés.

| Programme | Issue de la capture | Temps GPU médian par image pendant la capture |
| --- | --- | ---: |
| 191ecaed66eea3b1 | Aucun événement de capture observé. | Absent des relevés |
| 90f66a7ce8cd6085 | Aucun événement de capture observé. | Absent des relevés |
| 915ed81ea580a276 | Aucun événement de capture observé. | 0,873 ms sur 32 relevés |
| f8425d3c03df62a0 | Quatre avertissements de refus identiques. La ressource du descripteur différait de la ressource liée. | 0,980 ms sur 2 relevés |
| df3aef23e6df0b24 | Aucun événement de capture observé. | Absent des relevés |

Aucun paquet rejouable n’a été écrit. Une apparition dans les temps GPU ne prouve pas qu’un événement de capture a été atteint. Le résultat ne permet pas de juger les variantes de l’étape 3. Les journaux et mesures de calibration détaillées restent locaux.
