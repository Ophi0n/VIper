# 07d — Chemin critique de la campagne 18

Relevés du côté B instrumenté avec CardTimes. Le seul journal admis est B-1.
Seule la paire A-1/B-1 est admise. B-2 et B-3 contiennent chacune un relevé avec un pipeline en création dans la fenêtre de jeu. A-3 en contient également un. Les manches 2 et 3 sont exclues et aucune passe de remplacement n’est utilisée.

CardTimes a appliqué son filtre de 2 000 draws par image au journal complet de B-1. Sur les 39 relevés retenus, 34 se trouvent dans la fenêtre de 180 s. Un relevé la précède de 3,3 s et quatre la suivent, jusqu’à +196,2 s. Les chiffres ci-dessous décrivent les 39 relevés conservés par l’outil d’origine.

## Lecture du protocole

**Cas non établi.** Dans la passe B-1, I dépasse le seuil s et B reste sous 97 % de F_A, ce qui écarte R1. Le sommeil de cadence S est à 0,000 ms et W est inférieur à s, ce qui écarte R2 à R5. La comparaison A/B ne contient qu’une passe de chaque côté. Sa borne bootstrap n’est pas utilisable comme h et D reste non mesuré. Les résultats disponibles ne départagent donc pas R6 et R7.

| Condition prioritaire | Valeurs non mesurées |
| --- | --- |
| R6 | D (borne issue de F_A et h) |
| R7 | D (borne issue de F_A et h) |

| Symbole | Quantité | Valeur |
| --- | --- | ---: |
| F | frame | 39.600 |
| B | card busy | 29.950 |
| I | card idle | 10.477 |
| S | asleep in waits for a frame event | 0.000 |
| W | the title's frame waiting for the card | 0.211 |
| I_copy | card idle: a submission sent and not begun, behind a wait for the copy queue | 3.714 |
| I_unsent | card idle: a submission not yet sent | 4.884 |
| F_A | A, médiane de ms/image dans le résumé | 42.100 |
| h | B/A pour game.frame_ms, borne haute à 95 % | non mesuré |
| s | 3 % de F | 1.188 |
| D | max(0, F_A × (h − 1)) | non mesuré |

Les temps et bornes sont en millisecondes par image. h est un ratio. D impute tout le coût possible de l’instrumentation au côté CPU.

## Relevé de la passe instrumentée

La dispersion entre passes ne peut pas être mesurée avec un seul journal admis.

| Passe | Relevés CardTimes | F, ms | I, ms | W, ms |
| --- | ---: | ---: | ---: | ---: |
| B-1 | 39 | 39.600 | 10.477 | 0.211 |

## Tous les relevés CardTimes retenus

39 reports kept of 91 frame lines, 39 of them with the card's times.

### Critical path

Derived from the medians above, in ms a frame; `-` where the logs have no line for it.

| quantity | ms a frame | how it is had |
|---|---:|---|
| frame | 39.600 | F: `ms/frame` of the frame line |
| card busy | 29.950 | B: `card graphics queue ms`, every stretch of the graphics queue's lists |
| card idle | 10.477 | I: `between lists`, the graphics queue's time that no list's timestamps cover |
| card busy + card idle - frame | 0.827 | B + I - F: 0 where every list of the queue landed with its timestamps (medians of separate samples do not add up exactly) |
| card idle: a submission not yet sent | 4.884 | I_c: that part of `between lists`; the parts add up to I |
| card idle: a submission sent and not begun, behind a wait for the copy queue | 3.714 | I_c: that part of `between lists`; the parts add up to I |
| card idle: a submission sent and not begun, no wait put on the queue | 0.676 | I_c: that part of `between lists`; the parts add up to I |
| card idle: lists of one submission | 1.251 | I_c: that part of `between lists`; the parts add up to I |
| card idle, inside its parts: the lists' read-backs of their timestamps | 0.376 | the measurement's own cost, by one list in 8 measured |
| the title's calls inside the layer | 9.240 | C: the sum of the calls' ms inside, threads added up |
| of them, ExecuteCommandLists | 6.950 | E |
| of that, preparing under the submission lock | 4.500 | P: `ms preparing` of the frame line; E - P is the wait for the lock, the settles and the hand-over to the relay |
| frame - the title's calls inside the layer | 30.360 | F - C: the title's threads outside those calls, where they are one thread's: its own work and waits, and the recording of draws, which is the layer's too and is not timed |
| asleep in waits for a frame event | 0.000 | the flip event before a present, the frame's token: the pacing, not the card nor the CPU |
| the title's spin, Sleep(0) loops | 0.211 | over the call sites that asked for 0 ms, ms asleep + ms between the calls of a loop: its render thread at the frame before's fence |
| the title's other Sleep loops | 176.820 | the same over the call sites that asked for 1 ms or more: a pool of its own ran out |
| the submitting threads waiting for the card in settles | 0.000 | of `submissions sent ahead per frame` |
| the title's frame waiting for the card | 0.211 | W = spin + settles |

