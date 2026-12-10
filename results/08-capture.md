# 08b — Capture des programmes chauds

Capture sur le paquet chaud avec le binaire release et la feature capture. Les marqueurs courts de retrait du GPU font partie du profil release utilisé pendant les mesures.

Classement des cibles. Campagne 18, passes instrumentées admises. La borne basse rapporte le coût à tous les relevés.

| Programme ciblé | Relevés | Coût minimal (ms/image) | Coût maximal (ms/image) |
| --- | ---: | ---: | ---: |
| 90f66a7ce8cd6085.compute | 37 / 39 | 0,926 | 0,934 |
| 39f0e9aeb156a61c.compute | 39 / 39 | 0,476 | 0,476 |
| df3aef23e6df0b24.compute | 22 / 39 | 0,388 | 0,457 |
| 6d7fe7745ab9c6d8.compute | 39 / 39 | 0,355 | 0,355 |
| a53a7977fe762268.compute | 39 / 39 | 0,285 | 0,285 |
| 43e24028d4a1faef.pixel | 39 / 39 | 0,323 | 0,323 |
| 7c649c422f6208e4.pixel | 39 / 39 | 0,307 | 0,307 |
| 64ea0f3428db6a24.pixel | 34 / 39 | 0,295 | 0,309 |
| 43fc2af1f70920f1.pixel | 34 / 39 | 0,281 | 0,292 |
| d9fcb8a4425fc59b.pixel | 36 / 39 | 0,273 | 0,280 |

## Validation de la passe

| Indicateur | Valeur |
| --- | --- |
| État de fin | window elapsed |
| Fenêtre chronométrée | 180 s |
| SHA-256 du binaire de capture | conforme à l'artefact épinglé |
| Restauration du binaire release | SHA-256 vérifié |
| Instrumentation temps GPU | active dans le journal |
| Cibles transmises au lanceur | conformes au tableau |
| Libération des entrées au menu | observée |
| Relevés avec compilation dans la fenêtre | 0 sur 35 |
| Pire nombre de pipelines en cours dans la fenêtre | 0 |
| Avertissement de DRED enrichi | absent |
| Lignes de retrait du GPU | 0 |
| Espace libre sur D avant la capture (Gio) | 18,73 |
| Taille écrite sous le dossier de capture (Mio) | 0,00 |
| Manifestes présents | 0 |
| Manifestes illisibles ou à format inattendu | 0 |

Clé du cache

- shader cache: keyed by the outputs the translation manifest names for its programs, any other program by the translator's sources: a change to its code translates again only where it changes what is made programs=19048

- shader cache: served from the cache so far hits=20000 misses=0 verified_misses=0

## Bilan périodique de la capture

Dernier bilan à 17317 images présentées. Les compteurs de capture incluent la session depuis son démarrage.

- 90f66a7ce8cd6085 in 3840 frames, 0 dispatched directly, 3840 indirectly, 0 drawn, 0 of them dropped before the hook; 3840 plans entered, 0 packages started, 0 written, 0 lost, 0 pending; not made: 3703 x slot 737877: a texture that is not its title resource's host copy, 137 x slot 738347: a texture that is not its title resource's host copy
- 39f0e9aeb156a61c in 3840 frames, 3840 dispatched directly, 0 indirectly, 0 drawn, 0 of them dropped before the hook; 3840 plans entered, 0 packages started, 0 written, 0 lost, 0 pending; not made: 137 x slot 737933: a texture that is not its title resource's host copy, 3703 x slot 742618: a texture that is not its title resource's host copy
- df3aef23e6df0b24 in 3840 frames, 0 dispatched directly, 3840 indirectly, 0 drawn, 0 of them dropped before the hook; 3840 plans entered, 0 packages started, 0 written, 0 lost, 0 pending; not made: 3703 x slot 737877: a texture that is not its title resource's host copy, 137 x slot 738347: a texture that is not its title resource's host copy
- 6d7fe7745ab9c6d8 in 3840 frames, 0 dispatched directly, 11345 indirectly, 0 drawn, 0 of them dropped before the hook; 11307 plans entered, 0 packages started, 0 written, 0 lost, 0 pending; not made: 11307 x it reads title memory by address or traces structures
- a53a7977fe762268 in 3840 frames, 0 dispatched directly, 7678 indirectly, 0 drawn, 0 of them dropped before the hook; 7678 plans entered, 0 packages started, 0 written, 0 lost, 0 pending; not made: 273 x slot 738086: a texture that is not its title resource's host copy, 7405 x slot 739269: a texture that is not its title resource's host copy
- 43e24028d4a1faef never dispatched nor drawn
- 7c649c422f6208e4 in 3840 frames, 0 dispatched directly, 0 indirectly, 3840 drawn, 0 of them dropped before the hook; 3840 plans entered, 0 packages started, 0 written, 0 lost, 0 pending; not made: 137 x slot 738328: a texture that is not its title resource's host copy, 3703 x slot 745202: a texture that is not its title resource's host copy
- 64ea0f3428db6a24 never dispatched nor drawn
- 43fc2af1f70920f1 never dispatched nor drawn
- d9fcb8a4425fc59b never dispatched nor drawn

