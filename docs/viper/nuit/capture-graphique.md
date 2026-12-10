# Capture et rejeu des draws, et ce que la campagne 17 a appris

Branche `viper/capture-gfx`, ouverte sur `viper/night` (`3943dae4`), non poussée. Le programme le plus lourd de la première campagne est un pixel shader (`456f02b52910aabc.pixel`, 1,55 ms par image [PC 9 déc.]) : la capture de niveau A ne savait prendre que des dispatches de calcul. Cette branche lui ajoute les draws (`viper.draw/1`), puis corrige ce qui a empêché la campagne 17 d'écrire un seul paquet. La référence du format, de la capture et du rejeu est [../lab/capture-niveau-a.md](../lab/capture-niveau-a.md) ; ce document dit ce qui a été fait, ce qui est établi et ce qui attend la carte.

**Rien de cette branche n'a tourné sous Windows.** Le code D3D12 est vérifié par le type (`cargo check --target x86_64-pc-windows-msvc`, avec et sans `diagnostics`) ; les tests WARP sont écrits et n'ont jamais été lancés ; aucun temps n'est donné ici.

| Commit | Contenu |
|---|---|
| `9097551b` | `viper-capture` : le schéma `viper.draw/1`, les visibilités de la signature racine, les plans des textures, le lecteur et ses refus, le générateur de draws synthétiques |
| `aeaf0687` | `viper-probe replay` : un dispatch capturé indirectement est rejoué par un `ExecuteIndirect` ; test WARP |
| `0d5c5b4b` | `LARP_CARD_TIMES` (build `diag`) : les programmes de `LARP_RECORD` listés au-delà des 40 plus lourds |
| `33b25439` | capture des dispatches indirects d'un enregistrement, emplacements propres des listes, issues par image |
| `259d818d` | `LARP_D3D12_DRED=0` éteint DRED |
| `45dce903` | vues mises en scène lues par leur propriétaire, barrières des copies, compteurs par programme |
| `c67030bd` | `viper-lab cardtimes` : classement par coût sur tous les relevés, avec la couverture |
| `404daaee` | `viper-probe replay` : le rejeu des draws, ses variantes et son test WARP |
| `75ec7c46` | `viper-lab autolab` : l'étalonnage d'un paquet de draw par ses draws dans l'image |
| `9988fb13` | `larp-gpu` : la capture des draws |

## 1. La campagne 17 : pourquoi aucun paquet, et ce qui change

L'[analyse de Codex](https://github.com/Ophi0n/VIper/blob/viper/results/2026-12-10-rx6700xt-autolab/results/analyse-echec-capture.md) établit les causes ; la branche les traite ainsi.