The frame without one cause of the card's idle time. BOUNDS, not predictions: each assumes that nothing else moves. `F - I_c` assumes all of that idle time lies on the frame's critical path, so the frame cannot fall below it by removing that cause alone. `F - min(I_c, W)` caps the gain at W, the time the title's frame was measured waiting for the card: a frame that does not wait for the card does not shorten when the card idles less (W = 0: the card's idle time is slack, the CPU side or the pacing is the limit).

| cause removed | I_c | F - I_c | fps at most | F - min(I_c, W) | fps at most |
|---|---:|---:|---:|---:|---:|
| a submission not yet sent | 4.884 | 34.716 | 28.8 | 39.389 | 25.4 |
| a submission sent and not begun, behind a wait for the copy queue | 3.714 | 35.886 | 27.9 | 39.389 | 25.4 |
| a submission sent and not begun, no wait put on the queue | 0.676 | 38.924 | 25.7 | 39.389 | 25.4 |
| lists of one submission | 1.251 | 38.349 | 26.1 | 39.389 | 25.4 |

### Temps GPU par programme

Médianes et percentiles calculés sur les relevés qui contiennent le programme. Les trois programmes demandés par défaut précèdent les 30 autres les plus lourds quand ils sont disponibles.

| program | samples | median | mean | p5 | p95 |
|---|---:|---:|---:|---:|---:|
| 7a071f906f98311b | 0 | - | - | - | - |
| 39f0e9aeb156a61c.compute | 39 | 0.472 | 0.479 | 0.440 | 0.537 |
| 6697dff15287e544 | 0 | - | - | - | - |
| 90f66a7ce8cd6085.compute | 37 | 1.038 | 0.974 | 0.288 | 1.567 |
| 191ecaed66eea3b1.compute | 9 | 0.938 | 0.937 | 0.746 | 1.121 |
| df3aef23e6df0b24.compute | 22 | 0.570 | 0.662 | 0.228 | 1.229 |
| f8425d3c03df62a0.compute | 2 | 0.568 | 0.568 | 0.503 | 0.632 |
| 6d7fe7745ab9c6d8.compute | 39 | 0.346 | 0.356 | 0.289 | 0.434 |
| 43e24028d4a1faef.pixel | 39 | 0.322 | 0.324 | 0.164 | 0.548 |
| 2fe078146e7045ff.compute | 34 | 0.314 | 0.317 | 0.203 | 0.411 |
| 7c649c422f6208e4.pixel | 39 | 0.307 | 0.306 | 0.297 | 0.313 |
| 64ea0f3428db6a24.pixel | 34 | 0.306 | 0.349 | 0.183 | 0.632 |
| a53a7977fe762268.compute | 39 | 0.284 | 0.286 | 0.207 | 0.415 |
| 3592426e3e9142d8.compute | 22 | 0.274 | 0.271 | 0.177 | 0.349 |
| d9fcb8a4425fc59b.pixel | 36 | 0.269 | 0.295 | 0.147 | 0.537 |
| e8acddeb40f14cdf.mesh | 23 | 0.266 | 0.271 | 0.167 | 0.406 |
| 3b8e20bfbc47af72.pixel | 30 | 0.259 | 0.262 | 0.247 | 0.293 |
| 60aa3af524b8e3d4.pixel | 35 | 0.254 | 0.244 | 0.162 | 0.291 |
| 43fc2af1f70920f1.pixel | 34 | 0.246 | 0.311 | 0.112 | 0.610 |
| 4fb416369fc50b6e.compute | 1 | 0.242 | 0.242 | 0.242 | 0.242 |
| d4f7cbbbf181e452.pixel | 35 | 0.241 | 0.235 | 0.174 | 0.312 |
| 2dc364df5d3278b8.compute | 35 | 0.228 | 0.229 | 0.192 | 0.263 |
| 19acd330dacc8f32.pixel | 31 | 0.226 | 0.306 | 0.105 | 0.681 |
| 59b1ba494f18c894.pixel | 29 | 0.212 | 0.236 | 0.137 | 0.396 |
| 2af15279e972b948.pixel | 7 | 0.207 | 0.236 | 0.113 | 0.428 |
| 940c2635dc1312f4.compute | 14 | 0.207 | 0.214 | 0.190 | 0.247 |
| b58eb3ca6ee46427.compute | 25 | 0.207 | 0.217 | 0.154 | 0.295 |
| 26319e68357cef57.pixel | 20 | 0.192 | 0.194 | 0.088 | 0.357 |
| 3084ebdc38f9b9ec.pixel | 36 | 0.191 | 0.226 | 0.118 | 0.364 |
| 3711fdad456538a1.pixel | 2 | 0.188 | 0.188 | 0.170 | 0.205 |
| 2561af9577c47289.compute | 1 | 0.186 | 0.186 | 0.186 | 0.186 |
| 3b471c122be79b3e.compute | 1 | 0.185 | 0.185 | 0.185 | 0.185 |
| 48e74d16cbfa45e3.pixel | 1 | 0.185 | 0.185 | 0.185 | 0.185 |

