<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo-dark.svg">
    <img src="assets/logo.svg" alt="MosaicCraft" width="440">
  </picture>
</p>

<p align="center">
  <strong>Design mosaics you can actually build.</strong><br>
  Lay tiles by hand or let them follow a photo, preview the result in realistic light,<br>
  and get a sorted list of every tile to prepare.
</p>

<p align="center">
  <a href="https://github.com/benkne/mosaiccraft/releases/latest"><img src="https://img.shields.io/github/v/release/benkne/mosaiccraft?color=1f6f6b&label=release" alt="Latest release"></a>
  <img src="https://img.shields.io/badge/platform-Windows%20x64-2d3e50" alt="Platform: Windows x64">
  <img src="https://img.shields.io/badge/built%20with-Rust%20%2B%20egui-b84f30" alt="Built with Rust and egui">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-6b665e" alt="License: MIT"></a>
</p>

<p align="center">
  <a href="https://github.com/benkne/mosaiccraft/releases/latest/download/MosaicCraft-windows-x64.exe"><strong>Download for Windows</strong></a>
  &nbsp;·&nbsp; <a href="docs/USER_GUIDE.md">User guide</a>
  &nbsp;·&nbsp; <a href="docs/TILE_GENERATION.md">How it works</a>
</p>

![The Design stage: a peacock mosaic laid along the edges of a reference picture](docs/screenshots/design.png)

## Highlights

- **Follow the picture.** Import a photo or drawing; MosaicCraft finds its edges, lays rows of tiles along them, fills the areas around and cuts pieces to close the gaps.
- **Draw by hand.** Drag to lay a row along your stroke. Rows settle against their neighbours, and pieces are trimmed where rows meet.
- **Real tile sizes.** Set the size of your stock tiles. Newly laid pieces are cut to fit within it.
- **Your colours.** Take a palette from the picture, pick your own, or import your supplier's range from a JSON file.
- **Realistic preview.** Glass, ceramic or stone, with grout depth, shadows and highlights. Tilt the board and watch the light move across it.
- **Tile list for the workshop.** Every piece counted and grouped by colour and shape, with an estimate of the stock tiles to buy.
- **Building guide (PDF).** A4 pages to print: an overview with numbered pages, the tiles of each colour for every page, and every tile at actual size with its colour letter.
- **Export.** PNG, SVG, an outline "cartoon" for printing, and the tile list as CSV or a printable sheet.

## From picture to tiles

The work runs through four stages: **Picture → Design → Preview → Tiles**.

### Preview the mosaic in light

Choose the material, grout colour and light direction, then right-drag to turn the board in your hands.

![The Preview stage: the mosaic rendered as glass smalti and tilted](docs/screenshots/preview.png)

### Know what to cut and buy

Tiles are grouped into full tiles, cut rectangles, wedges, triangles and other shapes. Tick groups off as you prepare them, or click one to find its pieces on the board.

![The Tiles stage: pieces grouped by colour and shape](docs/screenshots/tiles.png)

## Getting started

1. Download [**MosaicCraft-windows-x64.exe**](https://github.com/benkne/mosaiccraft/releases/latest/download/MosaicCraft-windows-x64.exe) from the [latest release](https://github.com/benkne/mosaiccraft/releases/latest). It is a single file; there is nothing to install.
2. Start it and import a picture on the **Picture** page.
3. Go to **Design**, choose **Fill** and click the board.

The program is not code-signed, so Windows SmartScreen may warn you the first time. You can compare the file with the SHA-256 checksum published in the release, or build it yourself.

Work is saved automatically on your computer between sessions, and designs are saved as `.mosaic` files.

### Most used shortcuts

| Keys | Action |
| --- | --- |
| `R` / `T` / `F` / `S` | Rows / Tiles / Fill / Select |
| `V` / `L` | Preview / tile list |
| `X` / `B` | Eraser / paint brush |
| `Space` + drag, mouse wheel | Pan, zoom |
| `Ctrl`+`Z` / `Ctrl`+`Y` | Undo / redo |

All shortcuts and features are in the [user guide](docs/USER_GUIDE.md).

## Build from source

You need Windows and the [Rust toolchain](https://rustup.rs) (MSVC).

```sh
git clone https://github.com/benkne/mosaiccraft.git
cd mosaiccraft
cargo run --release
```

Add `-- --sample` to open the sample mosaic, and run the tests with `cargo test --release`.

<details>
<summary>More for developers</summary>

- `cargo test --release scenario -- --ignored --nocapture` draws test scenarios and saves pictures to the folder in `MOSAIC_SHOTS` (default: `mosaic-scenarios` in the temp folder).
- `tools\ui-smoke-test.ps1 <exe> <folder>` drives the app with the mouse and saves screenshots.
- Fonts and colours are defined once, in `src/theme.rs`.
- Pushing a tag such as `v0.1.0` builds and publishes a release (`.github/workflows/release.yml`).

</details>

## Documentation

- [User guide](docs/USER_GUIDE.md): all features, the colour file format and shortcuts
- [Tile generation](docs/TILE_GENERATION.md): how rows are laid, trimmed and filled, and the research behind it
- [Change notes](docs/CHANGES.md)

## License

MosaicCraft is released under the [MIT License](LICENSE).

### Fonts / Third-party licenses

The MIT License does **not** apply to the bundled fonts, which stay under the SIL Open Font License 1.1:

| Font | Author | License |
| --- | --- | --- |
| Marcellus | Brian J. Bonislawsky (Astigmatic) | [SIL OFL 1.1](assets/fonts/Marcellus/OFL.txt) |
| DM Sans | Colophon Foundry / Google (The DM Sans Project Authors) | [SIL OFL 1.1](assets/fonts/DMSans/OFL.txt) |

Both are unmodified files from the official [Google Fonts repository](https://github.com/google/fonts). "Marcellus" is a Reserved Font Name: a modified version of the font may not use it.
