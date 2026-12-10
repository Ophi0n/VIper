# 00 — Environnement de mesure

| Champ | Valeur |
| --- | --- |
| Début | 10 décembre 2026, Europe/Paris |
| Commit épinglé | `353754517d06642ffbb4cc85fecae83f9f8b9f8e` |
| GPU | AMD Radeon RX 6700 XT (1002:73df, Navi 22), 12 243 Mio dédiés, SM 6.8, waves 32–64 |
| GPU intégré | Aucun adaptateur intégré actif énuméré. WARP apparaît comme adaptateur logiciel. |
| Pilote Windows | 32.0.21045.29003 |
| AMD Software | Adrenalin 26.11.2 identifié à la campagne précédente. Composant CN relevé à 25.10.45.29, version marketing actuelle non reconfirmée. |
| Compilateur AMD DX12 | `amdxc64.dll` 8.18.10.0500, binaire du paquet du pilote actif |
| CPU et RAM | Ryzen 5 5600G, 6 cœurs et 12 threads, 15,91 Gio |
| Système | Windows 11 Pro build 26200. Alimentation équilibrée. Mode développeur désactivé. HAGS indéterminé, valeur de registre absente. |
| Radeon Chill | Désactivé globalement selon ADL2. Profil spécifique au jeu non vérifié. |
| Record & Stream | `DvrEnabled = 0` |
| Rust et Cargo | 1.98.1, x86_64-pc-windows-msvc |
| Radeon GPU Analyzer | 2.15.0.30, installation existante |
| Profil du paquet | Series S, 1920 × 1080, FSR Équilibré, netteté 0,6, plafond 60 FPS, génération d’images coupée |

La CI épinglée a réussi. Le champ `commit:` de chaque `BUILD-INFO.txt` correspond au commit ci-dessus. `viper-lab` et `viper-probe` ont été compilés depuis ce commit avec `--locked`. [GitHub Actions archived](https://github.com/Ophi0n/VIper/actions)

| Artefact | Champ `profile:` | SHA-256 de `larp.exe` |
| --- | --- | --- |
| `larp-release` | `release (cargo build --release -p larp)` | `07DAD6EDCA35536F6AE556361041F671BC626A3656B64BEA79C9E07601BB7927` |
| `larp-capture` | `release with capture (cargo build --release -p larp --features capture)` | `AA80FF650F683005DE711154CF7288C33635215870E4082065FA3D563B7DA1AB` |
| `larp-diag` | `diag (cargo build --profile diag -p larp --features diagnostics)` | `4592209F8FD4908E9E7B250B70863E0BF9960EF69058838FA376A29501F951E9` |

La capture utilisera l’artefact release avec la fonctionnalité capture. Le paquet de mesure reprend une copie du paquet chaud de la campagne 17, soit 107 871 fichiers et 2,439 Gio avant remplacement des binaires. Le SHA-256 de l’exécutable installé correspond à l’artefact release. La liste de créations de pipelines, le fichier de configuration et la sélection du jeu de la copie ont été vérifiés contre leur source. Les tests de justesse et les calculs statiques indépendants ont commencé pendant la copie.

| Entrée de la campagne 17 | Inventaire |
| --- | --- |
| Dump | 19 045 fichiers CDXIL et 19 042 fichiers DXIL, 1,018 Gio |
| Référence CardTimes | 102 programmes chauds |
| Passes de référence | A-1 provient de la reprise, A-2 de la deuxième passe avec l’écart consigné en campagne 17 |
| Journal de chauffe | Disponible. Expose les sondes du modèle hôte. |
| Paquets chaud et diagnostic | Disponibles. Copie du paquet chaud uniquement. |