1. **Les dispatches indirects.** `915ed81ea580a276`, `90f66a7ce8cd6085` et `df3aef23e6df0b24` passent par `ExecuteIndirect` (un enregistrement, sans compte, avec numéro de premier groupe), chemin qui n'appelait pas le producteur de paquets. Ce cas est maintenant capturé : les 12 octets de l'enregistrement sont copiés juste avant l'exécution, après une attente globale sur tout ce qui précède, et deviennent `dispatch` à l'écriture (`capture.indirect=true`). Le rejeu exécute le même dispatch par un `ExecuteIndirect` d'un enregistrement de ces groupes. Les exécutions de plusieurs enregistrements, à compte lu par la carte ou découpées sont refusées avec leur raison : `viper.dispatch/1` ne porte qu'un triplet. Test WARP : le paquet de somme par table, marqué indirect, doit donner `ok`, puis son rejeu chronométré en fumée doit porter `call=indirect` sur la base et son jumeau. La capture elle-même n'a aucun test hors du jeu.
2. **Le refus de `f8425d3c03df62a0`.** Son emplacement est dans la zone mise en scène : la ressource y est tenue par `Staged` ou par un `FrameSet`, jamais par `HostHeap::kept`, et la garde d'identité du plan refusait donc la vue. La ressource est maintenant notée à la création de la vue (`note_held`, appelée par `stage::make_kept`, `FrameSet::add` et `HostHeap::make_held` pour les emplacements propres des listes), avec une référence forte gardée jusqu'à la prochaine écriture de l'emplacement. La garde d'identité reste. Les copies du paquet sont maintenant suivies d'une attente (`Wait::CopyAfter`) avant l'appel. Aucun test ne passe par le vrai producteur : il faudrait l'hôte de la couche.
3. **Dire ce qu'il advient de chaque programme.** Chaque appel d'un programme surveillé est compté par image et par genre (direct, indirect, draw) avec son issue. Le journal dit l'issue de chaque programme chaque fois qu'elle change d'une image à l'autre (« neither dispatched nor drawn », « dispatched indirectly, a package started », « drawn, not packaged, <raison> »), et toutes les 30 s un bilan : images, appels par genre, appels perdus avant l'accroche, plans entrés, paquets commencés, écrits, perdus, en attente, raisons de refus avec leur compte. Une campagne distingue ainsi « n'a jamais tourné » de « a tourné et n'a pas été pris ».
4. **Pourquoi des programmes manquent aux temps de la carte de la session de capture.** `LARP_CARD_TIMES` ne liste par relevé que les 40 genres de travail les plus lourds (et les 30 programmes de draws les plus lourds), sur plus de 1 400. Un programme intermittent ou léger peut tourner sans paraître : dans les références release, `90f66a7ce8cd6085` paraît dans 0 relevé sur 34 puis 30 sur 35 [PC 10 déc., analyse de Codex]. En build `diag`, le travail de la couche et les intervalles entre listes prennent plus de ces 40 places, et la session à 4,7 images par seconde en change les poids. Le filtre de 2 000 draws par image de `viper-lab cardtimes` porte sur des relevés entiers et ne fait disparaître aucun programme en particulier. Correction : en build `diagnostics`, les programmes de `LARP_RECORD` sont toujours listés au-delà des 40 et des 30. L'absence d'un programme des extraits ne prouve pas qu'il n'a pas tourné ; le bilan du point 3 le dit.
5. **Le ralentissement de la session de capture** (25 à 4,7 images par seconde) vient d'abord de DRED, qui en build `diag` note chaque draw et dispatch en entier. `LARP_D3D12_DRED=0` l'éteint maintenant (avant, toute valeur l'allumait) ; une session de capture se fait DRED éteint, et l'enregistreur le rappelle au démarrage s'il le trouve allumé. Que des paquets s'écrivent DRED éteint n'est pas encore vérifié en jeu.

**Le choix des cibles.** `viper-lab cardtimes` classait les programmes par la médiane sur les seuls relevés qui les listent, ce qui favorise un programme rare (`191ecaed66eea3b1` en tête pour 15 relevés sur 69). Il ajoute un tableau « program over all reports » et une clé `coverage` au JSON : le coût par image sur tous les relevés, un relevé qui ne liste pas le programme comptant zéro, avec une borne haute (il y a pris au plus le moindre élément de sa liste) et la couverture (`listed in N of M`). Le choix des captures se fait sur ce tableau. Le changement est additif : 167 lignes ajoutées, aucune retirée.

## 2. Le format `viper.draw/1`

Un paquet de draw est un paquet de dispatch dont le champ `dispatch` est remplacé par `draw`. Le programme sous test est l'étage surveillé (`program.stage` vaut `vertex` ou `pixel`) ; `translation` en est la traduction et le programme console ; l'autre étage est `draw.partner`, capturé tel quel et jamais remplacé. `draw` porte l'état fixe du pipeline hôte (disposition d'entrée, rastériseur, profondeur et stencil, mélange par cible, masque d'échantillons, formats des cibles et de la profondeur, nombre d'échantillons), la topologie posée sur la liste, les tampons de sommets et d'index, les vues de cibles et de profondeur, les viewports, scissors, facteur de mélange et référence de stencil, et l'appel. La signature racine gagne la visibilité de chaque paramètre (les deux étages ont leurs données utilisateur au même registre), les textures leur nombre de plans (une profondeur avec stencil en a deux). Les sorties sont les cibles, la profondeur quand le draw peut l'écrire, et les UAV ; le contenu des cibles et de la profondeur avant le draw est capturé, puisqu'un draw lit ce que les précédents ont écrit. Un paquet `viper.dispatch/1` est écrit octet pour octet comme avant. Détail : [../lab/capture-niveau-a.md](../lab/capture-niveau-a.md), « Les draws ».

