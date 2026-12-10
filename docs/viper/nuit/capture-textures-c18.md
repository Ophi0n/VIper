# Campagne 18 · Refus des textures du registre

## Ce que la capture a enregistré

Pendant les 180 secondes de la passe de capture, la file de compilation est
restée vide dans les 35 relevés, 19 048 programmes ont été repris du cache et
aucune perte du périphérique D3D12 n'a été signalée. Le journal dénombre 34 345
plans refusés. Aucun plan n'a atteint l'enregistrement des copies du paquet.

| Premier motif de refus | Plans |
|---|---:|
| La texture de la vue diffère de la copie hôte recherchée | 23 038 |
| Lecture de mémoire ou de structures du titre | 11 307 |
| Paquets commencés | 0 |

Le total couvre 26 703 dispatchs indirects, 3 840 dispatchs directs et 3 840 draws.
Les trois types d'appels passent par le même plan de ressources. Les dispatchs
indirects ne suffisent donc pas à expliquer les refus de texture.

Les huit emplacements distincts nommés par le premier motif se trouvent dans
la plage des vues préparées par le lanceur, à partir de 737 855. Le premier
échec termine le plan. Les fréquences du journal comptent des refus par
appel et couvrent seulement la première vue bloquante de chacun. Elles
n'identifient pas le producteur de chaque vue.

## Deux chemins qui produisent le refus

1. [La création d'une vue du registre](../../../crates/larp-gpu/src/descriptor/host.rs)
   garde l'objet D3D12 exact et écrit une SRV. Au commit de campagne
   `35375451`, `make_event_found` passait `title = 0` à `note_srv`. Le
   plan de capture retrouve bien l'objet D3D12 vivant dans les références du
   slot, puis appelle `host_texture` sur cet identifiant nul. La vérification
   de la copie hôte échoue pour toute vue créée de cette façon.
2. Le chemin `View::Unordered` du même fichier peut créer une UAV qui désigne
   le jumeau du plan de profondeur. La fonction
   [`passrec::host_texture`](../../../crates/larp-gpu/src/passrec.rs) choisit
   le jumeau couleur pour une UAV de profondeur. Même avec un identifiant
   valide, l'identité de la ressource diverge dans ce cas. Le journal de la
   campagne ne permet pas de confirmer si ce chemin a produit l'un des huit
   slots.

La garde sur les lectures de mémoire et de structures du titre reste
indépendante. Le paquet doit pouvoir représenter les données réellement lues.

## Correctif du premier chemin

[`package::note_event_srv`](../../../crates/larp-gpu/src/passrec/package.rs)
lie la vue à son propriétaire exact sous forme de référence faible. Le plan
compare à nouveau l'identité COM, exige un slot stable du lanceur et conserve
le propriétaire pour la durée de la copie. Il refuse les vues d'un slot
modifiable du titre, les mip handles chargés qui peuvent avoir des alias, et
les formats à plusieurs plans.

[`Hosted`](../../../crates/larp-gpu/src/texevents.rs) donne aux textures
ordinaires du registre les drapeaux shader-read et `COPY_SOURCE` ensemble
quand une capture de paquets est demandée. Les fermetures de listes et les
attentes existantes ordonnent les écritures du
[`texture_drain`](../../../crates/larp-gpu/src/host.rs) avant les lectures.
Le captureur attend qu'un chargement enregistré ait couvert tous les
sous-objets et que sa soumission ait terminé. Le drapeau de disponibilité du
registre seul ne garantit pas ces propriétés. Une allocation, un chargement
partiel ou un drainage sans octets ne suffisent pas.

Le plan valide les états et empreintes de toutes les textures avant d'écrire
une commande de copie. La liste garde ensuite les références du paquet et
son tampon de lecture même si l'écriture du paquet est abandonnée. Ce point
évite qu'un refus tardif libère des ressources déjà référencées par les
commandes GPU. L'état combiné permet aux commandes du shader et de la
capture de lire la texture sans la faire changer d'état.
[États de lecture](https://learn.microsoft.com/en-us/windows/win32/direct3d12/using-resource-barriers-to-synchronize-resource-states-in-direct3d-12) ·
[Synchronisation des files](https://learn.microsoft.com/en-us/windows/win32/direct3d12/user-mode-heap-synchronization#multi-queue-resource-access)

## Vérification hors jeu

- 118 tests de `larp-gpu` avec `capture` et 29 tests de `viper-capture`
  réussissent. La compilation de `larp-gpu` sans `capture` réussit aussi.
- Le test de couverture refuse une série partielle ou dupliquée de mips
  et de tranches. Il distingue le cas des textures 3D.
- Sur WARP et sur la RX 6700 XT, le test D3D12 passe par le même utilitaire
  de copie que le captureur. Il vérifie tous les texels copiés sur deux
  mips, puis qu'un shader lit les deux mips avec le résultat attendu, sans
  transition intermédiaire.

## Les six passes de mesure

Une réanalyse sur les six fenêtres de 180 secondes, avec au moins 2 000
draws par image, conserve 205 relevés. B active CardTimes. Le changement de
temps d'image moyen de B par rapport à A est calculé dans chaque paire.

| Paire | Tous les relevés | Après retrait des trois relevés à un pipeline |
|---|---:|---:|
| 1 | −1,40 % | −1,40 % |
| 2 | +7,48 % | +6,99 % |
| 3 | +4,24 % | +4,68 % |
| Moyenne des trois écarts | +3,44 % | +3,42 % |

Ce calcul décrit les six passages et la sensibilité aux trois relevés. La
dispersion entre les paires et les variations du trajet empêchent d'isoler
le coût de CardTimes. Le comparatif strict de la campagne reste à une
paire. Avant une autre série complète, une passe pilote doit vérifier
qu'une paire comparable et le critère de validité annoncé sont réalisables.

## Points à confirmer

- La campagne épinglée et ses mesures restent intactes. Le lien individuel
  entre chacun des huit descripteurs du jeu et son producteur reste inconnu.
- L'écriture et le rejeu d'un paquet du jeu restent à vérifier.
- Si des divergences de provenance restent observées, journaliser le type
  de vue et la catégorie d'origine au refus, sans adresse GPU et sans
  chemin local. Pour les mip handles ou jumeaux, vérifier aussi les alias,
  les états et la durée de vie du propriétaire exact.