### Classement des captures

| program over all reports | listed in | ms a frame | at most |
|---|---:|---:|---:|
| 39f0e9aeb156a61c.compute | 39 of 39 | 0.476 | 0.476 |
| 90f66a7ce8cd6085.compute | 37 of 39 | 0.926 | 0.934 |
| df3aef23e6df0b24.compute | 22 of 39 | 0.388 | 0.457 |
| 6d7fe7745ab9c6d8.compute | 39 of 39 | 0.355 | 0.355 |
| 43e24028d4a1faef.pixel | 39 of 39 | 0.323 | 0.323 |
| 7c649c422f6208e4.pixel | 39 of 39 | 0.307 | 0.307 |
| 64ea0f3428db6a24.pixel | 34 of 39 | 0.295 | 0.309 |
| a53a7977fe762268.compute | 39 of 39 | 0.285 | 0.285 |
| 43fc2af1f70920f1.pixel | 34 of 39 | 0.281 | 0.292 |
| 2fe078146e7045ff.compute | 34 of 39 | 0.279 | 0.298 |
| d9fcb8a4425fc59b.pixel | 36 of 39 | 0.273 | 0.280 |
| 19acd330dacc8f32.pixel | 31 of 39 | 0.227 | 0.245 |
| 6539386abadf88c7.pixel | 35 of 39 | 0.227 | 0.236 |
| 60aa3af524b8e3d4.pixel | 35 of 39 | 0.225 | 0.233 |
| 191ecaed66eea3b1.compute | 9 of 39 | 0.223 | 0.346 |
| d4f7cbbbf181e452.pixel | 35 of 39 | 0.214 | 0.222 |
| 3b8e20bfbc47af72.pixel | 30 of 39 | 0.209 | 0.227 |
| 2dc364df5d3278b8.compute | 35 of 39 | 0.208 | 0.226 |
| 3084ebdc38f9b9ec.pixel | 36 of 39 | 0.202 | 0.209 |
| 59b1ba494f18c894.pixel | 29 of 39 | 0.186 | 0.206 |
| 659fe9cae59dbd88.pixel | 35 of 39 | 0.181 | 0.190 |
| e8acddeb40f14cdf.mesh | 23 of 39 | 0.173 | 0.210 |
| 3592426e3e9142d8.compute | 22 of 39 | 0.161 | 0.230 |
| 7115e46a79c78f98.pixel | 37 of 39 | 0.154 | 0.159 |
| b58eb3ca6ee46427.compute | 25 of 39 | 0.143 | 0.198 |
| 1d4d2029c33ad76f.pixel | 39 of 39 | 0.139 | 0.139 |
| 8cb27ccf2d50c606.compute | 30 of 39 | 0.139 | 0.178 |
| 271a87c54ac648a5.pixel | 34 of 39 | 0.132 | 0.145 |
| 89069e131eabee03.pixel | 31 of 39 | 0.125 | 0.141 |
| 1cd9bc634417a981.pixel | 35 of 39 | 0.122 | 0.133 |
| 84fa3f0e36ec63f4.pixel | 28 of 39 | 0.115 | 0.137 |