## 3. Ce qui est capturé, ce qui est refusé

Est capturé le premier draw (`LARP_RECORD_PACKAGES`, 1 par défaut) d'un programme de sommets ou de pixels surveillé en `:p`, direct, indexé ou non. Sont refusés, la raison au journal : un pipeline de mesh ; un draw sous un masque de quad qui laisse des pixels de côté, ou une variante de masque de quad ; les rectangles de la console et tout pipeline fait avec un étage géométrique ou un test de bornes de profondeur de la couche ; des cibles multiéchantillonnées ; un mélange qui lit un facteur de mélange jamais posé ; une cible ou une profondeur qui n'est pas la copie hôte de sa texture titre ; un draw indirect ; et, pour chaque étage, les refus du dispatch (mémoire du titre par adresse, structures de rayons, vues choisies dans tout le tas, emplacement non noté, tampon inconnu, copies trop grosses). Ne sont pas refusés, et ne sont fidèles qu'au contrôle A/A près : un tampon de sommets sans copie hôte (lu comme des zéros, comme la couche le fait), une topologie de la console dessinée en liste de triangles, une texture à la fois cible et lue.

## 4. Le rejeu et les verdicts

`viper-probe replay` rejoue un paquet de draw comme un paquet de dispatch : le pipeline graphique est refait de l'état capturé, la variante à la place de l'étage sous test ; chaque échantillon restaure tout le contenu capturé, cibles et profondeur comprises, hors des timestamps, puis le draw seul est entre les timestamps. Les variantes sont les mêmes (`base`, `aa:base`, `--dxil`, `--translate`, `--variants-file`). Les verdicts suivent les mêmes règles : bit à bit sur toutes les sorties, déterminisme sur deux exécutions, et `incompatible-binding` pour une variante qui lie un registre invisible à son étage, déclare une autre interface hôte ou change ses parties de signature `ISG1`, `OSG1` ou `PSG1`. Les enregistrements `viper.run/1` portent `stage`, `draw` et `draws_per_sample`. `viper-lab autolab run` prend un dossier de paquets de draws comme de dispatches ; son étalonnage lit `draws_in_frame`.

Le temps d'un draw comprend les sommets et la rastérisation : seul l'écart entre variantes du même étage a un sens. Une variante qui change `discard` ou l'export de profondeur change le test de profondeur précoce.

## 5. Ce que le Codex du propriétaire lance (campagne 18 ou suivante)

Le build de diagnostic, `viper-probe` et `viper-lab` viennent tous de la tête de cette branche une fois fusionnée.

1. Construire :
   ```
   cargo build --profile diag -p larp --features diagnostics
   cargo build --release -p viper-probe -p viper-lab
   ```
2. Choisir les cibles dans le `play.log` d'une partie release avec `LARP_CARD_TIMES=1` : `viper-lab cardtimes play.log --out <dossier>`, puis les trois ou quatre premiers programmes `.pixel` du tableau « program over all reports » (couverture rapportée à côté), et les programmes de calcul de tête comme avant.
3. Jouer la scène avec le build `diag`, DRED éteint (`gpu_debug` éteint, `LARP_D3D12_DRED` absent ou à `0`), `LARP_RECORD="<hash>:p,..."`, `LARP_RECORD_PACKAGES_DIR` hors du dépôt, `LARP_CARD_TIMES=1`. Rapporter le premier bilan « dispatch packages over N frames presented » qui suit la scène, et chaque `dispatch package: written` ou `not written, <raison>`.
4. Rejouer chaque paquet tel quel sur la carte (contrôle A/A) : `viper-probe replay <paquet> --adapter hardware --aa --out replay.jsonl`. Une base qui n'est pas `ok` est le résultat à rapporter d'abord : la capture n'est pas fidèle pour ce programme.
5. Lancer `viper-lab autolab run <dossier des paquets> --probe target\release\viper-probe.exe --out <dossier> --card-times <cardtimes.json de la même partie>` comme pour les paquets de calcul ([../lab/autolab.md](../lab/autolab.md)).
6. Ne rapporter que les verdicts, les enregistrements, les bilans et les raisons. Jamais un paquet, un blob ou un DXIL.

