# Acknowledgements

VIper's current runtime descends from [LarpCity](https://github.com/Ophi0n/VIper/commit/5b16ba563d14d868eba2a9e355187019272ecb21). Earlier work on the lab grew out of Larp-AMD by iceboerg00, Bov3rs and contributors. Thanks to everyone who shared fixes, counterexamples and time on their hardware.

## Foundations

- **CNF** created the original `larp` base, identified in LarpCity's credits as `1c2a608` (GPL-3.0-or-later).
- **VIctory** by Marvisak and contributors (GPL-3.0-or-later).
- **Darner** by tyr0nsur and contributors (GPL-3.0-or-later) contributed DualSense HID, button prompts, `nv-profile`, HDR10, exposure, AMD `amdxc64` fixes, phone audio, direct mouse camera and Z-ROX controller hold.
- **XCL** by ivall and contributors (GPL-2.0-only) served as a behavioral reference.
- **VIctory Bogdy** by ByBogdy and contributors inspired the optional split between the overall streaming pool and category targets.

## LarpCity community credits

Huge thanks to everyone whose PRs, debugging, DRED/RGD captures, and hardware testing made LarpCity possible:
- **Core Reviewers, GPU, Shaders, Memory & Stability:** `@vanya890`, `@ZerefDragnee1l`, `@Kal0s-design`, `@weidana678-star`, `@snakeed`, `@erdtreefaithful`, `@yyc160`, `@kadiratesdev`, `@ambrosia-works`, `@Lakanya`, `@smacket-dev`, `@prikhi`, `@SteamEngineAmur`, `@ExzoTikStyle`, `@unluckiestly`, `@mikakod`, `@az1111mb`, `@HolyRoses`, `@DriifterSelf`, `@Logan1h`, `@iws322112`, `@rtho782`, `@kirksw`, `@talfour`, `@Sans0001010`, `@owsware`, `@Bud-Open`, **Mitto** (`drawn-pipelines.txt` hot-PSO residency design).
- **AMD RDNA Debugging, Live-Quads Breakthrough & Community Forks:** `@Dyll-Dot`, `@Skilletz-ttv`, `@Spo7ty`, `@iceboerg00` (`larp-amd`), `@Bov3rs` (`larp-amd`), `@Zelbrad` (`VIda-LARP`), `@StormicK` (`larp-amd-linux`), `@MrStuffnStuff` (`larp-amd-linux`).
- **Linux / SteamOS / Proton:** `@cadae`, `@r32601366`.
- **Controls, Input, Ultrawide, UI & Localisation:** `@greedtv92`, `@IndianStalker`, `@Kassadd`, `@860776819`, `@Logard0`, `@Lynat1k`, `@Wraithstalker90`, `@H-Bole`, `@Magn-coder`, `@SheppardX`, `@Omnicrash`, `@compl3xity1337`.
- **Fluxer Community Moderators:** **Xinsys** (`Xinsys#6772`) and **NotPecunia** (`9soqko#7988`).

## Licensing

SPDX-License-Identifier: GPL-3.0-or-later

VIper is distributed under [GPL-3.0-or-later](LICENSE). Third-party components retain their own licenses, including [D3D12 Memory Allocator](crates/larp-gpu/d3d12ma/LICENSE.txt), its [notices](crates/larp-gpu/d3d12ma/NOTICES.txt) and [NVIDIA Image Scaling](crates/larp-gpu/src/nis/LICENSE.txt).