## Changements d'issue par image

- Programme 90f66a7ce8cd6085, première image 0. neither dispatched nor drawn
- Programme 39f0e9aeb156a61c, première image 0. neither dispatched nor drawn
- Programme df3aef23e6df0b24, première image 0. neither dispatched nor drawn
- Programme 6d7fe7745ab9c6d8, première image 0. neither dispatched nor drawn
- Programme a53a7977fe762268, première image 0. neither dispatched nor drawn
- Programme 43e24028d4a1faef, première image 0. neither dispatched nor drawn
- Programme 7c649c422f6208e4, première image 0. neither dispatched nor drawn
- Programme 64ea0f3428db6a24, première image 0. neither dispatched nor drawn
- Programme 43fc2af1f70920f1, première image 0. neither dispatched nor drawn
- Programme d9fcb8a4425fc59b, première image 0. neither dispatched nor drawn
- Programme 90f66a7ce8cd6085, première image 13369. 90f66a7ce8cd6085 dispatched indirectly, not packaged, slot 738347: a texture that is not its title resource's host copy
- Programme 39f0e9aeb156a61c, première image 13369. 39f0e9aeb156a61c dispatched directly, not packaged, slot 737933: a texture that is not its title resource's host copy
- Programme df3aef23e6df0b24, première image 13369. df3aef23e6df0b24 dispatched indirectly, not packaged, slot 738347: a texture that is not its title resource's host copy
- Programme 6d7fe7745ab9c6d8, première image 13369. 6d7fe7745ab9c6d8 dispatched indirectly, not packaged, it reads title memory by address or traces structures
- Programme a53a7977fe762268, première image 13369. a53a7977fe762268 dispatched indirectly, not packaged, slot 738086: a texture that is not its title resource's host copy
- Programme 7c649c422f6208e4, première image 13369. 7c649c422f6208e4 drawn, not packaged, slot 738328: a texture that is not its title resource's host copy
- Programme 90f66a7ce8cd6085, première image 13614. 90f66a7ce8cd6085 dispatched indirectly, not packaged, slot 737877: a texture that is not its title resource's host copy
- Programme 39f0e9aeb156a61c, première image 13614. 39f0e9aeb156a61c dispatched directly, not packaged, slot 742618: a texture that is not its title resource's host copy
- Programme df3aef23e6df0b24, première image 13614. df3aef23e6df0b24 dispatched indirectly, not packaged, slot 737877: a texture that is not its title resource's host copy
- Programme a53a7977fe762268, première image 13614. a53a7977fe762268 dispatched indirectly, not packaged, slot 739269: a texture that is not its title resource's host copy
- Programme 7c649c422f6208e4, première image 13614. 7c649c422f6208e4 drawn, not packaged, slot 745202: a texture that is not its title resource's host copy

## Écritures et refus

- Programme 6d7fe7745ab9c6d8, 4 occurrence(s). dispatch package: not written, it reads title memory by address or traces structures
- Programme 39f0e9aeb156a61c, 4 occurrence(s). dispatch package: not written, slot 737933: a texture that is not its title resource's host copy
- Programme a53a7977fe762268, 4 occurrence(s). dispatch package: not written, slot 738086: a texture that is not its title resource's host copy
- Programme 90f66a7ce8cd6085, 4 occurrence(s). dispatch package: not written, slot 738347: a texture that is not its title resource's host copy
- Programme df3aef23e6df0b24, 4 occurrence(s). dispatch package: not written, slot 738347: a texture that is not its title resource's host copy
- Programme 7c649c422f6208e4, 4 occurrence(s). dispatch package: not written, slot 738328: a texture that is not its title resource's host copy

