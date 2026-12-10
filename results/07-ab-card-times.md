# 07 — Coût de l’instrumentation CardTimes

Graine du tirage **910000218**. Series S en 1080p, FSR Équilibré et génération d’images coupée.
A correspond au mode de référence. B active les temps détaillés de la carte.

## Validité des passes

| Série | Manche | Ordre | Côté | Fin | Relevés gardés | File maximale en jeu | Trois dernières files | CardTimes | GPU retiré | Décision |
|---|---:|---:|---|---|---:|---:|---|---|---|---|
| card-times | 1 | 1 | A | fenêtre écoulée | 39 | 0 | 0, 0, 0 | non | non | retenu |
| card-times | 1 | 2 | B | fenêtre écoulée | 39 | 0 | 0, 0, 0 | oui | non | retenu |
| card-times | 2 | 1 | A | fenêtre écoulée | 39 | 0 | 0, 0, 0 | non | non | écarté (autre côté de la manche indisponible ou écarté) |
| card-times | 2 | 2 | B | fenêtre écoulée | 39 | 1 | 0, 0, 0 | oui | non | écarté (pipelines en compilation dans les relevés en jeu) |
| card-times | 3 | 1 | B | fenêtre écoulée | 39 | 1 | 0, 0, 0 | oui | non | écarté (pipelines en compilation dans les relevés en jeu) |
| card-times | 3 | 2 | A | fenêtre écoulée | 40 | 1 | 0, 0, 0 | non | non | écarté (pipelines en compilation dans les relevés en jeu) |

Le filtre officiel garde les relevés d’au moins 2 000 draws par image. Il conserve aussi les relevés de fermeture au-delà de la fenêtre théorique. Passes concernées et compteurs card-times A-1 (4), card-times B-1 (4).

## Relevés avec compilation pendant la mesure

- B-2 (card-times) compte 1 relevé(s) avec compilation. 168,7 s après le démarrage du chronomètre, 6828 draws/image, file 1, 0 draw écarté par image.
- B-3 (card-times) compte 1 relevé(s) avec compilation. 40,4 s après le démarrage du chronomètre, 7312 draws/image, file 1, 0 draw écarté par image.
- A-3 (card-times) compte 1 relevé(s) avec compilation. 46,4 s après le démarrage du chronomètre, 6002 draws/image, file 1, 0 draw écarté par image.

## Démarrage avant les relevés en jeu

| Série | Manche | Côté | Pipelines listés | Variantes quad-mask | Ensembles de cibles | Attente du menu (ms) | Défauts du cache vérifié observés |
|---|---:|---|---:|---:|---:|---:|---:|
| card-times | 1 | A | 83557 | 11682 | 7 | 304561 | 0 |
| card-times | 1 | B | 83558 | 11682 | 7 | 220517 | 0 |
| card-times | 2 | A | 83562 | 13723 | 8 | 375178 | 489 |
| card-times | 2 | B | 83567 | 13723 | 8 | 209739 | 0 |
| card-times | 3 | B | 83576 | 13725 | 8 | 198986 | 0 |
| card-times | 3 | A | 83579 | 13728 | 8 | 194232 | 0 |

Les défauts du cache vérifié sont le plus grand compteur journalisé avant le premier relevé en jeu, à partir de 2 000 draws par image. Cette valeur est une borne observée. Le contrôle de la compilation en cours porte sur les relevés en jeu.

## Observation à l’écran après la première passe

> Aucune différence visible

Observation du joueur recueillie à la fin de A-1.

## Écart de trajet signalé

Accident de conduite signalé par le joueur durant B-2 (passe 4), instant non indiqué. Le joueur indique que cet événement peut expliquer une observation inhabituelle.
Son instant et son effet sur les mesures restent indéterminés.

## Décision pour les manches 2 et 3

Les paires 2 et 3 restent dans les relevés bruts. Le comparatif principal à cache chaud retient la paire 1. Le joueur a délégué le choix de reprendre des passes et la session a gardé les six passes prévues.

## Médianes des relevés des manches retenues

| Indicateur | A | B |
|---|---:|---:|
| ms/frame | 42,1 | 39,6 |
| fps | 23,7 | 25,3 |
| ms preparing | 4,1 | 4,5 |
| present p99 ms | 58,1 | 56 |
| present longest ms | 71,1 | 60,5 |

Le plus long présent est ici la médiane des maxima de chaque relevé de cinq secondes.

## Comparaisons par manche

**1 manche(s) complète(s) et valide(s).** Deux paires sont nécessaires pour une comparaison appariée. Un verdict non concluant signifie que le surcoût reste indéterminé dans cet essai.

| Grandeur | Paires utilisées | B/A | IC à 95 % | Test | p | Verdict à δ = 3 % |
|---|---:|---:|---|---|---:|---|
| game.frame_ms | 1 (descriptif) | 0,9406 | indisponible | — | — | non concluant |
| game.preparing_ms | 1 (descriptif) | 1,0976 | indisponible | — | — | non concluant |
| game.fps | 1 (descriptif) | 1,0675 | indisponible | — | — | non concluant |
| game.present_p95_ms | 1 (descriptif) | 0,9503 | indisponible | — | — | non concluant |
| game.present_p99_ms | 1 (descriptif) | 0,9639 | indisponible | — | — | non concluant |

Les enregistrements scellés viper.run/1 restent locaux, car ils contiennent le chemin du paquet. Les tableaux ci-dessus reprennent leurs résultats sans chemins locaux.

Avec une seule paire valide, B/A décrit uniquement les deux passes. Les intervalles et tests produits par l’outil dans ce cas restent dans les sorties locales et ne permettent pas d’estimer une incertitude ni une valeur p utilisable.