### Travail propre de la couche

| work | samples | median | mean | p5 | p95 |
|---|---:|---:|---:|---:|---:|
| layer: FSR upscaler | 39 | 1.504 | 1.519 | 1.495 | 1.613 |
| layer: ray-tracing structure builds | 39 | 1.169 | 1.244 | 0.811 | 1.783 |
| list start, before a draw or dispatch | 39 | 0.512 | 0.519 | 0.501 | 0.539 |
| layer: the present's copy | 39 | 0.424 | 0.409 | 0.230 | 0.437 |
| layer: uploads into texture objects | 27 | 0.400 | 0.403 | 0.383 | 0.435 |
| layer: depth textures and their twins | 39 | 0.260 | 0.278 | 0.252 | 0.381 |
| layer: mip handles' copies | 1 | 0.200 | 0.200 | 0.200 | 0.200 |
| layer: copies back behind the lists | 36 | 0.195 | 0.195 | 0.190 | 0.199 |

### Temps entre les listes

| between lists | samples | median | mean | p5 | p95 |
|---|---:|---:|---:|---:|---:|
| between lists | 39 | 10.477 | 11.703 | 6.695 | 19.930 |
| between lists: a submission not yet sent | 39 | 4.884 | 5.882 | 1.756 | 13.369 |
| between lists: a submission sent and not begun | 39 | 4.610 | 4.581 | 3.686 | 5.350 |
| between lists: a submission sent and not begun, behind a wait for the copy queue | 39 | 3.714 | 3.850 | 3.049 | 4.583 |
| between lists: a list the queue had and not begun, after layer: mip handles' copies | 37 | 1.965 | 2.124 | 1.244 | 3.398 |
| between lists: lists of one submission | 39 | 1.251 | 1.239 | 1.122 | 1.291 |
| between lists: a list the queue had and not begun, after layer: uploads into texture objects | 39 | 1.188 | 1.314 | 0.445 | 2.364 |
| between lists: a list the queue had and not begun, after list start, before a draw or dispatch | 39 | 1.075 | 1.071 | 0.975 | 1.162 |
| between lists: a submission sent and not begun, no wait put on the queue | 39 | 0.676 | 0.731 | 0.519 | 1.042 |
| between lists: a list the queue had and not begun, after layer: copies back behind the lists | 2 | 0.534 | 0.534 | 0.529 | 0.538 |
| between lists: the lists' read-backs of their timestamps, by one in 8 measured | 39 | 0.376 | 0.386 | 0.349 | 0.432 |

### the title's calls, in the layer

| the title's calls, in the layer | samples | median | mean | p5 | p95 |
|---|---:|---:|---:|---:|---:|
| ExecuteCommandLists: calls a frame | 39 | 8.000 | 8.031 | 8.000 | 8.110 |
| ExecuteCommandLists: ms a frame inside | 39 | 6.950 | 7.168 | 5.820 | 9.188 |
| ExecuteCommandLists: the longest, ms | 39 | 6.570 | 8.279 | 4.382 | 13.608 |
| a queue's Signal: calls a frame | 39 | 8.000 | 8.031 | 8.000 | 8.110 |
| a queue's Signal: ms a frame inside | 39 | 0.000 | 0.003 | 0.000 | 0.010 |
| a queue's Signal: the longest, ms | 39 | 0.030 | 0.105 | 0.010 | 0.452 |
| blocking waits for a frame event: calls a frame | 39 | 1.000 | 1.000 | 1.000 | 1.000 |
| blocking waits for a frame event: ms a frame inside | 39 | 0.040 | 0.049 | 0.020 | 0.111 |
| blocking waits for a frame event: the longest, ms | 39 | 0.670 | 0.755 | 0.436 | 1.284 |
| polls of a frame event: calls a frame | 39 | 1.000 | 1.000 | 1.000 | 1.000 |
| polls of a frame event: ms a frame inside | 39 | 0.010 | 0.016 | 0.000 | 0.040 |
| polls of a frame event: the longest, ms | 39 | 0.360 | 0.469 | 0.138 | 0.953 |
| the present: calls a frame | 39 | 1.000 | 1.000 | 1.000 | 1.000 |
| the present: ms a frame inside | 39 | 2.240 | 2.238 | 1.166 | 2.807 |
| the present: the longest, ms | 39 | 13.590 | 20.176 | 11.052 | 42.122 |