## Schémas des paquets

Aucun manifeste reconnu.

La validation des empreintes et le verdict du rejeu relèvent de l'étape 8c.

## Temps GPU de la capture

| Médiane | Passe capture | Passes B de la campagne 18 |
| --- | ---: | ---: |
| FPS | 21,80 | 25,30 |
| ms/image | 45,900 | 39,600 |

La différence entre ces séances donne une indication du coût de capture. Cette comparaison ne constitue pas un A/B apparié.

| Programme ciblé | Relevés | Coût minimal (ms/image) | Coût maximal (ms/image) |
| --- | ---: | ---: | ---: |
| 90f66a7ce8cd6085.compute | 39 / 39 | 0,000 | 0,000 |
| 39f0e9aeb156a61c.compute | 39 / 39 | 0,489 | 0,489 |
| df3aef23e6df0b24.compute | 39 / 39 | 0,000 | 0,000 |
| 6d7fe7745ab9c6d8.compute | 39 / 39 | 0,381 | 0,381 |
| a53a7977fe762268.compute | 39 / 39 | 0,328 | 0,328 |
| 43e24028d4a1faef.pixel | 39 / 39 | 0,337 | 0,337 |
| 7c649c422f6208e4.pixel | 39 / 39 | 0,309 | 0,309 |
| 64ea0f3428db6a24.pixel | 39 / 39 | 0,396 | 0,396 |
| 43fc2af1f70920f1.pixel | 39 / 39 | 0,283 | 0,283 |
| d9fcb8a4425fc59b.pixel | 39 / 39 | 0,327 | 0,327 |

Les étapes de rejeu attendent un premier paquet capturé.

## Lecture des refus

Le dernier bilan compte **26 703 dispatchs indirects**, **3 840 dispatchs directs** et **3 840 draws** associés aux cibles. Sur **34 345 plans entrés**, **23 038** ont été refusés parce que la texture du descripteur différait de la copie hôte attendue, et **11 307** parce que le programme utilise la mémoire du titre par adresse ou trace des structures. Le reste des appels indirects est compté comme appelé sans plan entré. Aucun paquet n’a commencé l’étape de copie.

Le chemin indirect de VIper 18 compte les appels et entre dans la préparation du paquet. Pour les cinq cibles en erreur de texture, la ressource vivante a déjà été trouvée au premier contrôle des propriétaires du descripteur. Le refus vient du second contrôle de `view_of`, qui exige qu’une texture résolue soit exactement celle que renvoie `host_texture` pour la ressource du titre. Le journal ne permet pas de trancher entre une association de texture absente et une copie de texture différente. Le chemin des textures placées constitue un cas à vérifier, car il enregistre une texture hôte avec un identifiant de ressource du titre égal à zéro. [Contrôles du descripteur](https://github.com/Ophi0n/VIper/blob/353754517d06642ffbb4cc85fecae83f9f8b9f8e/crates/larp-gpu/src/passrec/package.rs#L238-L300) · [Textures placées](https://github.com/Ophi0n/VIper/blob/353754517d06642ffbb4cc85fecae83f9f8b9f8e/crates/larp-gpu/src/descriptor/host.rs#L3555-L3582)

CardTimes a mesuré un coût non nul pour les quatre programmes de pixels que le captureur a classés « never dispatched nor drawn », dans chacun des 39 relevés gardés. Le compteur de capture ne permet donc pas de déduire qu’ils étaient absents du rendu. Il faut vérifier la couverture des chemins de draw et l’attribution de l’étage dans le captureur. CardTimes agrège les temps par dernier étage du pipeline. Le captureur utilise le premier étage surveillé qu’il trouve sur les appels qui passent par son hook. La différence de couverture exacte reste à déterminer. [Agrégation CardTimes](https://github.com/Ophi0n/VIper/blob/353754517d06642ffbb4cc85fecae83f9f8b9f8e/crates/larp-gpu/src/cardzones.rs#L828-L860) · [Sélection de l’étage capturé](https://github.com/Ophi0n/VIper/blob/353754517d06642ffbb4cc85fecae83f9f8b9f8e/crates/larp-gpu/src/passrec/package.rs#L807-L836)