## 6. Statut

Statuts dans l'ordre où un élément les atteint ; le dernier atteint dit ce qui manque.

| Élément | Statut atteint | Ce qui manque |
|---|---|---|
| Format `viper.draw/1`, lecteur, refus, compatibilité des paquets de dispatch | Testé sur Mac (25 tests de `viper-capture`) | Validé en CI |
| Générateur de draws synthétiques, écriture d'un draw depuis une relecture | Testé sur Mac | Validé en CI |
| Conversions D3D12 de l'état fixe, des vues de cibles, de la signature racine avec visibilités | Implémenté (vérifié par le type ; tests Windows écrits) | Validé en CI |
| Rejeu d'un draw, verdicts, chronométrage, enregistrements | Implémenté ; partie portable testée sur Mac | Testé sur WARP (test écrit), puis validation matérielle |
| Liaisons par visibilité, signatures `ISG1`/`OSG1`/`PSG1` | Testé sur Mac | Testé sur WARP (dans le test écrit) |
| Capture des draws dans `larp-gpu` | Implémenté (vérifié par le type, avec et sans `diagnostics`) | En attente de validation matérielle : aucun test hors du jeu |
| Dispatch indirect : capture | Implémenté | En attente de validation matérielle |
| Dispatch indirect : rejeu par `ExecuteIndirect` | Implémenté ; partie portable testée sur Mac | Testé sur WARP (test écrit) |
| Propriétaires des vues mises en scène et des emplacements de liste, barrières des copies | Implémenté | En attente de validation matérielle |
| Issues par programme et bilan toutes les 30 s | Implémenté | En attente de validation matérielle |
| Programmes surveillés au-delà des 40 dans `LARP_CARD_TIMES` | Implémenté | En attente de validation matérielle |
| Classement de `viper-lab cardtimes` par coût sur tous les relevés | Testé sur Mac | Validé en CI |
| `LARP_D3D12_DRED=0` | Implémenté | En attente de validation matérielle (paquets écrits DRED éteint) |
| Autolab sur un paquet de draw | Testé sur Mac (tests d'autolab inchangés) | Un test d'autolab sur WARP avec un paquet de draw n'existe pas |

**Vérifié mathématiquement** ne s'applique à rien ici : aucune propriété de cette branche n'est prouvée.

## 7. Ce qui n'est pas fait

- Aucun test ne passe par le vrai producteur de paquets (`larp-gpu`) : ni draw, ni dispatch indirect, ni les propriétaires des vues (emplacement du titre, vue mise en scène gardée, `FrameSet`, emplacement de liste, emplacement recyclé de A à B puis à nul). Il faudrait l'hôte de la couche dans un test.
- Le test WARP demandé qui exécute le même shader en direct puis par un tampon d'arguments écrit par la carte, capture comprise, n'existe pas : le test WARP écrit rejoue un paquet synthétique marqué indirect.
- Les draws indirects, les mesh shaders, les rectangles, les masques de quad et le multiéchantillonnage sont refusés, pas capturés.
- Les profondeurs à deux plans sont décrites par le format et le rejeu, jamais copiées.
- La surcharge du build `diag` sans DRED n'est pas mesurée : DRED en est la première cause d'après l'analyse, pas la seule (pression mémoire, compteurs).