### frame events and fences

| frame events and fences | samples | median | mean | p5 | p95 |
|---|---:|---:|---:|---:|---:|
| fence 1 by its signals: ms from the title's signal to the value, at most | 39 | 29.500 | 31.910 | 26.579 | 43.498 |
| fence 1 by its signals: ms from the title's signal to the value, on average | 39 | 15.600 | 15.635 | 13.616 | 17.708 |
| fence 1 by its signals: signals a frame that reached their value | 39 | 8.000 | 8.031 | 8.000 | 8.110 |
| ms a frame asleep in waits for a frame event | 39 | 0.000 | 0.000 | 0.000 | 0.000 |
| waits for a frame event that slept, a frame | 39 | 0.000 | 0.000 | 0.000 | 0.000 |

### the title's own Sleep calls, by call site

| the title's own Sleep calls, by call site | samples | median | mean | p5 | p95 |
|---|---:|---:|---:|---:|---:|
| +0x1e951bb Sleep(2): calls a frame | 39 | 12.500 | 13.015 | 11.480 | 15.360 |
| +0x1e951bb Sleep(2): ms a frame asleep | 39 | 13.590 | 14.245 | 11.162 | 19.647 |
| +0x1e951bb Sleep(2): ms a frame between the calls of a loop | 39 | 0.008 | 0.009 | 0.007 | 0.011 |
| +0x2215b0b Sleep(1000): calls a frame | 39 | 0.000 | 0.008 | 0.000 | 0.100 |
| +0x2215b0b Sleep(1000): ms a frame asleep | 39 | 40.357 | 42.074 | 34.709 | 52.950 |
| +0x2215b0b Sleep(1000): ms a frame between the calls of a loop | 39 | 0.000 | 0.000 | 0.000 | 0.000 |
| +0x25a595c Sleep(12): calls a frame | 2 | 2.250 | 2.250 | 2.115 | 2.385 |
| +0x25a595c Sleep(12): ms a frame asleep | 2 | 9.675 | 9.675 | 9.616 | 9.735 |
| +0x25a595c Sleep(12): ms a frame between the calls of a loop | 2 | 0.000 | 0.000 | 0.000 | 0.000 |
| +0x25a595c Sleep(13): calls a frame | 34 | 2.550 | 2.647 | 2.300 | 3.135 |
| +0x25a595c Sleep(13): ms a frame asleep | 34 | 16.843 | 18.817 | 11.889 | 29.890 |
| +0x25a595c Sleep(13): ms a frame between the calls of a loop | 34 | 0.000 | 0.000 | 0.000 | 0.000 |
| +0x25a595c Sleep(14): calls a frame | 3 | 3.300 | 3.300 | 3.030 | 3.570 |
| +0x25a595c Sleep(14): ms a frame asleep | 3 | 34.578 | 35.261 | 29.332 | 41.669 |
| +0x25a595c Sleep(14): ms a frame between the calls of a loop | 3 | 0.000 | 0.000 | 0.000 | 0.000 |
| +0x32b59a8 Sleep(0): calls a frame | 39 | 1.000 | 1.000 | 1.000 | 1.000 |
| +0x32b59a8 Sleep(0): ms a frame asleep | 39 | 0.040 | 0.056 | 0.011 | 0.153 |
| +0x32b59a8 Sleep(0): ms a frame between the calls of a loop | 39 | 0.000 | 0.000 | 0.000 | 0.000 |
| +0x3a1a214 Sleep(1): calls a frame | 39 | 1.000 | 1.000 | 1.000 | 1.000 |
| +0x3a1a214 Sleep(1): ms a frame asleep | 39 | 1.796 | 1.951 | 1.608 | 2.736 |
| +0x3a1a214 Sleep(1): ms a frame between the calls of a loop | 39 | 0.000 | 0.000 | 0.000 | 0.000 |
| +0x3da3da9 Sleep(16): calls a frame | 39 | 2.300 | 2.395 | 2.100 | 2.820 |
| +0x3da3da9 Sleep(16): ms a frame asleep | 39 | 39.977 | 41.530 | 35.273 | 51.591 |
| +0x3da3da9 Sleep(16): ms a frame between the calls of a loop | 39 | 0.080 | 0.081 | 0.070 | 0.095 |
| +0x43addeb Sleep(0): calls a frame | 39 | 4.000 | 4.185 | 3.500 | 5.220 |
| +0x43addeb Sleep(0): ms a frame asleep | 39 | 0.068 | 0.072 | 0.043 | 0.116 |
| +0x43addeb Sleep(0): ms a frame between the calls of a loop | 39 | 0.000 | 0.000 | 0.000 | 0.000 |
| +0x43ae2ad Sleep(2): calls a frame | 39 | 7.500 | 7.846 | 6.600 | 9.730 |
| +0x43ae2ad Sleep(2): ms a frame asleep | 39 | 19.916 | 20.661 | 17.154 | 25.833 |
| +0x43ae2ad Sleep(2): ms a frame between the calls of a loop | 39 | 0.000 | 0.000 | 0.000 | 0.000 |
| +0x4fb0c27 Sleep(0): calls a frame | 3 | 25.300 | 24.367 | 7.930 | 40.150 |
| +0x4fb0c27 Sleep(0): ms a frame asleep | 3 | 0.007 | 0.007 | 0.003 | 0.011 |
| +0x4fb0c27 Sleep(0): ms a frame between the calls of a loop | 3 | 0.022 | 0.021 | 0.007 | 0.034 |
| +0x5560d93 Sleep(0): calls a frame | 2 | 15.650 | 15.650 | 8.855 | 22.445 |
| +0x5560d93 Sleep(0): ms a frame asleep | 2 | 0.025 | 0.025 | 0.012 | 0.037 |
| +0x5560d93 Sleep(0): ms a frame between the calls of a loop | 2 | 0.002 | 0.002 | 0.001 | 0.002 |
| +0x5560ddf Sleep(0): calls a frame | 4 | 3.000 | 3.900 | 0.930 | 8.130 |
| +0x5560ddf Sleep(0): ms a frame asleep | 4 | 0.010 | 0.032 | 0.002 | 0.093 |
| +0x5560ddf Sleep(0): ms a frame between the calls of a loop | 4 | 0.000 | 0.000 | 0.000 | 0.001 |
| +0x986b03 Sleep(0): calls a frame | 39 | 1.000 | 1.000 | 1.000 | 1.000 |
| +0x986b03 Sleep(0): ms a frame asleep | 39 | 0.037 | 0.051 | 0.011 | 0.127 |
| +0x986b03 Sleep(0): ms a frame between the calls of a loop | 39 | 0.000 | 0.000 | 0.000 | 0.000 |

