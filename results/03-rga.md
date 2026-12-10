# 03 — Contrôles statiques RGA

## Reprise avec signatures explicites

Après les échecs initiaux, la procédure documentée de préparation des signatures racine a généré 94 signatures. Les neuf stratégies ont ensuite donné 80 listages chacune avec Shader Model 6.6. Le détail inclut les refus, les comparaisons par programme et les comptes de registres. Les mesures de vitesse restent à faire en jeu. [Rapport de reprise](03-rga/report.md) · [Données agrégées](03-rga/report.json)

## Exécution initiale

Code mesuré `353754517d06642ffbb4cc85fecae83f9f8b9f8e`. RGA 2.15 avec le compilateur DX12 AMD 8.18.10.0500 du pilote actif 32.0.21045.29003, cible `gfx1031`, quatre travaux par stratégie. La sélection reprend les 102 programmes chauds de CardTimes en campagne 17. Les 102 conteneurs et leurs 102 DXIL de référence étaient disponibles. Ce compte rendu couvre les commandes initiales de l’étape 3. [Protocole de l’étape 3](https://github.com/Ophi0n/VIper/blob/c6a17d88d2a3de269bc75e85fe1911244e3dc8f7/docs/viper/18-campagne-nuit.md#L391-L419)

## Traduction

`viper-lab translate` a produit 102 DXIL dans chacune des neuf stratégies, soit 918 traductions et zéro échec. La comparaison au dump reprend la sortie du traducteur. La comparaison à `base` recoupe les mêmes programmes par SHA-256, stratégie par stratégie.

| Stratégie | Traduits | Échecs | Instructions DXIL | Octets DXIL | Identiques au dump | Différents du dump | Différents de `base` | ISA obtenu / entrées RGA |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `base` | 102 | 0 | 738 105 | 7 046 101 | 22 | 80 | 0 | 0 / 102 |
| `synth-bfe` | 102 | 0 | 737 533 | 7 057 825 | 14 | 88 | 66 | 0 / 102 |
| `synth-bfm` | 102 | 0 | 738 089 | 7 046 337 | 22 | 80 | 4 | 0 / 102 |
| `synth-mad24` | 102 | 0 | 734 386 | 7 047 069 | 14 | 88 | 37 | 0 / 102 |
| `synth-med3` | 102 | 0 | 737 537 | 7 047 609 | 22 | 80 | 12 | 0 / 102 |
| `synth-mul24` | 102 | 0 | 737 990 | 7 046 089 | 22 | 80 | 7 | 0 / 102 |
| `synth-all` | 102 | 0 | 733 109 | 7 057 777 | 14 | 88 | 67 | 0 / 102 |
| `fma-exact` | 102 | 0 | 1 504 471 | 10 349 065 | 4 | 98 | 97 | 0 / 102 |
| `legacy-fma-fused` | 102 | 0 | 742 466 | 7 070 057 | 20 | 82 | 54 | 0 / 102 |

### Modèle d’hôte

Le JSON de traduction confirme le modèle AMD RDNA2 avec `LAB_NATIVE_MIN_MAX=1`, `LAB_NATIVE_HALF=0`, `LAB_NATIVE_HALF_OPS=0`, wave maximale 64, et limites de vues 999 999 et 606 782. Ces valeurs concordent avec les observations disponibles de la chauffe 17. Le contrôle 5b de la campagne 16 n’a pas tourné. La procédure demande ce contrôle pour attribuer les écarts aux seules corrections du traducteur. Le constat mesuré est donc **22 conversions `base` identiques et 80 différentes** par rapport au dump de la campagne 17, issu d’un autre commit. L’ampleur exacte de l’effet des corrections par défaut reste indéterminée faute de validation préalable du modèle. [Modèle d’hôte](https://github.com/Ophi0n/VIper/blob/353754517d06642ffbb4cc85fecae83f9f8b9f8e/apps/viper-lab/README.md#the-host-model) · [Contrôle 16.5b](https://github.com/Ophi0n/VIper/blob/353754517d06642ffbb4cc85fecae83f9f8b9f8e/docs/viper/16-campagne-laboratoire.md#L454-L458) · [État de la campagne 16](https://github.com/Ophi0n/VIper/blob/c6a17d88d2a3de269bc75e85fe1911244e3dc8f7/docs/viper/18-campagne-nuit.md#L11-L15)

## Backend RGA

Les neuf appels `viper-lab backend rga <stratégie> --rga <RGA> --amdxc <compilateur-du-pilote> --jobs 4` ont écrit chacun un bilan d’erreurs local. RGA a été invoqué pour 94 programmes par stratégie, soit 846 invocations. L’adaptateur de commande de VIper ne prévoit pas d’option pour les huit blobs mesh de chaque stratégie. Aucun des 918 résultats n’a fourni d’ISA exploitable. [Sélection des étages et commande](https://github.com/Ophi0n/VIper/blob/353754517d06642ffbb4cc85fecae83f9f8b9f8e/apps/viper-lab/src/rga.rs#L81-L120) · [Comptage des résultats](https://github.com/Ophi0n/VIper/blob/353754517d06642ffbb4cc85fecae83f9f8b9f8e/apps/viper-lab/src/rga.rs#L177-L226)

| Étage et cause observée | `base` et sept autres stratégies | `synth-bfm` | Total sur neuf stratégies |
| --- | ---: | ---: | ---: |
| Compute, compilation HLSL de la signature racine refusée avec X4612 | 24 | 24 | 216 |
| Pixel, modèle de shader de l’étage vertex auxiliaire non généré | 70 | 69 | 629 |
| Pixel, exception du processus RGA `0xc0000005` | 0 | 1 | 1 |
| Mesh, option de blob absente de l’adaptateur de commande | 8 | 8 | 72 |
| **Sans listage** | **102** | **102** | **918** |

- **Compute.** Aucune signature racine binaire n’a été fournie aux commandes initiales. Le journal de chaque invocation indique que la réflexion a généré la signature, puis que sa compilation depuis une définition HLSL a rejeté le flag `CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED` avec X4612. Le code de sortie était 0. Le flag appartient à l’indexation directe du tas en Shader Model 6.6. [Signatures explicites et réflexion dans VIper](https://github.com/Ophi0n/VIper/blob/353754517d06642ffbb4cc85fecae83f9f8b9f8e/apps/viper-lab/README.md#L52-L79) · [Spécification DirectX](https://microsoft.github.io/DirectX-Specs/d3d/HLSL_SM_6_6_DynamicResources.html#root-signature-changes)
- **Pixel.** Dans 629 cas, la compilation hors ligne s’arrête au choix du modèle de shader pour le vertex auxiliaire, après la génération par réflexion de ce vertex et de l’état du pipeline. Le code de sortie était 0 et le message final générique. Pour `74d016634e50b80e.pixel` sous `synth-bfm`, le processus a quitté avec `0xc0000005`. Le DXIL de ce programme est identique à celui de `base` par SHA-256, ce qui empêche d’attribuer cette exception à un changement de ses octets par BFM. [Traitement des sorties et du vertex auxiliaire](https://github.com/Ophi0n/VIper/blob/353754517d06642ffbb4cc85fecae83f9f8b9f8e/apps/viper-lab/src/rga.rs#L121-L174)

## Rapport combiné et portée du résultat

La commande du protocole qui donne les neuf dossiers de stratégie à `viper-lab report` a quitté sur `dxil.json is in two of the folders given: a report is of one run`. Le lecteur exige un fichier d’entrée au plus par type, au total sur tous les dossiers. Il fusionne les volets console, DXIL et ISA d’une même exécution. La comparaison prévue par cet outil prend un rapport de référence distinct. Aucun rapport combiné n’a été produit par cette commande. [Contrôle des entrées](https://github.com/Ophi0n/VIper/blob/353754517d06642ffbb4cc85fecae83f9f8b9f8e/apps/viper-lab/src/report.rs#L728-L754) · [Comparaison à une référence](https://github.com/Ophi0n/VIper/blob/353754517d06642ffbb4cc85fecae83f9f8b9f8e/apps/viper-lab/src/report.rs#L772-L783)

Les variations du DXIL établissent que les stratégies ont modifié la traduction de certains programmes. L’absence de listage laisse indéterminés les écarts d’ISA, de VALU, de SALU, de VGPR, de SGPR, de scratch et de waves sur le pilote. Ces essais donnent des comptes statiques de DXIL et des erreurs d’outillage, sans mesure de vitesse.
