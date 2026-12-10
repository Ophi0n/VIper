# Campagne 17 — Environnement

| Paramètre | Valeur |
| --- | --- |
| Date | 2026-12-10, Europe/Paris |
| Commit de mesure | 97ade3e34ceaa1294a37d8fc0db6dadff14381e9 |
| CI | [archived](https://github.com/Ophi0n/VIper/actions), succès |
| Paquets | larp-release, profil release. larp-diag, profil diag avec diagnostics. Les deux BUILD-INFO indiquent le commit épinglé. |
| GPU | Radeon RX 6700 XT, 12 Gio |
| Pilote | 32.0.21045.29003 |
| AMD Software | Version de composant locale 25.10.45.29. La campagne 15 relevait Adrenalin 26.11.2. |
| CPU | Ryzen 5 5600G, 6 cœurs, 12 threads |
| Mémoire visible | 15,91 Gio |
| Windows | Windows 11 Pro, build 26200 |
| Rust et Cargo | 1.98.1, x86_64-pc-windows-msvc |
| HAGS | Inconnu, préférence HwSchMode absente |
| Mode développeur | Désactivé |
| iGPU | Aucun iGPU présent dans Windows. État BIOS non vérifié. |
| Radeon Chill | Désactivé globalement selon ADL. Aucun profil applicatif vérifié. |
| Record & Stream | Préférence utilisateur DvrEnabled réglée à 0 avant la chauffe. Les captures automatiques étaient déjà désactivées. |
| Profil de mesure | Series S, 1920 × 1080, FSR Équilibré, netteté 0,6, plafond 60, génération d’images désactivée, ombres directionnelles par défaut |
| Stockage | Fichiers du jeu sur SSD. Paquets de mesure, journaux et caches sur HDD. Toutes les passes emploient ce même emplacement. |

Les outils viper-lab et viper-probe ont été compilés localement en release avec Cargo verrouillé. Le compilateur signale que le manifeste de traduction ne correspond pas à ces sources. Le cache utilise les sources pour sa clé. La compilation et le test synthétique de Summarize-Bench ont réussi. Aucune mesure en jeu à cette étape.