### submissions sent and not begun, by the waits ahead of them

| submissions sent and not begun, by the waits ahead of them | samples | median | mean | p5 | p95 |
|---|---:|---:|---:|---:|---:|
| behind a wait for the copy queue: ms a frame | 39 | 3.714 | 3.850 | 3.049 | 4.583 |
| behind a wait for the copy queue: of them, ms before a submission sent under 1 ms before the list ahead of it ended, or after | 39 | 2.896 | 2.824 | 1.798 | 3.463 |
| behind a wait for the copy queue: of them, such stretches a frame | 39 | 1.100 | 1.244 | 0.700 | 2.110 |
| behind a wait for the copy queue: sent before it by, ms at most | 39 | 28.190 | 29.895 | 24.840 | 38.735 |
| behind a wait for the copy queue: sent before it by, ms on average | 39 | 10.930 | 10.894 | 9.187 | 12.566 |
| behind a wait for the copy queue: stretches a frame | 39 | 8.300 | 8.287 | 7.390 | 9.410 |
| behind a wait for the copy queue: submissions a frame sent before that | 39 | 7.300 | 7.277 | 6.200 | 8.100 |
| no wait put on the queue: ms a frame | 39 | 0.676 | 0.731 | 0.519 | 1.042 |
| no wait put on the queue: of them, ms before a submission sent under 1 ms before the list ahead of it ended, or after | 39 | 0.224 | 0.239 | 0.126 | 0.372 |
| no wait put on the queue: of them, such stretches a frame | 39 | 1.200 | 1.279 | 0.700 | 2.010 |
| no wait put on the queue: sent before it by, ms at most | 39 | 28.760 | 31.225 | 25.984 | 43.411 |
| no wait put on the queue: sent before it by, ms on average | 39 | 15.010 | 15.071 | 12.969 | 17.701 |
| no wait put on the queue: stretches a frame | 39 | 6.600 | 6.697 | 4.730 | 8.830 |
| no wait put on the queue: submissions a frame sent before that | 39 | 5.800 | 5.774 | 3.500 | 7.800 |

