# Du premier shader en jeu au verdict Autolab

La campagne 17 a raté les dispatchs indirects éligibles et a refusé la
résolution des vues temporaires. La campagne 18 compte les dispatchs directs
et indirects. Elle a refusé 23 038 plans sur la provenance des textures et
11 307 sur des accès à la mémoire du titre que le format ne représente pas.
Les deux campagnes ont écrit zéro paquet. La branche de travail prolonge
leur diagnostic. Les mesures restent rattachées à leurs commits épinglés.

[Diagnostic de la campagne 17](https://github.com/Ophi0n/VIper/blob/results/2026-12-10-rx6700xt-autolab/results/analyse-echec-capture.md) ·
[Résultats de la campagne 18](https://github.com/Ophi0n/VIper/blob/results/2026-12-10-rx6700xt-night/results/08-capture.md) ·
[Premier correctif des textures](capture-textures-c18.md)

## Revue des chemins voisins

| Constat | Preuve et réponse |
|---|---|
| Vues du registre | Une vue vivante peut n'avoir aucun objet du titre. Le descripteur garde désormais le propriétaire du registre. Seules les vues stables, aux états connus et chargées en entier, peuvent entrer dans le plan. |
| Vues d'objets et jumeaux | La note conservait l'adresse d'un objet du titre que le jeu peut libérer avant la ressource D3D12. La provenance est désormais le propriétaire exact choisi à la création de la vue. Une référence faible expirée, une identité différente ou un slot modifiable donnent un refus. Le jumeau exige encore que sa mise en état soit établie avant une copie. |
| Mips, tranches et plans | Le chemin titre établit certaines transitions seulement pour le premier sous-objet. Une copie complète exige des états compatibles pour tous les sous-objets. Les textures nécessitant un changement d'état que le captureur ne sait pas couvrir restent refusées. Pour le registre, des chargements partiels peuvent être licites pour le jeu. Le captureur exige actuellement un chargement complet. |
| Durée de vie des copies | Les empreintes des textures sont vérifiées avant d'émettre les copies. La liste garde les objets et le tampon jusqu'à sa remise en service. Les références du registre des slots temporaires peuvent encore survivre à leur retraite. Reproduire la retraite et la réutilisation d'un slot avant de changer ce registre. |
| Dispatchs | Le format couvre un direct et un indirect simple. Un direct découpé par le runtime n'a pas cette sémantique. Un indirect à zéro groupe doit rendre son quota de capture au premier appel qui exécute du travail. |
| Draws et mesh | Les quatre cibles pixel dites « jamais exécutées » apparaissent dans 41 relevés GPU de la même passe, chacune toujours avec un étage mesh. Les hooks manquaient ces commandes. Les appels mesh sont désormais signalés avec un refus explicite. Le format actuel représente des draws vertex/pixel. Un pipeline comptant plusieurs étages surveillés demande une autre règle d'attribution avant de cibler les deux à la fois. |
| Intégrité et rejeu | Un acquittement du producteur suit l'écriture du manifeste. `Package::open` vérifie ensuite le schéma, les longueurs et les empreintes des blobs avant le GPU. Autolab exige au moins une sortie attendue avant de qualifier une variante. |

[Notes, plan et écrivain](../../../crates/larp-gpu/src/passrec/package.rs) ·
[Création des descripteurs](../../../crates/larp-gpu/src/descriptor/host.rs) ·
[Commandes directes et indirectes](../../../crates/larp-gpu/src/draw.rs) ·
[Vérifications du lecteur](../../../crates/viper-capture/src/package.rs)

## Prochaine expérience

La première cible est `39f0e9aeb156a61c`, dispatch direct qui a atteint le
plan 3 840 fois et a toujours rencontré le refus de texture. Cette fréquence
rend une fenêtre courte suffisante pour vérifier si le motif a changé. Elle
ne prouve pas que le plan complet est déjà exprimable.

1. Utiliser le build release avec capture dans un paquet de test à part.
   Réutiliser le cache chaud de la campagne 18, copier uniquement les
   fichiers du lanceur et les données de laboratoire. Vérifier le commit
   et l'empreinte du binaire avant l'essai. Les archives et journaux bruts
   restent locaux.
2. S'arrêter au premier paquet acquitté, au premier refus durable prévu
   par le test, à la perte du périphérique ou après 30 secondes en jeu.
   Une échéance de démarrage empêche d'attendre indéfiniment le monde.
   Un paquet valide de cette cible peut déjà apparaître durant le chargement.
3. Vérifier le paquet avec le lecteur de production. Rejouer la référence
   seule sur la RX 6700 XT. Réussite si le paquet a au moins une sortie et
   si deux exécutions donnent les empreintes attendues. Arrêt si les
   sorties divergent, si le GPU décroche ou si l'attente de sa clôture expire.
4. Seulement après le résultat de référence, demander à Autolab des
   variantes fidèles. Garder les verdicts de sortie, le bruit A/A et les
   résultats de mesure avant de déclarer un gain. Un retrait du GPU doit
   interrompre la série avant toute autre variante.

[Banc et contrôle de capture](../../../scripts/bench/README.md) ·
[Rejeu et règle de sélection](../lab/autolab.md)

## Vérification hors jeu

Au commit `a4b7b60`, le test synthétique passe par la résolution de la vue,
le plan, les copies autour de l'exécution, l'écrivain de production et le
lecteur qui revalide les blobs. Il réussit sur WARP et sur RX 6700 XT en
direct et en indirect. Le rejeu CLI sur la RX 6700 XT, pilote
32.0.21045.29003, donne `base: ok` aux deux paquets synthétiques produits
avec DXC du Windows SDK 10.0.26100.0. Le test Autolab avec le vrai
`viper-probe` sur WARP confronte trois variantes à la référence et les
accepte sur les sorties. Le bruit A/A de ce test n'autorise aucun gagnant.

La première validation du shader du jeu restera une mesure distincte.
La RX 6700 XT a tenu 29,95 ms de file graphique occupée
dans la seule passe CardTimes admise, pour une image complète de 39,60 ms.
Le budget d'une image à 60 FPS est de 16,67 ms. Ces chiffres motivent de
chercher des gains de travail GPU en même temps que les attentes CPU/GPU.
Le rejeu hors jeu isolera d'abord les gains par programme. Le seuil en jeu
reste à mesurer sur un échantillon adapté.

## Premier essai de prise en main

Le build `a4b7b60` a repris les 19 048 programmes du manifeste de
traduction. Le relevé à 20 000 lectures du cache signale zéro défaut.
Le jeu a rendu la main au menu après 455,9 s depuis le lancement. Le
compteur interne de préparation indique 97 307 pipelines et 420,5 s.
L'ancienne échéance de 480 s ne laissait que 24,1 s pour charger la
sauvegarde. Le banc a fermé le jeu au menu, avant le premier appel de la
cible. Il n'y a donc eu aucune tentative de paquet dans cet essai.

La limite de préparation, le délai de chargement depuis le menu et la
fenêtre en jeu sont désormais distincts. Le test conserve le premier
paquet confirmé même s'il est écrit durant le chargement. La durée
chronométrée en jeu reste de 30 secondes au maximum.

## Essai qui a atteint la cible

Avec le même binaire `a4b7b60`, le menu est devenu interactif après 187,2 s
et le premier relevé en jeu est arrivé 41,8 s plus tard. Le journal signale
20 000 lectures de shaders en cache, zéro défaut, et aucun retrait du GPU.

Le shader `39f0e9aeb156a61c` a été exécuté 496 fois sur 495 images dans
le dernier bilan. Les 496 plans ont atteint la vérification du propriétaire
réel du descripteur. Le captureur a refusé la même catégorie sur deux slots
stables, 152 fois sur le premier et 344 fois sur le second. Il s'agit
des mip handles que le premier correctif tenait hors de son domaine.
Le journal distingue ce cas des erreurs de recherche de copie hôte de la
campagne 18. Ce premier message ne distinguait pas encore les deux types
de handles. Zéro paquet a été écrit.

Les quatre premiers avertissements sont tombés pendant le chargement,
avant le premier relevé en jeu. Le superviseur accepte désormais un
refus explicitement configuré dès la fin de la préparation du menu.
Le test hors jeu sur le journal archivé retrouve le premier refus.

## Prise en charge des mip handles

Le drainage enregistre la couverture par sous-ressource après avoir soumis
la liste. Une copie propage la preuve du mip source vers le mip
destination. Un mip source sans preuve laisse le mip destination
incomplet. La couverture partielle survit aux drainages successifs. Le
plan reste fermé jusqu'à la fin GPU de la soumission qui complète la
texture. Une vue qui pointe vers une ressource partiellement initialisée
peut demeurer licite pour le jeu. La capture actuelle exige la texture
entière afin de garantir les octets écrits dans le paquet.

Un handle chargé peut partager sa ressource D3D12 avec un objet du titre.
La capture n'accepte ce cas que sur une seule file graphique directe et
seulement lorsque l'identité COM ne figure dans aucun état temporaire de
la liste. Les autres listes rétablissent l'état de repos à leur clôture.
Le mode de capture peut utiliser `LARP_ONE_QUEUE=1` dans le processus
d'essai isolé. Ce réglage change l'ordonnancement GPU. Il convient à une
vérification de fidélité du paquet. Une mesure de performance en jeu
devra avoir ses propres conditions de référence.

Le test de streaming charge un mip dans une texture source, charge un mip
dans la texture de destination lors d'une autre soumission, puis copie le
mip source dans le mip restant. Le plan refuse la destination jusqu'à
la fin de cette troisième soumission. Le producteur écrit ensuite les
octets attendus sur WARP et sur la RX 6700 XT. Le rejeu CLI sur la RX donne
`base: ok` pour ce paquet synthétique. Un autre test WARP change l'état
de la même ressource par un second objet. La garde de capture la rejette
alors et la recopie correctement après rétablissement de son état.

La capture en jeu avec ce correctif reste à vérifier.
