# 04 — Chauffe du paquet au menu

Chauffe confirmée au menu.
Processus arrêté après une demande de fermeture et 20 secondes d’attente. Code de sortie du jeu indisponible.

File des trois derniers relevés observés 0, 0, 0.

## File de pipelines

- pipelines: those of the title's creations in earlier runs are queued listed=83557 queued=83557 quad_mask_variants=11682 their_target_sets=7 without_a_stored_shader=0 ms=5810
- pipelines: every queued one is made, the title gets its input made=95239 held_ms=484133

## Clé du cache

- shader cache: keyed by the translator's sources: a change to its code translates every shader again why="the cache folder has no translation manifest (larp shader-manifest writes it)"

## Traductions et lectures

- shader cache: translated so far hits=20874 misses=1 verified_misses=0
- shader cache: translated so far hits=20874 misses=10 verified_misses=0
- shader cache: translated so far hits=20874 misses=100 verified_misses=0
- shader cache: translated so far hits=20874 misses=1000 verified_misses=0
- shader cache: served from the cache so far hits=20000 misses=0 verified_misses=0

## Modèle hôte

- host device: wave lanes min=32 max=64
- host shader probes native_half=false native_half_ops=false native_min_max=true rdna4=false
- host submission paths: the fed graphics heap is written in the card's memory where gpu_upload_heaps and fed_gpu_upload (LARP_FED_GPU_UPLOAD), else staged and copied up the copy queue; streamed geometry's buffers are whole where geometry_whole (LARP_GEOMETRY_WHOLE) and the card has geometry_whole_from_mb, else mapped tile by tile; LARP_SPARSE_IDLE_MS; LARP_LATE_MOST gpu_upload_heaps=false fed_gpu_upload=false geometry_whole=true card_memory_mb=12243 geometry_whole_from_mb=16384 sparse_idle_ms=2000 late_most=256

## Champs de l’enregistrement de traduction

- signature 7b23ead4c8c0301accbeb03811f62147b70d1d6f20bdef9a36f8d094e8fe7e68
- host.amd 1
- host.rdna2 1
- host.rdna4 0
- host.max_wave 64
- host.view_heap_limit 999999
- host.view_title_limit 606782
- host.native_half 0
- host.native_half_ops 0
- host.native_min_max 1

## Retrait du périphérique

Aucun retrait signalé.

## Reprise après pression mémoire

Le premier lancement à froid a tenu le menu environ 61 minutes. La file a culminé à 95 196 pipelines. Au déclenchement de la fermeture il en restait 8 273, avec 0,59 Gio libres sur C:, 0,53 Gio de mémoire virtuelle disponible et 16,61 Gio de mémoire privée pour le processus. La fenêtre n’a pas fermé dans le délai de 20 secondes. Seul le processus du paquet de campagne a été arrêté, code de sortie −1. Les trois derniers relevés étaient 7 993, 7 947 et 7 903. Aucun retrait du GPU ou reset du pilote signalé.

La fermeture a laissé 6,09 Gio libres sur C: et 15,01 Gio de mémoire virtuelle disponible. La chauffe a repris sur le même paquet, en conservant les écritures du cache et les réglages. La durée d’attente du menu indiquée ci-dessus appartient à ce deuxième lancement. Elle ne représente pas un démarrage à froid complet.