### the copy queue

| the copy queue | samples | median | mean | p5 | p95 |
|---|---:|---:|---:|---:|---:|
| MB of buffer objects a frame | 195 | 16.710 | 16.666 | 15.878 | 17.156 |
| MB of pieces a frame | 195 | 1.130 | 1.347 | 0.134 | 3.426 |
| MB of taken buffers a frame | 195 | 4.370 | 4.391 | 4.260 | 4.610 |
| MB of the fed graphics heap a frame | 195 | 28.550 | 28.682 | 26.597 | 31.522 |
| copies of buffer objects a frame | 195 | 70.700 | 70.839 | 68.270 | 74.430 |
| copies of pieces a frame | 195 | 51.400 | 66.453 | 11.770 | 188.240 |
| copies of taken buffers a frame | 195 | 8.100 | 8.227 | 7.900 | 9.100 |
| copies of the fed graphics heap a frame | 195 | 5672.200 | 6144.694 | 4027.920 | 9440.170 |
| fence signals a frame | 195 | 8.700 | 8.730 | 7.800 | 9.700 |
| host submissions put behind it a frame | 195 | 8.700 | 8.730 | 7.800 | 9.700 |
| lists a frame | 195 | 8.700 | 8.730 | 7.800 | 9.700 |
| of them, it had not reached | 195 | 8.200 | 8.285 | 7.200 | 9.400 |

### submissions sent ahead

| submissions sent ahead | samples | median | mean | p5 | p95 |
|---|---:|---:|---:|---:|---:|
| fence signals set behind flights | 195 | 8.000 | 8.030 | 8.000 | 8.000 |
| ms a frame waiting for the card in settles | 195 | 0.000 | 0.002 | 0.000 | 0.000 |
| of them, by a buffer copy | 195 | 0.000 | 0.000 | 0.000 | 0.000 |
| of them, by a fill of upload memory | 195 | 0.000 | 0.000 | 0.000 | 0.000 |
| of them, by another copy | 195 | 0.000 | 0.000 | 0.000 | 0.000 |
| settles a frame | 195 | 0.000 | 0.002 | 0.000 | 0.000 |
| settles for a blocking fence wait | 195 | 0.000 | 0.000 | 0.000 | 0.000 |
| settles for a step of ours | 195 | 0.000 | 0.000 | 0.000 | 0.000 |
| settles for a synchronous submission or present | 195 | 0.000 | 0.000 | 0.000 | 0.000 |
| settles for a wait for a memory value | 195 | 0.000 | 0.000 | 0.000 | 0.000 |
| settles for lists in the air | 195 | 0.000 | 0.002 | 0.000 | 0.000 |
| settles for title memory changed under shader writes | 195 | 0.000 | 0.000 | 0.000 | 0.000 |
| settles for title memory read | 195 | 0.000 | 0.000 | 0.000 | 0.000 |
| submissions a frame | 195 | 10.000 | 10.031 | 10.000 | 10.000 |
| waits for memory values met by a bottom-of-pipe write | 195 | 0.000 | 0.000 | 0.000 | 0.000 |

### waiting for the card in settles, by what settled

| waiting for the card in settles, by what settled | samples | median | mean | p5 | p95 |
|---|---:|---:|---:|---:|---:|
| ms for a blocking fence wait | 195 | 0.000 | 0.000 | 0.000 | 0.000 |
| ms for a step of ours | 195 | 0.000 | 0.000 | 0.000 | 0.000 |
| ms for a synchronous submission or present | 195 | 0.000 | 0.000 | 0.000 | 0.000 |
| ms for a wait for a memory value | 195 | 0.000 | 0.000 | 0.000 | 0.000 |
| ms for lists in the air | 195 | 0.000 | 0.002 | 0.000 | 0.000 |
| ms for title memory changed under shader writes | 195 | 0.000 | 0.000 | 0.000 | 0.000 |
| ms for title memory read | 195 | 0.000 | 0.000 | 0.000 | 0.000 |

