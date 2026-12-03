# koiRUSTsu

A fast, minimal 3D viewer for Koikatsu character cards (`.png`) written in **Rust** (`eframe` + `egui` + `wgpu`) with a **Python** (`UnityPy`) backend for extracting original `abdata` assets and `.zipmod` sideloader mods.

> No game assets or character cards are bundled in this repository. Point the app to your local Koikatsu installation to load original meshes, textures, and mods.

## Features

- **Card & Mod Data Parser (`src/card.rs`)**: Reads `【KoiKatuChara】` PNG cards (`Custom`, 7 `Coordinate` outfits, `Parameter`, `Status`) and common KKEx plugin blocks (`UniversalAutoResolver`, `MaterialEditor`, `Pushup`, `HairAccessoryCustomizer`, `KCOX`/`KSOX`).
- **Asset & Rig Pipeline (`python/kk_backend.py`, `src/rig.rs`)**: Extracts and caches `oo_base`, `bo_head_00`, hair, clothing, accessories, textures, shape sliders (`cf_anmShapeBody`/`Head`), facial blendshapes, and `DynamicBone` physics from local `abdata` and `.zipmod` archives (with a procedural fallback when `abdata` is absent).
- **Custom WGSL Toon Renderer (`src/renderer.rs`, `src/shader.wgsl`)**: Stepped cel shading with ramp LUTs, rim lighting, anisotropic hair highlights, 3-channel `_ColorMask` tinting, pattern tiling, and inverted-hull outlines.
- **Card Browser & Controls (`src/app.rs`, `src/db.rs`)**: SQLite-indexed card browser with folder navigation, search, tags/aliases, outfit/coordinate switching, expression & gaze controls, lighting/outline sliders, and camera presets.

## Requirements

- [Rust](https://www.rust-lang.org/tools/install) (2021 edition)
- Python 3 with `UnityPy` and `msgpack` (for `abdata` / `.zipmod` extraction):
  ```bash
  pip install UnityPy msgpack
  ```
- A local Koikatsu `abdata` directory (configured in Settings)

## Build & Run

```bash
cargo run --release
```
