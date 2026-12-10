# Corrections du traducteur

Branche `viper/verify-fixes`, partie de `viper/night` à `c59eab43`. Commits : `6e04bc50` (T5, modificateurs des déplacements), `a23ba2ea` (OMOD), `0e2904f4` (FMA exacte et lecture GFX10.3 fusionnée, derrière `LARP_FMA_FORM=exact` et `LARP_LEGACY_FMA=fused`), `c0302604` (le banc différentiel compare fusionnés les produits fusionnés sous la forme exacte), `1843825e` (le catalogue tient à part les verdicts d'une variante), `b8f6ca27` (formes de variantes décidées par parties), `bbe8716e` (test WARP), `035dfece` (constat N3 des interpréteurs), `38356402` (lemme TwoSum découpé), `20afedbd` (solveurs bornés, classes OMOD par MODE), `cfbe40d3` (verdicts régénérés), puis ce document. Suite de [validation-traductions.md](validation-traductions.md), qui laissait quatre traductions inexactes ou suspectes : les produits fusionnés (FMad, que la RX 6700 XT ne fusionne pas, constat L1), la lecture GFX10.3 des opcodes legacy (T3/C4), les modificateurs de `v_cndmask_b32` (T5) et OMOD (O1/O2). Ce document dit ce qui a été corrigé, comment, ce qui en est prouvé et ce qui reste à mesurer.

Tout ce qui suit est prouvé ou réfuté **dans un modèle** : la console est la table `vir` sous un MODE choisi, l'hôte un ensemble de libertés tirées de D3D12 et de DXIL. Une preuve ici ne garantit rien de la carte ni de la console ; elle dit que, si la console fait ce que la table dit et si l'hôte reste dans ses libertés, la traduction donne les mêmes bits. Rien n'a tourné sur la RX 6700 XT : ni le coût des formes nouvelles, ni la façon dont le pilote AMD traite leurs opérations f64 ne sont mesurés.

## 0. En bref

1. **FMA exacte** (`LARP_FMA_FORM=exact`, opt-in) : chaque produit fusionné de la console est calculé en f64 (produit exact, TwoSum, arrondi à l'impair émulé sur les bits) puis arrondi au plus proche en f32, ce qui donne l'arrondi unique de la console (Boldo et Melquiond, 53 ≥ 24 + 2). Le défaut reste `fmad`. Une instruction FMad devient 20 instructions DXIL, dont 8 opérations f64 ; `v_fma_f32` et `v_fmac_f32` font 14,5 % des instructions du titre.
2. **Preuve par parties** : la question entière reste `unknown` à 300 s. Découpée, chaque partie est prouvée dans le modèle sauf l'exactitude du TwoSum quand les exposants du produit et du troisième opérande sont à au plus 60 l'un de l'autre : z3 ne la décide pas (30 minutes, entière ou découpée par signe et par écart), elle repose sur le théorème de Knuth. Le banc différentiel (96 544 valeurs spéciales et « dures », dont des produits exactement sur un milieu f32, puis 2^26 triplets aléatoires, soit 268 435 456 valeurs) ne trouve aucun écart avec `f32::mul_add`.
3. **Lecture GFX10.3 fusionnée** (`LARP_LEGACY_FMA=fused`, opt-in) : VOP2 0x06, VOP3 0x106 et VOP3 0x140 traduits `(a ou b nul) ? +0 + c : fma(a, b, c)` avec la fma exacte. Le défaut `unfused` est inchangé octet pour octet. 22 823 instructions du titre.
4. **T5 corrigé par défaut** : `abs` et `neg` sur `v_cndmask_b32` et `v_mov_b32` (VOP3) deviennent des opérations de bits ; prouvé bit pour bit, NaN compris, sous les deux MODE.
5. **OMOD corrigé par défaut** (règle `guide`) : sous le MODE du titre, un résultat f32 est multiplié puis un zéro rendu +0, un résultat f16 n'est pas multiplié. `LARP_OMOD=always` rend l'ancien comportement. Prouvé sous le MODE du titre, réfuté dénormaux gardés, comme voulu (O1). Rejoués à travers la traduction, 16 des 39 vecteurs gfx1030 de rocjitsu que la traduction exécute sont en accord, contre 5 avec l'ancienne règle.
6. **Catalogue et fuzzer** : les verdicts d'une variante (champ `settings`) sont tenus à part de ceux de la traduction par défaut. Le portail `LARP_FMA_FORM=exact` passe 20 000 programmes sans constat ajouté ni désaccord. Les portails `LARP_LEGACY_FMA=fused` et `LARP_OMOD=always` sont rejetés, rien à tester : le générateur ne fait ni ces opcodes ni OMOD. `verdicts.json` régénéré : 476 formes, 349 prouvées (343 avant), 53 réfutées (54) ; sous le MODE du titre, 383 prouvées (347) et 9 réfutées (50).
7. **Rien n'a tourné sur la carte, en CI ni sur WARP** : le test WARP de la FMA exacte est écrit, pas exécuté. Autolab doit mesurer le coût de `fma-exact` (`autolab run --cost-of LARP_FMA_FORM=exact`, même quand la sortie diffère de la capture) et vérifier que le pilote AMD garde l'IEEE des opérations f64.

## 1. FMA exacte : `LARP_FMA_FORM=exact`

### 1.1 Défaut

La console arrondit `v_fma_f32` une fois : produit et somme fusionnés. La traduction par défaut émet `dx.op` FMad, que DXIL laisse fusionner ou non ; la RX 6700 XT ne fusionne pas (constat L1, sondes 3 et 34 citées par [preuves-smt.md](../lab/preuves-smt.md), section 7).

La validation par forme classait donc `v_fma_f32`, `v_fmac_f32` et `v_fma_mix_f32` en liberté de l'hôte, réfutées dès que FMad ne fusionne pas : a = 2, b = 3,4e38, c = -3,4e38 donne 3,4e38 sur la console et +inf sur l'hôte (le produit déborde avant la somme), et v1 = 0x007FFFFF, v2 = 0,5, v3 = 0x007FFFFF donne 0x00BFFFFE fusionné, 0x00BFFFFF arrondi deux fois ([validation-traductions.md](validation-traductions.md), section 5). DXIL n'a pas de fma f32 exacte : `dx.op` Fma n'existe qu'en double.

La forme exacte remplace chaque produit fusionné que `Lower::fmad` émet : `v_fma_f32`, `v_fmac_f32`, `v_fmaak`/`v_fmamk`, `v_div_fmas_f32`, `v_fma_mix_f32` et, par `fmad`, les fma f16 calculées en f32.

### 1.2 L'algorithme

`lower.rs` (`exact_fma`, `two_sum`) émet, pour a, b, c f32, modificateurs de source déjà appliqués :

1. **Passage en f64.** Trois `fpext`, exacts.
2. **Produit exact.** P = A × B en f64. Deux significandes de 24 bits donnent au plus 48 bits, sous les 53 du f64, et l'exposant du produit reste entre -298 et 256, loin des dénormaux f64 et du débordement. P vaut donc a·b sans arrondi.
3. **Somme et erreur (TwoSum de Knuth).** Six opérations f64 : s = P + C, y = s - P, x = s - y, ex = P - x, ey = C - y, e = ex + ey. s est la somme arrondie au plus proche en f64, e ce que cet arrondi a perdu : s + e = P + C exactement.
4. **Arrondi à l'impair, émulé sur les bits.** Si e est nul, s est exact et R = s. Sinon la valeur exacte est strictement entre s et son voisin f64 du côté de l'erreur, et son arrondi à l'impair est celui des deux dont le dernier bit est impair. En entiers de 64 bits : R = (bits(s) - [signe(s) ≠ signe(e)]) | 1. Si e a le signe de s, la valeur exacte est plus loin de zéro et `bits(s) | 1` est le bon voisin ; si e est de signe opposé, elle est plus près de zéro et l'on part de `bits(s) - 1`. Le test « e non nul » est `fcmp ueq e, 0.0` faux : un NaN ou un infini rend e NaN, que la comparaison non ordonnée écarte (R = s).
5. **Arrondi final.** `fptrunc` au plus proche pair vers f32.

Deux arrondis donnent ici le bon résultat parce que le premier est à l'impair. Boldo et Melquiond : arrondir à l'impair sur p bits puis au plus proche sur q bits donne l'arrondi au plus proche direct dès que p ≥ q + 2 ; ici 53 ≥ 24 + 2. Le résultat tient aussi pour un résultat f32 dénormal et au débordement. En termes simples, le dernier bit impair garde la trace « la valeur exacte n'était pas représentable », et le second arrondi ne peut plus prendre une valeur proche d'un milieu f32 pour le milieu lui-même.

**Le piège.** La recette courte, « forcer le dernier bit à 1 si l'erreur n'est pas nulle », sans regarder le signe de l'erreur, est fausse. C'est celle qu'esquissait le tableau de la section 7.1 de [validation-traductions.md](validation-traductions.md) (« bit de poids faible forcé à 1 si inexact »). Elle échoue quand s est pair et que l'erreur est de signe opposé : s tombe exactement sur un milieu entre deux f32, la valeur exacte est juste en dessous, et le bon arrondi f32 est celui du dessous. Forcer le bit donne le voisin f64 du dessus, au-delà du milieu, et `fptrunc` arrondit vers le haut. L'arrondi à l'impair de la valeur exacte est le voisin du dessous, `bits(s) - 1`, que la forme émise prend. Le contre-exemple a été trouvé par z3 pendant la mise au point d'un énoncé de la preuve.

**Dénormaux.** Les dénormaux f32 sont lus par `fpext` et écrits par `fptrunc` comme par les autres opérations f32 de l'hôte. C'est l'hypothèse de toute la traduction : l'hôte traite les dénormaux f32 comme le MODE de la console (MODE du titre 0xC0 : vidés). Aucun double intermédiaire n'est dénormal, donc le traitement des dénormaux f64 par l'hôte n'entre pas ; c'est prouvé pour les cas « loin » de la partie 3a ci-dessous ; pour les cas « près », c'est ce que dit l'argument (toutes les valeurs sont des multiples de 2^-298, donc nulles ou d'au moins 2^-298, bien au-dessus du plus petit double normal), non vérifié par z3.

### 1.3 Preuve

z3 5.5.0 sur le Mac, machine très chargée par d'autres agents pendant les mesures : les temps sont indicatifs.

**La question entière ne passe pas.** Module émis contre console, f32 symboliques : `unknown` à 300 s. Le test ignoré `the_whole_question` la repose et attend `unknown`. Le solveur doit identifier bit à bit deux multiplieurs, celui de la console (24 bits) et celui de l'hôte (53 bits).

**Preuve par parties** (`crates/larp-shader/vir/smt_fma.rs`) :

| Partie | Énoncé | Verdict | Temps |
|---|---|---|---|
| 1 | le module émis est la forme écrite `smt_fp::exact_fma` (et `fused_legacy_exact`) pour toute entrée, hôte qui garde et hôte qui vide | prouvé | 1,4 à 31,8 s par question (colonnes v8 à v11) |
| 2 | le produit de deux f32 finis est exact en f64 (arrondis vers zéro et vers +∞ égaux) et de la classe : zéro, ou au plus 48 bits significatifs et exposant dans [-298, 256) | prouvé | 0,4 à 1,5 s |
| 3a, cas « loin » | TwoSum exact pour P de cette classe et c f32 fini, écart d'exposants > 60 : S est le plus grand, E le plus petit, aucun double dénormal, E nul ou d'exposant ≥ -298, S nul (et E aussi) ou d'exposant dans [-298, 257] (ce que 3b demande) ; sans format large (`two_sum_is_exact_far_apart`, ignoré pour son temps) | prouvé | 52,6 s et 54,2 s sans les bornes ; 860 s et 1 017 s avec, machine à charge 100 à 270 |
| 3a, cas « près » | TwoSum exact, écart d'exposants ≤ 60, format de 128 bits (`two_sum_is_exact_near`, ignoré) | non décidé | `unknown` à 30 min |
| 3b | arrondi à l'impair puis au plus proche = un arrondi (S normal d'exposant dans [-298, 257], E nul ou normal ≥ 2^-298, S l'arrondi au plus proche de S + E exact) | prouvé | 20,3 à 37 s |
| 4 | entrées spéciales (une au moins NaN ou infinie) : forme écrite = fma de la console, MODE gardé et MODE du titre | prouvé | 1,4 à 1,9 s |
| 5 | garde legacy fusionnée, la fma étant la même valeur des deux côtés : = lecture GFX10.3 de la console (`smt_fp::fused_legacy`), deux MODE | prouvé | 12 à 28 ms |

**L'enchaînement.** Le pas qui relie les parties est définitionnel : la fma de la console est a·b + c arrondi une fois (définition IEEE 754, et sémantique de `fp.fma` du solveur). Par la partie 2, P = a·b ; la fma est donc P + c arrondi une fois. Par la partie 3a, s + e = P + c exactement ; par la partie 3b, l'arrondi à l'impair de s + e puis l'arrondi au plus proche donnent cet arrondi unique. La partie 1 dit que le module émis calcule la forme écrite, la partie 4 couvre les entrées non finies. Le maillon que z3 n'a pas fermé est 3a pour les cas « près ».

**Ce que z3 n'a pas décidé.**

| Question | Résultat |
|---|---|
| question entière, module contre console | `unknown` à 300 s (`the_whole_question`, ignoré) |
| 3a d'un bloc | `unknown` à 600 s et à 1 200 s |
| 3a dans un format large de 600 bits, découpée en 4 (ordre des grandeurs × écart d'exposants > 60 ou non) | `unknown` après 14 min |
| 3a, cas « près » (écart ≤ 60, format de 128 bits) | `unknown` à 1 800 s pour les deux ordres de grandeur ; redécoupé par signe (mêmes signes ou opposés) et par écart (0-1, 2-25, 26-60), sans réponse après 35 minutes pour l'écart 0-1 sous charge, les autres arrêtés (consigne de charge de la machine) |
| les six étapes du TwoSum chacune exacte (sans format large) | réfuté : `S - P` n'est pas exact quand le troisième opérande est le plus grand (contre-exemple de z3) ; seul le couple final (S, E) l'est, comme le dit le théorème |
| partie 3 d'un bloc, TwoSum et arrondi à l'impair ensemble | `unknown` à 1 200 s (`the_sum_rounded_to_odd_is_the_sum_rounded_once`, ignoré) |

**Ce qui couvre le trou.** Rien de ce qui suit n'est une preuve mécanique. D'abord les théorèmes cités : l'exactitude du TwoSum de Knuth et le résultat de Boldo et Melquiond ; ce qui manque est leur vérification dans ce modèle pour les cas « près », pas l'argument. Ensuite le banc différentiel : le module émis, exécuté par `dxil.rs` (f64 IEEE, dénormaux gardés), contre `f32::mul_add`, sur 96 544 valeurs et quatre colonnes (`v_fma`, `v_fmac`, `v_fma_legacy`, `v_fmac_legacy`), toutes égales. Les valeurs :

- tous les triplets des 24 valeurs spéciales du banc (13 824) ;
- (vérifié à part : parmi les triplets durs, 1,5 × (1 + 2^-23) − P × 2^-60 est arrondi faux par la somme double arrondie au plus proche puis en f32, 0x3fc00002 au lieu de 0x3fc00001 ; la forme exacte donne 0x3fc00001) ;
- des triplets « durs » : un produit exactement sur un milieu f32 (1,5 × (1 + 2^-23) et deux autres), mis à l'échelle de 2^-120 à 2^100, des deux signes, avec un troisième opérande minuscule (P × 2^-60, P × 2^-30, 2^-149, 0) des deux signes, soit la configuration du piège de 1.2 ;
- 9^3 × 8 triplets de bords (plus grand fini, plus petit normal, dénormaux, 1, 2, 0,5, ∞, NaN, signes) ;
- 4 096 triplets aléatoires.

Le test long, ignoré, tire 2^22 triplets aléatoires (`--release`) : 16 777 216 valeurs, toutes égales, en 10 s ; avec `LARP_FMA_RANDOM=67108864`, 2^26 triplets : 268 435 456 valeurs, toutes égales, en 90 s. Le banc garde les dénormaux ; le test WARP (1.6) compare aussi dénormaux vidés.

### 1.4 Coût

Mesuré par `vir::smt_fma::the_exact_form_costs`, `v_fma_f32` seul dans le programme du banc : 79 instructions DXIL avec FMad, 98 en forme exacte. Une instruction FMad est remplacée par 20 :

| Catégorie | Nombre | Détail |
|---|---:|---|
| Opérations f64 | 8 | 1 multiplication, 6 additions ou soustractions, 1 comparaison |
| Conversions | 7 | 3 `fpext`, 1 `fptrunc`, 3 `bitcast` f64↔i64 |
| Opérations i64 | 5 | `xor`, `lshr`, `sub`, `or`, `select` |
| **Total** | **20** | à la place d'un FMad |

Le module déclare alors les drapeaux de shader « doubles » et « int64 », posés seulement quand l'opération reste après le nettoyage (`Usage::doubles`, nouveau). Sur RDNA 2, le débit f64 est une fraction du débit f32, comme le disent le guide et les fiches d'AMD ; ce document n'avance pas de chiffre, le coût réel est à mesurer sur la RX 6700 XT.

Dans le titre, `v_fma_f32` et `v_fmac_f32` font 14,5 % des instructions (8,22 % `v_fmac_f32` VOP2, 5,43 % `v_fma_f32` VOP3, 0,88 % `v_fmac_f32` VOP3), toutes concernées par l'interrupteur.

### 1.5 Interrupteur et défaut

Défaut : `fmad`, inchangé ; `exact` s'ajoute à `split` et `fast`, qui restent inexacts par conception. La sélection par programme passe par `LARP_PROGRAM_OPTIONS` (larp-gpu) et par les variantes Autolab, qui prennent toute valeur d'un interrupteur. Une stratégie intégrée `fma-exact: LARP_FMA_FORM=exact` est ajoutée (`apps/viper-lab/src/strategy.rs`), et `exact` entre dans le domaine de l'autotuning : l'espace exact passe de 144 à 288 points.

### 1.6 Ce qu'Autolab doit mesurer

Le coût de `fma-exact` sur les programmes réels : temps GPU, VGPR, occupation. 14,5 % des instructions du titre passent de 1 à environ 20 instructions, dont 8 opérations f64.

Une capture faite avec `fmad` attend les sorties à deux arrondis : partout où l'arrondi unique change un bit, le rejeu juge `LARP_FMA_FORM=exact` `output-mismatch`, et une variante qui n'est pas `ok` n'est jamais candidate. `viper-lab autolab run <captures> --probe <viper-probe> --out DIR --cost-of LARP_FMA_FORM=exact` la chronomètre quand même ([autolab.md](../lab/autolab.md), « Le coût de l'exactitude ») : le rejeu compte les mots de 32 bits qui diffèrent de la capture, chronomètre la variante avec la base dans les mêmes manches (`viper-probe replay --time --time-differing`), et marque ses enregistrements `output=differs`. Le rapport donne B/A et son intervalle à 95 % dans chaque processus, dans la section « The cost of exactness » d'`autolab.md` ; la variante n'est jamais gagnante et n'entre jamais dans `program-options.txt`. Le rejeu mesure le temps seulement : VGPR et occupation restent ceux de RGA.

Que le pilote AMD garde l'IEEE de `fpext`, `fptrunc` et des opérations f64. Aucun drapeau fast-math n'est émis, donc aucune contraction n'est permise ; il faut encore que le pilote s'y tienne. Le test WARP le vérifie pour WARP, pas pour le pilote AMD ; le même programme lancé sur la carte le vérifierait.

Le test WARP est `emit::buffer_tests::gpu::the_exact_multiply_add_rounds_once_on_the_gpu` (Windows seulement, matériel puis WARP) : `v_fma_f32` en forme exacte sur environ 6 000 triplets durs et de bords, bits comparés à `f32::mul_add` dénormaux gardés ou dénormaux vidés, le même choix valant pour tous les cas. Le module passe aussi par le validateur DXIL là où `dxil.dll` est présent. Non exécuté : il ne tourne pas sur le Mac, et la CI Windows ne l'a pas vu, la branche n'étant pas poussée ; il tournera à son prochain passage.

## 2. Lecture fusionnée GFX10.3 : `LARP_LEGACY_FMA=fused`

**Défaut** (T3/C4, [validation-traductions.md](validation-traductions.md), section 7.1). Le décodeur nomme VOP2 0x06 et VOP3 0x106 `v_mac_legacy_f32`, VOP3 0x140 `v_mad_legacy_f32`, d'après la colonne `gfx10` d'ACO, qui confond GFX10.1 et GFX10.3. Sur GFX10.3, le guide RDNA 2, le XML MR-ISA, LLVM et rocjitsu font de ces créneaux `v_fmac_legacy_f32` et `v_fma_legacy_f32`, fusionnés. La traduction suit la lecture GFX10.1 (garde legacy puis `fadd`, deux arrondis), réfutée contre la lecture fusionnée : v1 = -3,4e38, v2 = 2, v3 = 3,4e38 donne -3,4e38 fusionné et -inf traduit. Le titre compte 22 823 instructions VOP3 0x140. Laquelle des deux lectures est celle de la console n'est pas tranché : la correction rend la lecture GFX10.3 disponible, elle ne la choisit pas.

**Correction** (`0e2904f4`). Sous `LARP_LEGACY_FMA=fused`, les trois créneaux sont traduits `(a ou b nul) ? +0 + c : fma(a, b, c)` (`+0 + c` plutôt que `c`, à cause de -0, comme LLVM l'écrit). La fma est `exact_fma`, toujours exacte, quel que soit `LARP_FMA_FORM`. Le test de zéro est la garde existante du produit legacy : `min(|a|, |b|) == 0`, ou la forme `or`, ou un seul test quand un facteur est une constante normale. Cette garde est sortie dans `legacy_zero`, partagée avec la lecture par défaut, dont la traduction reste identique octet pour octet.

**Preuve.** La garde est la partie 5 de 1.3 : prouvée sous les deux MODE, en 12 à 28 ms, la fma étant la même valeur des deux côtés. Le module émis est la forme écrite `fused_legacy_exact` (partie 1). La fma suit la preuve de 1.3, avec le même trou : le TwoSum des cas « près », non décidé par z3. Le banc différentiel couvre les deux colonnes legacy (`v_fma_legacy`, `v_fmac_legacy`) sur les mêmes 96 544 valeurs, toutes égales.

**Coût.** Celui de la fma exacte (20 instructions, dont 8 opérations f64), plus la garde (2 FAbs, 1 FMin, 1 `fcmp`), 1 `fadd` et 1 `select`.

**Interrupteur et défaut.** Défaut `unfused` (lecture GFX10.1, inchangée) ; valeurs `fused` et `unfused`. L'interrupteur est hors de l'espace d'autotuning : c'est un choix de sémantique (`Role::Workaround`), pas une optimisation. Stratégie Autolab : `legacy-fma-fused`. Portail du fuzzer : rejeté faute de rien à tester, le générateur ne faisant pas ces opcodes (section 6).

**Ce qu'Autolab doit mesurer.** `LARP_LEGACY_FMA` n'est pas un levier de l'espace d'autotuning : Autolab ne le fait varier que sur demande, par `autolab run --cost-of LARP_LEGACY_FMA=fused`. Une variante qui corrige l'arrondi change la sortie par rapport à la capture (faite avec la lecture non fusionnée) : le rejeu la juge `output-mismatch`. Avec `--cost-of`, elle est chronométrée quand même, ses enregistrements marqués `output=differs` avec le compte des mots qui diffèrent, et son B/A contre la base, intervalle à 95 % compris, va à la section « The cost of exactness » du rapport, jamais aux gagnants ([autolab.md](../lab/autolab.md), « Le coût de l'exactitude »). À la main : `viper-probe replay <paquet> --translate LARP_LEGACY_FMA=fused --time --time-differing`. Le coût de `legacy-fma-fused` : 22 823 instructions VOP3 0x140, 0,06 % du titre. La question de la lecture ne se tranche pas sur la carte : la sonde P6 de [validation-traductions.md](validation-traductions.md) dirait ce que fait gfx1031, rien de la console.

## 3. T5 : modificateurs des déplacements

**Défaut.** `v_cndmask_b32` (VOP3) et `v_mov_b32` (VOP3) avec `abs` ou `neg` : la traduction écrivait `-x` comme `-0 - x` et `|x|` par FAbs, deux opérations flottantes. Un hôte qui vide les dénormaux fait -0 d'un dénormal, et le signe d'un NaN y est libre. Contre-exemple gardé au corpus ([validation-traductions.md](validation-traductions.md), section 5) : `v_cndmask_b32 v8, -v1, abs(v2), s20` sous le MODE du titre, v1 = 0x007FFFFF : console 0x807FFFFF, hôte 0x80000000.

**Sources.** La console déplace des bits. LLVM replie `select c, (fneg x), y` sur le `neg` de `v_cndmask_b32` (`SIInstructions.td`, `VOPSelectPat`), et `fneg` est en LLVM une opération de bits. rocjitsu, captures RDNA 1 et RDNA 2 : NEG retourne le bit de signe avant tout, NaN compris (`separately_rounded_mad_test.cpp`, `dot2_test.cpp`). Le guide applique `abs` puis `neg` à l'opérande. Pour `v_mov_b32`, aucune source ne dit si l'instruction honore ces modificateurs : l'entrée de la table les prend comme pour `v_cndmask_b32`, avec une note `open` dans `table.rs`.

**Correction** (`6e04bc50`, `lower.rs` `moved_src`, `src_bits`). Les sources modifiées sont lues en bits, `abs` par `and 0x7fffffff` puis `neg` par `xor 0x80000000`, et écrites comme entiers. `v_mov_b32` accepte `abs` et `neg`, sans `clamp` ni `omod`. Les opérations arithmétiques gardent leurs modificateurs arithmétiques, comme demandé : le constat du fuzzer « signe d'un NaN nié » y reste une liberté de l'hôte.

**Preuve.** Les formes `v_cndmask_b32 v8, -v1, abs(v2), s20` et `v_mov_b32 v9, -|v1|` sont prouvées bit pour bit, sorties comparées comme mots, NaN compris, sous les deux MODE (`smt_tests::the_modifiers_of_a_move_are_exact`). Test sur nombres, `the_modifiers_of_a_move_move_the_sign_bit` : le dénormal 0x007FFFFF est gardé, le NaN 0xFFC00001 devient 0x7FC00001. Le corpus `difftest/corpus/tv/v_cndmask_b32-t5-modifiers.txt` est réécrit en « constat corrigé » (verdict `proved`), rejoué par `the_counterexamples_are_kept`. `spec.rs` accepte `abs` et `neg` sur `v_mov_b32`.

**Coût.** 2 opérations entières par source modifiée, au lieu de 1 ou 2 opérations flottantes.

**Interrupteur et défaut.** Aucun interrupteur : c'est la correction d'un défaut, appliquée par défaut, comme F1. Le cache de shaders du propriétaire est invalidé une fois.

**Ce qu'Autolab doit mesurer.** Un coût négligeable est attendu. La lecture des modificateurs par la console relève de la sonde P3 de [validation-traductions.md](validation-traductions.md) (HIP, `v_cndmask_b32_e64` sous MODE vidé), pas d'Autolab.

## 4. OMOD

**Défaut** (O1/O2, [validation-traductions.md](validation-traductions.md), section 8.3). La traduction multipliait toujours par le facteur d'OMOD et gardait le signe d'un zéro ; 46 formes réfutées. Dénormaux gardés, OMOD devrait ne rien faire (O1) ; sous le MODE du titre, `-0 × 2` devrait donner +0 (O2).

**Règle.** Guide RDNA 2 (6.2.2), LLVM (`SIFoldOperands`), ACO, et les captures rocjitsu de gfx1030 en f16, conversions et SDWA : OMOD est ignoré si IEEE vaut 1 ou si les dénormaux de sortie du type du résultat sont gardés ; sinon le résultat est mis à l'échelle et un -0 rendu +0 (captures RDNA 1 de `v_mad_f32` : (-0) × 1 + (-0) `mul:2` donne +0 ; guide ; ACO). La règle est appliquée par défaut sur la consigne du coordinateur, au vu des captures de la RX 6800 XT.

**Correction** (`a23ba2ea`). Sous le FLOAT_MODE du titre (0xC0 : f32 vidés, f16 et f64 gardés), IEEE pris clair (défaut de LLVM pour les programmes graphiques ; le bit n'est pas lu dans RSRC1) :

| Résultat | Dénormaux de sortie sous le MODE du titre | Traduction | Coût |
|---|---|---|---|
| f32 | vidés | multiplication, puis un zéro rendu +0 (`fcmp oeq` et `select`) | 2 instructions de plus |
| f16 (opérations f16, `v_cvt_f16_f32`) | gardés | OMOD ignoré | une multiplication de moins |

**Preuve.** `v_add_f32 v8, v1, v2 mul:2` et `v_mul_f32 v9, v1, v2 div:2` sont prouvées sous le MODE du titre et réfutées dénormaux gardés. La réfutation est voulue (O1) : la traduction suit le MODE du titre, pas celui de l'instanciation, et applique OMOD là où une console aux dénormaux gardés l'ignorerait. Tests sur nombres (`the_output_modifier_follows_the_titles_mode`) : -0 + -0 `mul:2` donne +0, 1 × -0 `div:2` donne +0, `v_cvt_f16_f32` de 1,0 `mul:2` donne 0x3C00 (0x4000 avec `LARP_OMOD=always`). Dans la validation par forme régénérée, sous le MODE du titre, les 46 formes OMOD passent de 4 prouvées et 42 réfutées à 38 prouvées, 6 libertés de l'hôte (FMad non fusionné pour `v_fma_f32` et `v_fmac_f32`, division à 2,5 ULP pour `v_rcp_f32`) et 2 réfutées, `v_fract_f32 mul:2` et `div:2`, par F3 et non par OMOD ; dénormaux gardés, les 46 restent réfutées (O1, voulu).

**Vecteurs matériels.** Les vecteurs de rocjitsu (`vir/oracle/rocjitsu.toml` de `viper/night`, lus par `git show`) ont été rejoués à travers la traduction de cette branche, comme le fait la lecture « translation » de `vir/oracle/hardware.rs` (module sur l'interpréteur DXIL, options par défaut, hôte AMD) : la fusion de `viper/night` dans cette branche a été refusée par les permissions de la session, le rejeu est passé par un harnais temporaire, non commité, avec `LARP_OMOD=guide` puis `always`.

| Appareil | Vecteurs que la traduction exécute | En accord, `guide` | En accord, `always` |
|---|---:|---:|---:|
| gfx1030 (RX 6800 XT) | 39 | 16 | 5 |
| gfx1010 (RX 5700 XT) | 208 | 102 | 94 |

Passent en accord : 23 constats du registre de `viper/night` (`cvt1030-009`, `-013`, `cvtu16-001`, `f16omod-001` à `-004` et `-013` à `-022`, `mad1010-058`, `-069`, `-080`, `-135`, `sdwa1030-005`, `-006`). Passent en désaccord : 4 vecteurs dont le MODE n'est pas celui du titre (`mad1010-064`, `-075`, `-085` : gfx1010, IEEE = 1, -0 gardé par la console ; `sdwa1030-004` : gfx1030, dénormaux f16 de sortie vidés, OMOD appliqué par la console). Les 23 vecteurs gfx1030 encore en désaccord : 10 signes du zéro de `v_med3_f32`/`v_med3_f16` (valeur que DXIL laisse à l'hôte, désaccord `med3-zeros`), 4 réglages de MODE que VIper ne modélise pas (`f16omod-005`, `-007` : FP16_OVFL ; `-009`, `-011` : dénormaux f16), 2 DX10_CLAMP clair (`cvt1030-001`, `-003`), 6 OMOD sous un MODE qui n'est pas celui du titre ou dans l'ordre arrondi/échelle d'une conversion qui rétrécit (`cvt1030-007`, `-008`, `-010`, `-011`, `-012`, `-014`), et `sdwa1030-004`. Aucun n'est corrigé : la traduction suit le MODE du titre, et le reste n'est pas certain.

À faire à la fusion dans `viper/night` : dans `vir/oracle/rocjitsu_findings.toml`, retirer les 23 constats passés en accord, ajouter `mad1010-064`, `-075`, `-085` et `sdwa1030-004` (cause `omod`, MODE autre que celui du titre) ; ôter l'`#[ignore]` de `omod_on_an_f16_result_under_the_titles_float_mode` (`f16omod-015` est en accord) ; mettre à jour le champ `viper.choix` de `docs/viper/nuit/desaccords/omod.toml` (lecture `IeeeAndFlushedOutput` sous le MODE du titre, IEEE pris clair) et de `omod-zero.toml` (`MinusZeroToPlus`).

**Interrupteur et défaut.** Défaut `guide`. `LARP_OMOD=always` rend l'ancien comportement : tout multiplier, signe du zéro gardé. Hors de l'espace d'autotuning. Portail du fuzzer : rejeté faute de rien à tester (section 6).

**Ce qu'Autolab doit mesurer.** Un coût négligeable est attendu (2 instructions par OMOD f32). La règle elle-même relève de la sonde P2 de [validation-traductions.md](validation-traductions.md), qui n'est pas une mesure d'Autolab.

## 5. Catalogue et verdicts

Le format `viper.tv/1` prend un champ optionnel `settings` (par exemple « LARP_FMA_FORM=exact ») : un enregistrement qui le porte est le verdict d'une variante, pas celui de la traduction par défaut. Le catalogue (`apps/viper-lab/src/verify/tv.rs`, `catalog.rs`) calcule le verdict de la traduction par défaut sur les seuls enregistrements sans `settings` et donne celui de chaque variante à part (`Smt.variants`) : une variante prouvée ne rend pas prouvée la forme par défaut, et une variante réfutée ne la réfute pas. Test : `a_variants_records_are_kept_apart`.

`smt_forms.rs` ajoute des formes de variantes (`exact_forms`), décidées par parties (`Form::parts`) comme la preuve de 1.3 :

| Forme | Encodage | Variante |
|---|---|---|
| `v_fma_f32` | VOP3 | `LARP_FMA_FORM=exact` |
| `v_fmac_f32` | VOP2 | `LARP_FMA_FORM=exact` |
| `v_mac_legacy_f32`, lu en GFX10.3 | VOP2 | `LARP_LEGACY_FMA=fused` |
| `v_mad_legacy_f32`, lu en GFX10.3 | VOP3 | `LARP_LEGACY_FMA=fused` |

S'y ajoute une forme de la traduction par défaut, `v_mov_b32` avec `-|v1|` (VOP3), pour T5.

`docs/viper/nuit/tv/verdicts.json` régénéré (z3 5.5.0, délai de 20 s par question, 6 fils, `LARP_TV_THREADS=6` nouveau pour borner le nombre de solveurs ; 100 s de temps réel, 383 s de solveur). Commande :

```sh
cargo test -p larp-shader --release --lib vir::smt_forms::every_form -- --ignored --nocapture
```

| | Avant (`validation-traductions.md`) | Après |
|---|---:|---:|
| Formes, opcodes | 471, 204 | 476, 204 (`v_mov_b32 -|v1|` et les 4 formes de variantes en plus) |
| Prouvées, libertés, réfutées, inconnues, non traduites | 343, 65, 54, 1, 8 | 349, 65, 53, 1, 8 |
| MODE du titre : prouvées, libertés, réfutées (traduction par défaut) | 347, 65, 50 | 383, 71, 9 |
| Dénormaux gardés : prouvées, libertés, réfutées (traduction par défaut) | 355, 54, 53 | 357, 53, 53 |
| Formes de variantes (`settings`), deux MODE | | 4 prouvées par parties |

Sous le MODE du titre, les 9 réfutations qui restent sont 6 formes de `v_fract_f32` (F3 : nue, source scalaire, `-abs`, `clamp`, `mul:2`, `div:2`), `v_div_fmas_f32` (F4) et la lecture GFX10.3 des deux opcodes legacy par la traduction par défaut (T3/C4 : réfutées sans `LARP_LEGACY_FMA=fused`, prouvées avec). La classe d'une forme OMOD réfutée sous le MODE du titre n'est plus O1 (`smt_forms.rs` `class_of`).

## 6. Portails du fuzzer

Chaque interrupteur nouveau passe un portail du fuzzer (`LARP_FUZZ_GATE=<réglage>`) : les programmes du générateur sont traduits sous le réglage et jugés, et le portail compte les traductions changées, les constats ajoutés et les désaccords.

| Portail | Programmes | Traductions changées | Constats ajoutés | Désaccords | Résultat |
|---|---:|---:|---:|---:|---|
| `LARP_FMA_FORM=exact` | 20 000 | 10 737 | 0 | 0 | accepté |
| `LARP_LEGACY_FMA=fused` | 20 000 | 0 | 0 | 0 | rejeté : « nothing was tested » (aucune traduction changée) |
| `LARP_OMOD=always` | 20 000 | 0 | 0 | 0 | rejeté : « nothing was tested » (aucune traduction changée) |

Sous `LARP_FMA_FORM=exact` : 20 000 programmes du générateur complet (graines à partir de 0x1_0000_0000), toutes les passes, 206,8 s pour 40 000 jugements. Les programmes en accord complet passent de 1 701 à 2 080. Les 379 de plus sont ceux dont les produits fusionnés étaient comparés comme FMad à deux arrondis ; sous la forme exacte, ils sont comparés à une console qui fusionne (`c0302604`) : `console.rs` exécute `v_fma_f32` et `v_fmac_f32` par `f32::mul_add`, le NaN d'une fma étant celui que donnent le produit puis la somme, convention d'interpréteur alignée sur `dxil.rs`. La table, elle, donne le premier NaN opérande : pour `0 × ∞ + NaN`, l'addende ; le test d'accord des deux interpréteurs (`vir::tests`) inscrit cet écart comme constat N3, une convention que nulle source ne fixe (`035dfece`). Le commit `c0302604` seul fait échouer ce test ; `035dfece` le rétablit. `v_fma_f32` et `v_fmac_f32` sont désormais dans des programmes en accord complet (161 instructions sur 161).

Pour `LARP_LEGACY_FMA=fused` et `LARP_OMOD=always` (20 000 programmes chacun, mêmes graines, 815 s pour le premier), le portail est rejeté, « rien testé » : le générateur ne produit ni multiplications-additions legacy ni OMOD, et `console.rs` ne les connaît pas. Un tel portail ne dirait rien de ces réglages ; leur vérification reste celle des sections 2 et 4 (preuves dans le modèle, banc différentiel, tests sur nombres).

## 7. Désaccords et questions ouvertes

**Ordre de l'arrondi et de l'échelle d'OMOD en f32.** Les captures f16 placent l'échelle après l'arrondi au format et avant la mise à zéro (désaccord « omod-ordre »). Pour f32, la table et la traduction vident le résultat de l'opération puis multiplient. Aucune capture f32 ne tranche : l'ordre f32 n'est pas changé. Noté, non corrigé. Les captures gfx1030 citées portent sur f16, les conversions et SDWA ; l'effacement du -0 en f32 s'appuie sur des captures RDNA 1 de `v_mad_f32`, sur le guide et sur ACO.

**Le bit IEEE n'est pas lu.** La règle d'OMOD dépend de MODE.IEEE, que VIper ne lit pas dans RSRC1. La traduction le prend clair, défaut de LLVM pour les programmes graphiques. S'il valait 1, OMOD serait ignoré partout et la correction f32 serait fausse.

**Les modificateurs de `v_mov_b32`.** Aucune source ne dit si `v_mov_b32` VOP3 honore `abs` et `neg`. L'entrée de la table et la traduction les appliquent comme pour `v_cndmask_b32` ; la note `open` de `table.rs` le garde visible. Si la console les ignorait, la preuve de `v_mov_b32 v9, -|v1|` serait celle d'une entrée fausse.

**TwoSum dans les cas « près ».** z3 n'a pas décidé l'exactitude du TwoSum pour un écart d'exposants d'au plus 60 (format de 128 bits) : `unknown` à 30 minutes, entière comme découpée. Tant qu'elle manque, la FMA exacte et la lecture fusionnée reposent pour ces cas sur le théorème et sur le banc différentiel, pas sur une preuve mécanique.

**Lecture GFX10.1 ou GFX10.3.** Non tranchée. Le défaut reste GFX10.1 ; `LARP_LEGACY_FMA=fused` rend la lecture GFX10.3 disponible et prouvée au trou près, pas choisie.

**`v_med3` et deux réglages de MODE.** Les vecteurs gfx1030 montrent aussi le signe du zéro de `v_med3_f32`/`v_med3_f16` (-0 sous +0 sur la carte, valeur laissée à l'hôte par DXIL) et deux réglages que VIper ne modélise pas (FP16_OVFL, dénormaux f16 vidés) : notés, non corrigés, rien de certain pour le MODE du titre.

**NaN niés dans l'arithmétique.** T5 ne touche que les déplacements. Une opération arithmétique garde sa négation flottante, et le signe d'un NaN nié y reste une liberté de l'hôte (constat du fuzzer). Choix demandé, non corrigé.

## 8. Ce que la RX 6700 XT doit mesurer

Rappel des sections 1 à 4, pour Autolab. Rien de ceci n'a tourné.

| Mesure | Stratégie ou programme | Pourquoi |
|---|---|---|
| temps GPU (`autolab run --cost-of LARP_FMA_FORM=exact`), VGPR, occupation | `fma-exact` | 14,5 % des instructions du titre passent de 1 à environ 20 instructions, dont 8 opérations f64, à débit réduit sur RDNA 2 |
| même mesure (`--cost-of LARP_LEGACY_FMA=fused`) | `legacy-fma-fused` | 22 823 instructions VOP3 0x140 (0,06 %) |
| IEEE de `fpext`, `fptrunc` et des opérations f64 dans le pilote AMD | le programme du test WARP, lancé sur la carte | le test ne couvre que WARP ; aucun drapeau fast-math n'est émis, le pilote doit s'y tenir |
| coût d'OMOD et de T5 | traduction par défaut | négligeable attendu : 2 instructions par OMOD f32, 2 opérations entières par source modifiée |

Les questions de sémantique (lecture GFX10.1 ou GFX10.3, règle d'OMOD, modificateurs des déplacements) ne se mesurent pas ainsi : elles relèvent des sondes P2, P3 et P6 de [validation-traductions.md](validation-traductions.md), section 9, et P6 ne dit rien de la console.

## 9. Ce qui n'est pas fait

- Rien n'a tourné sur la RX 6700 XT : ni le coût des formes nouvelles, ni l'exactitude du pilote AMD sur les opérations f64.
- Rien n'a tourné en CI ni sur WARP : la branche n'est pas poussée. Le test WARP de la FMA exacte est écrit et attend la CI Windows.
- Preuve du TwoSum, cas « près » : non décidée par z3. La question entière et la partie 3 d'un bloc restent `unknown`. Pistes : un second solveur (Bitwuzla, cvc5), ou le lemme de Sterbenz et les étapes exactes du théorème posés un à un.
- Pas de test exhaustif (2^96 triplets) : 2^22 et 2^26 triplets aléatoires seulement, plus les triplets spéciaux et durs.
- Portails `LARP_LEGACY_FMA=fused` et `LARP_OMOD=always` : rejetés, rien à tester ; il faudrait au générateur les multiplications-additions legacy et OMOD, et à `console.rs` leurs lectures (une plage de graines nouvelle, pour ne changer aucun programme des graines d'aujourd'hui).
- `LARP_FMA_FORM=exact` et `LARP_LEGACY_FMA=fused` ne sont pas le défaut : la traduction livrée reste inexacte sur la carte pour les produits fusionnés (L1) tant qu'une variante ne choisit pas la forme exacte.
- Ordre d'OMOD en f32 non corrigé ; bit IEEE non lu.
- F3 (`v_fract_f32`) et F4 (`v_div_fmas_f32`) restent ouverts.
- La fusion dans `viper/night` (refusée par les permissions de la session) et la mise à jour du registre rocjitsu qui l'accompagne (section 4) restent à faire.

## 10. Statut

| Élément | Conçu | Implémenté | Testé sur Mac | Vérifié mathématiquement | Validé en CI | Testé sur WARP | En attente de validation matérielle |
|---|---|---|---|---|---|---|---|
| FMA exacte (émission) | oui | oui (`0e2904f4`) | oui : banc différentiel, 96 544 valeurs, 4 colonnes égales ; coût 79 → 98 instructions ; portail accepté ; 2^22 puis 2^26 triplets aléatoires en release, tous égaux | oui, dans le modèle, sauf TwoSum des cas « près » (non décidé ; théorème de Knuth, banc différentiel) | non (branche non poussée) | non (branche non poussée) : test écrit, non exécuté | oui : coût (temps GPU, VGPR, occupation), IEEE du pilote sur les opérations f64 |
| Preuve de la FMA exacte par parties | oui | oui (`crates/larp-shader/vir/smt_fma.rs`) | oui : parties 1, 2, 3a « loin », 3b, 4 et 5 prouvées ; question entière et partie 3 d'un bloc `unknown` | en partie : 3a « près » non décidé | non (branche non poussée) | sans objet | sans objet |
| Lecture GFX10.3 fusionnée (`LARP_LEGACY_FMA=fused`) | oui | oui (`0e2904f4`) | oui : colonnes legacy du banc différentiel ; défaut inchangé octet pour octet ; portail rejeté (rien à tester) | oui pour la garde (partie 5) ; la fma comme la FMA exacte | non (branche non poussée) | non (branche non poussée) | oui : coût ; lecture de la console non tranchée |
| T5, modificateurs des déplacements | oui | oui (`6e04bc50`) | oui : `the_modifiers_of_a_move_move_the_sign_bit`, corpus rejoué | oui, dans le modèle, bit pour bit, deux MODE | non (branche non poussée) | non (branche non poussée) | oui : sonde P3 ; `v_mov_b32` sans source |
| OMOD (règle par défaut `guide`) | oui | oui (`a23ba2ea`) | oui : `the_output_modifier_follows_the_titles_mode` | oui sous le MODE du titre ; réfutée dénormaux gardés (O1, voulu) ; 38 des 46 formes OMOD prouvées sous le MODE du titre (6 libertés, 2 par F3) | non (branche non poussée) | non (branche non poussée) | oui : sonde P2, ordre f32, bit IEEE |
| OMOD `LARP_OMOD=always` | oui | oui (`a23ba2ea`) | oui : `v_cvt_f16_f32` de 1,0 `mul:2` donne 0x4000 ; portail rejeté (rien à tester) | sans objet (ancien comportement, réfuté par O1/O2) | non (branche non poussée) | non (branche non poussée) | non |
| Catalogue (`settings`, variantes) | oui | oui | oui : `a_variants_records_are_kept_apart` ; `verdicts.json` régénéré (476 formes) | sans objet | non (branche non poussée) | sans objet | non |
| Portails du fuzzer | oui | oui | `LARP_FMA_FORM=exact` : accepté (20 000 programmes) ; `LARP_LEGACY_FMA=fused`, `LARP_OMOD=always` : rejetés, aucune traduction changée (le générateur ne fait ni ces opcodes ni OMOD) | sans objet | non (branche non poussée) | sans objet | non |
| Rejeu des vecteurs rocjitsu (OMOD) | oui | harnais temporaire, non commité (fusion refusée) | oui : gfx1030 16 sur 39 en accord (5 avant), gfx1010 102 sur 208 (94) | sans objet | non | sans objet | non (ce sont déjà des captures matérielles, RX 6800 XT et RX 5700 XT) |
| Test WARP (`the_exact_multiply_add_rounds_once_on_the_gpu`) | oui | oui | non (Windows seulement) | sans objet | non (branche non poussée) | non (branche non poussée) : écrit, jamais exécuté | oui : le même programme sur la carte |