### the relay

| the relay | samples | median | mean | p5 | p95 |
|---|---:|---:|---:|---:|---:|
| flights landed a frame | 195 | 10.000 | 10.031 | 9.900 | 10.200 |
| landings a frame | 195 | 9.400 | 9.217 | 7.900 | 9.900 |
| ms a frame landing | 195 | 3.200 | 3.497 | 2.470 | 5.330 |
| ms a frame waiting for fetches of card copies' pieces | 195 | 0.000 | 0.000 | 0.000 | 0.000 |
| ms a frame waiting for the card with nothing to land | 195 | 32.800 | 32.993 | 29.540 | 37.430 |

### presents sent ahead

| presents sent ahead | samples | median | mean | p5 | p95 |
|---|---:|---:|---:|---:|---:|
| earlier presents the card had not finished at each, on average | 195 | 0.000 | 0.001 | 0.000 | 0.000 |
| earlier presents the card had not finished, at most | 195 | 0.000 | 0.015 | 0.000 | 0.000 |
| ms from that call to the present's flight landing, on average | 195 | 20.200 | 20.406 | 18.070 | 23.400 |
| ms from that call to the present's flight landing, the longest | 195 | 26.400 | 27.334 | 22.870 | 33.730 |
| presents landed | 195 | 25.000 | 24.795 | 20.000 | 29.000 |
| presents since the last line | 195 | 25.000 | 24.795 | 20.000 | 29.000 |
| the swap chain's Present call, ms on average | 195 | 0.310 | 0.284 | 0.020 | 0.350 |
| the swap chain's Present call, ms the longest | 195 | 0.500 | 0.447 | 0.000 | 0.600 |

### The title's frame by the millisecond after its present

Over 39 reports, a frame: 7715 draws and dispatches recorded, 7.9 ExecuteCommandLists begun. The first submission begins in millisecond 1; -0.0% of the draws are recorded before it. Half of the draws are recorded by millisecond 24, 90% by 36; half of the submissions are begun by millisecond 35, 90% by 47. The last millisecond listed holds all that came later (the layer counts 48).

| millisecond | draws recorded | submissions begun |
|---:|---:|---:|
| 1 | 0.2 | 0.08 |
| 2 | 0.2 | 0.27 |
| 3 | 0.4 | 0.35 |
| 4 | 1.5 | 0.12 |
| 5 | 5.3 | 0.02 |
| 6 | 13.6 | 0.00 |
| 7 | 28.5 | 0.00 |
| 8 | 53.8 | 0.00 |
| 9 | 85.6 | 0.04 |
| 10 | 114.9 | 0.05 |
| 11 | 147.8 | 0.01 |
| 12 | 183.0 | 0.00 |
| 13 | 197.7 | 0.00 |
| 14 | 186.4 | 0.00 |
| 15 | 180.5 | 0.00 |
| 16 | 179.7 | 0.00 |
| 17 | 192.8 | 0.01 |
| 18 | 250.7 | 0.01 |
| 19 | 316.2 | 0.03 |
| 20 | 357.0 | 0.06 |
| 21 | 373.6 | 0.08 |
| 22 | 375.3 | 0.12 |
| 23 | 368.2 | 0.15 |
| 24 | 347.3 | 0.21 |
| 25 | 329.1 | 0.23 |
| 26 | 319.8 | 0.26 |
| 27 | 317.4 | 0.23 |
| 28 | 307.5 | 0.21 |
| 29 | 292.5 | 0.18 |
| 30 | 277.8 | 0.16 |
| 31 | 260.8 | 0.15 |
| 32 | 241.0 | 0.18 |
| 33 | 214.9 | 0.24 |
| 34 | 186.7 | 0.34 |
| 35 | 161.4 | 0.40 |
| 36 | 139.3 | 0.40 |
| 37 | 119.6 | 0.37 |
| 38 | 103.7 | 0.36 |
| 39 | 87.8 | 0.32 |
| 40 | 73.9 | 0.26 |
| 41 | 61.8 | 0.22 |
| 42 | 53.2 | 0.21 |
| 43 | 43.8 | 0.19 |
| 44 | 36.2 | 0.18 |
| 45 | 27.8 | 0.18 |
| 46 | 22.1 | 0.16 |
| 47 | 16.6 | 0.13 |
| 48 | 59.3 | 0.69 |
