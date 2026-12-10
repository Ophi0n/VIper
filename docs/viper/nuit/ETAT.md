# État de la nuit du 10 décembre 2026

Journal de travail de la nuit « Verify, Synth, Autolab, Upstream ». Il sert à reprendre après une compression du contexte et à dire au réveil ce qui est fait, ce qui ne l'est pas, et où.

## Référence préservée

- Campagnes 16 et 17 épinglées sur `97ade3e` (`97ade3e34ceaa1294a37d8fc0db6dadff14381e9`), exécution de CI archived verte en entier, tag `lab-campaigns-16-17`, branche `viper/autolab` (documents au bout : `e9e62ca`). Plus rien ne touche cette branche cette nuit.
- Travail de nuit : branche d'intégration `viper/night`, issue de `viper/autolab` ; chaque chantier sur sa branche, fusionné dans `viper/night` après relecture et tests.

## Chantiers

| Chantier | Branche | Document | État |
|---|---|---|---|
| Recherche upstream (LARP-AMD, LarpCity, VIctory, Darner, lisan) | — | `nuit/upstream.md` | en cours |
| Recherche : références indépendantes de l'ISA | — | `nuit/references-isa.md` | en cours |
| Recherche : synthèse et superoptimisation | — | `nuit/recherche-synthese.md` | en cours |
| Verify : catalogue des instructions et couverture | `viper/verify-catalog` | `nuit/catalogue.md` | en cours |
| Verify : validation des traductions (SMT, DXIL émis) | `viper/verify-tv` | `nuit/validation-traductions.md` | en cours |
| Synth : moteur de synthèse | `viper/synth` | `nuit/synth.md` | en cours |
| Intégration upstream | à créer | — | après le rapport upstream |
| Relier Verify, Synth et Autolab | à créer | — | après le catalogue et le moteur |
| Fuzzer nourri par Verify et Synth | à créer | — | après la validation des traductions |

## Décisions

- z3 en sous-processus partout ; aucun nouvel outil système installé cette nuit.
- Format des verdicts de validation : `viper.tv/1` (défini par le chantier catalogue, suivi par la validation).
- Registre des règles de synthèse : `viper.rule/1`.

## Journal

- Campagnes 16 et 17 épinglées, tag poussé, branche `viper/night` ouverte.
