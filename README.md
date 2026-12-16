# moonshine

Experimental compatibility layer focused on optimization on low-end devices. Tested & built on a RTX 2050 4GB + i5-12450HX + 20GB RAM setup.

moonshine is a modified fork of [VODKA](https://github.com/skuza-oss/vodka) by skuza, changed in December 2026. The changes target GPUs with little video memory (4 GB class): stand-in lighting when ray tracing is off, and video memory residency that keeps hot buffers on the card.

Expect bugs. The launcher is `moonshine.exe` (`moonshine` on Linux). The core keeps upstream's name, `vodka.exe`, so Windows' GPU choice and the NVIDIA driver profile stay attached to it, and `LARP_*` variables are unchanged. The launcher tells you when VODKA publishes a release and links to it, but never downloads or installs it, because that would replace this build.

This repository contains no original title files, assets, saves or proprietary SDK binaries. Supply your own copy. It is not affiliated with or endorsed by any title's developer or publisher, or by any platform holder.

- [Usage and build guide](docs/USAGE.md)
- [Linux guide](linux/README.md)
- [Changelog](CHANGELOG.md)

## License and credits

VODKA is licensed under **GPL-3.0-or-later**. Third-party source retains its upstream notices. Publish each binary release alongside equivalent access to the complete corresponding source for that exact build at no additional charge, including its build scripts, shader sources, and launcher sources when applicable. See [LICENSE](LICENSE) and [GPLv3 section 6](https://www.gnu.org/licenses/gpl-3.0.html#section6).

- **Marvisak** and contributors wrote the original Xbox Series compatibility layer this is built on.
- **[@frizzynero](https://github.com/nerofrizzy)** (GitHub nerofrizzy) contributed the ideas and implementation behind the shader cache write fallback and opt-in sun-shadow tile packing.
- **[oVolkra](https://github.com/skuza-oss/vodka/pull/991)** corrected the layout of 3D texture mip levels across depth blocks in VODKA.
- **[wh0am-i](https://github.com/skuza-oss/vodka/pull/1314)** contributed the design for retaining warm pipeline lists across configurations.
- **[borxR](https://github.com/skuza-oss/vodka/pull/1324)** contributed save read size checks.
- **[YCX81](https://github.com/skuza-oss/vodka/pull/1327)** contributed launcher diagnostics for fatal missing imports.
- **[CreativeNa](https://github.com/skuza-oss/vodka/issues/1323)** reported a compiler compatibility problem in two replacement shaders.
- **[VGLALALA](https://github.com/VGLALALA/vodka-rdna/pull/63)** identified five pixel shaders for the optional Radeon discard workaround.
- **geektechniquestudios** developed the fog tile bounds fix, ported to VODKA by **[rinsrevenge](https://github.com/skuza-oss/vodka/pull/404)**.
- **Darner**, by TrustNo1 and contributors, provided mouse and keyboard bindings, 1:1 mouse look, map and menu hooks, and post-processing shader/hook strips (`depth_of_field`, `vignette`, `aim_vignette`, `dark_edges`, originally by way of VIda and ZiZc3's VI-Patch) ported from `v2026.12.04.01`. Darner also provided the benchmark baseline.
- **larp (CNF build)** and its contributors provided the direct source base for upstream VODKA (by roystonfernz21).
- **VI-Ultrawide**, by outcome, provides ultrawide and any-resolution support with a scaled HUD (v0.1.9, built in as `crates/larp-ultrawide`). [outcome/VI-Ultrawide](https://github.com/outcome/VI-Ultrawide).
- **Universal MFG-Unlocker** (`dashdogy/MFG-Unlocker`), downloaded on demand with pinned SHA-256 verification by the launcher and `scripts/get-runtimes.ps1`, unlocks native Streamline DLSS Frame Generation on RTX 20/30/40 GPUs. [dashdogy/MFG-Unlocker](https://github.com/dashdogy/MFG-Unlocker).
- **OceanDrive**, by SpaYco and contributors (GPL-3.0), provided async depth-tested geometry / depth-only / shadow / quad-mask PSO compilation, slow PSO stall diagnostics, Series S native TAAU upscaler fallback, and automatic NVIDIA shader-heap profile setup. [OceanDrive](https://oceanport.site/SpaYco/OceanDrive).
- **GIMZZY** (`GimzzyLarpSrcV3.0.0`, GPL-3.0-or-later) provided the audio crackling fix suite (MMCSS `"Pro Audio"` + `THREAD_PRIORITY_TIME_CRITICAL`, x86_64 MXCSR FTZ+DAZ denormal flushing, 60 ms XMA decoded-ahead lead buffer, pooled XMA/Opus buffers, non-blocking refill, 50 ms dry-hold), RAM/VRAM leak & settle-hitch cures (`drivercache` NVIDIA DXCache working-set trimmer, `sweepfree`, `cardwait`, placed-view shape ring & descriptor normalization), GPU overlap/RT improvements (`sendprep`, `placeline`, `cullfirst`, `LARP_RT_FAST_TRACE`), and `larp-shader` passes (`meshexact`, `interphigh`, `f16native`).
- **Jayopur**'s 4 GB build (GPL-3.0-or-later), made and measured on a 4 GB RTX 3050 Ti laptop, provided the separate store for small list scratch chunks (fewer upload buffers recreated per frame), the anisotropic filtering cap, render-target residency priority under VRAM pressure, the laptop GPU power-limit check, and the stand-in lighting for ray tracing off (`ambient.rs`).
- **DropItLikeItsHot** (`RicerBoy/DropItLikeItsHot`, GPL-3.0-or-later) and **Boxon** (`CaullenOmdahl/Boxon`, GPL-3.0-or-later) provided `LARP_FILLED_LEVELS` (`#764`) and the `descriptor::remake` / `with_host_or_pending` fixes (`#469`/`#471`).
