# Improvement round 2026-12-19/20

Screenshots: `screenshots/`.

## 1. UI design (`theme.rs`, `app.rs`, `panels.rs`, `canvas.rs`)

The interface (screenshots: `screenshots/design.png`, `preview.png`, `tiles.png`):

- **Light theme** (`theme.rs`): warm off-white paper panels (`PAPER`, `PAPER_RAISED`, `PAPER_SUNK`), near-black ink text (`INK`, `INK_DIM`, `INK_MUTED`), soft grey lines, one deep teal accent (`ACCENT`, `ACCENT_SOFT`, `ACCENT_TINT`, `ACCENT_TEXT`) and terracotta (`TERRACOTTA`) for warnings and the unsaved dot. Marcellus for the wordmark and headings, DM Sans for everything else. The board lies on a light grey table (`TABLE`) with a soft shadow; rulers are light.
- **Header**: logo mark and wordmark, menus (File, Edit, View, Help), the **workflow stage tabs** in the middle ("1 Picture › 2 Design › 3 Preview › 4 Tiles"), and on the right undo/redo, the document name with its save state (click to save) and a teal **Export** menu.
- **Stages** (`Stage` in `app.rs`): Picture (reference picture; the board moves/resizes the picture), Design (drawing), Preview (`ViewMode::Realistic`, light and material settings), Tiles (the tile list embedded in a wide inspector; the board is refitted beside it and the previous view comes back afterwards). Outside Design the board acts as the hand; a small note at the bottom left says what the board does.
- **One inspector on the left**: a "Step n of 4" line, a serif title with the shortcut key, the hint, then the essentials; the rest under a collapsed **More options**. Brush and eyedropper show a card with their options while active.
- **Tool dock**: a floating pill centred at the bottom of the board with icon + label buttons (icons only when the board is narrow). Tools: **Rows** and **Tiles** (single tile placement; T switches), **Guide lines**, **Areas**, **Fill**, **Echo rows** (parallel rows), **Select** (also recolours), **Hand**; then eraser, paint brush and eyedropper. Keys: R (or D) Rows, T Tiles, G, A, F, E, S, H; V Design ↔ Preview, L Tiles stage.
- **Colour** section in the inspector: big current-colour swatch (click to mix), eyedropper, colour source as chips (One colour / Palette mix / Shades / From picture), the palette as a wrapping swatch grid (+ adds, right-click edits/removes, ⋯ menu with presets, palette from the picture, sorting, name).
- **Board** section (size, grout, export DPI, what is shown, tile summary, trim everything again) at the foot of the Design inspector; open by default for the Hand tool, and from File/View › Board settings….
- **Zoom pill** at the bottom right of the board (pointer position or tile count, −, %, +, fit); messages appear as a dark **toast** at the top of the board.
- **Refit on window resize**: when the window changes size the board is fitted to the canvas again (not when panels are resized or hidden).
- **Overlays for the light theme** (`canvas.rs`): selection in vivid orange, guide lines in blue (dashed), areas in teal, row control points as white dots with a blue ring, mirror axes in teal; all over a light halo so they read on any tile colour. Areas, guides and selection are hidden in the realistic preview.
- Feature modules (`render3d.rs`, `tilelist.rs`, `refimage.rs`) follow the same theme (light dial with a terracotta sun, outlined swatches and piece icons); the tile list (`tile_list_ui`) is shown in the Tiles stage.

## 2. Reference picture (`refimage.rs`)

- `ReferenceImage.adjust: RefAdjust` (saved in the file; old files load with no change): flip_h, flip_v, quarter_turns, auto, brightness, contrast, saturation, vibrance, warmth, tint, gamma, sharpen.
- Processing: lookup tables per channel (levels, contrast, gamma, white balance), then saturation/vibrance, sharpen, flip and rotate; multi-threaded (≈140 ms for a 4096 px picture, ≈2 ms for the preview while a slider is dragged).
- The decoded original is cached (`RefOriginal`), so slider changes don't re-read the file. All photo colour sampling uses the adjusted picture.
- Known small glitch: for one frame after a rotation the old picture may show stretched into the new frame.

## 3. Realistic rendering (`render3d.rs`)

- CPU renderer: height map with bevelled tile edges and slight per-tile tilt, material micro-texture, normals, diffuse + specular light from a set direction, grout lower than the tiles with cast shadows and ambient occlusion; linear-light shading so tile colours stay true.
- Materials: glass smalti, glazed ceramic, matte stone, vitreous glass. Light presets: Window, Overhead, Raking, Gallery; light dial + height/angle sliders; brightness, room light, soft shadows, grout depth, optional grout colour preview.
- Renders on a background thread when the design or settings change (paused while dragging); the flat view shows meanwhile. Export at the document DPI.
- Tilt (2026-12-20): right-drag the board in Preview to turn it (pitch/yaw up to ±55°, double right-click or "Straighten" resets; sliders in the panel). The light stays fixed in the room; the picture is drawn as a 32×32 perspective mesh with a soft shadow. The engine is split into a cached geometry buffer (`build_gbuffer`: heights, slopes, albedo, occlusion; ≈20 bytes/pixel) and a shading pass (`shade`, light and view direction in board coordinates), so tilting re-shades at 1100 px (≈30 pictures/s) and the sharp picture follows on release. Export stays flat.

## 4. Tile list (`tilelist.rs`)

- Every piece is classified by geometry relative to its row's stock tile (nominal length × width): Full tile, Cut rectangle, Angled cut, Wedge, Corner cut, Triangle, Pointed tip (tapered row end), Polygon, Small piece.
- Groups by colour → shape or shape → colour, by stock size; similar colours merged (ΔE tolerance, default 8, 0 = exact).
- Per group: count, median size, estimated stock tiles (full tiles + area-based estimate for cut pieces); per colour: stock tiles to buy.
- Tick groups as prepared, click to select the pieces on the board, copy as TSV, export CSV or a printable SVG sheet.

## 5. Documentation

- `TILE_GENERATION.md`: the tile-generation pipeline with file:line references and the mapping to Hausner 2001, Elber & Wolberg 2003, Di Blasi & Gallo 2005, Battiato et al. 2007.

## 6. Follow-up round (2026-12-20)

- **Picture**: dragging the picture's corner resizes it again (the Hand tool's panning no longer takes the drag while the picture is being placed); a larger corner handle. "Hide tiles" on the Picture page shows the picture alone.
- **New picture → palette**: importing a picture sets the palette to its 12 main colours and new tiles take the picture's colours, matched to them.
- **Import / export colours** (`palette_io.rs`): JSON format `mosaiccraft-palette` v1 (see `USER_GUIDE.md`); colour names and supplier codes show on the swatches.
- **Reset tiles**: button in the Design inspector and Edit menu (one undo step).
- **Defaults**: tile size 10 × 10 mm, fill "Follow the picture".
- **Tile size is the largest piece**: the size sets the stock tile; pieces only vary downwards. Pieces on curves and cut pieces are nipped so each fits on one stock tile (`fit_in_tile`, `fits_tile` in `model.rs`). Opened files keep the pieces they were saved with.
- **No overlaps**: rows that cross themselves trim their later pieces against earlier ones (`trim_self`); reshaped, resized and moved rows and tiles settle against their neighbours (`settle_row`, `settle_tiles`). Stress tests in `scenarios.rs`.
- **Workflow**: a new mosaic opens on the Picture page; Design has Undo / Redo buttons; Preview shows the grout colour at the top (picker plus white, grey and anthracite); Picture has "Fit board to picture" (the board takes the picture's size, everything on it moves along).
- **Tilt in Preview**: right-drag tilts the board while the light stays put; double right-click straightens it. The renderer is split into a geometry buffer built once and a fast lighting pass (`build_gbuffer`, `shade`); a quick 1100 px picture while dragging, the sharp one after release. A soft limit stops the whole tilted board flashing white at the mirror angle. Export stays flat.

## 7. Building guide

- **Building guide (PDF)** (`guide.rs`, `pdf.rs`): A4 only; overview with numbered pages, colours and tiles per page, then the layout pages at actual or half size. Vector drawing with the app's fonts embedded, written without a PDF library. Page numbers are clickable.
- **About** window: the text wraps evenly; link to the project and license.

## 8. Tile menu, special tiles, straighter rows

- **Right-click a tile** (Design and Tiles stages): change its colour or delete it.
- **Gold, silver and mirror** (`Finish` in `model.rs`): reserved colour values with their own reflection in the Preview; named in all lists never merged with similar colours and never picked automatically; a palette made from the picture includes them where they fit.
- Rows drawn **over existing tiles** go where they are drawn; before, they were pulled towards the rows underneath. Strokes that are straight apart from hand tremor become straight.
- The paint brush and the eraser work while the Hand tool is selected.

## Tests

`cargo test --release`: 39 pass (new tests for picture processing, rendering colour fidelity and shadows, tile classification and colour merging).

## 9. Textures, grout view, reset, selection by colour (2026-12-22)

- **Textures per colour** (`Material` and `TextureOf` in `model.rs`, `texture.rs`): glass smalti, vitreous glass, glazed ceramic, stone, marble and travertine. `Palette::textures` maps a colour (hex) to its texture; other colours use `Document::texture`, shades of a palette colour (ΔE ≤ 12) take its texture. Saved in `.mosaic` files and palette JSON (`"texture"`). Presets: Marble → marble, Byzantine → smalti, Venetian glass → vitreous glass, new "Stone & travertine".
- **Detail maps** (`texture.rs`): one seamless 512 px map per material covering 48 mm (dark, light and relief layers: veins, grain, bands and pores, bubbles, flecks). Each tile shows its own window of it (`Frame::of(row, tile)`), the same in the Design view (textured overlay meshes, `canvas.rs`) and the Preview (albedo and relief, `engine.rs`). The renderer sets each tile's ground so the piece still averages its design colour.
- **Renderer**: the material is per tile (index in the geometry buffer) instead of one for the whole picture; marble (honed sheen, rounded edges) and travertine (matte, open pores) added. `RenderSettings::material` is gone (the material belongs to the document); the frozen v1 renderer used for the split regression test was removed, since the pictures change on purpose.
- **UI**: texture chips under Colour, in the swatch menu, the tile menu and ⋯ › Texture of all colours; textured swatches; Preview › Textures shows which textures are on the board and sets the default.
- **Board pill** (Design and Tiles): Picture on/off (the tiles on the grout alone), grout colour with the usual grouts, textures on/off (also View › Tile textures).
- **Reset** next to Undo/Redo at the top of the Design inspector (it was at the foot of the panel).
- **Tile menu › Selection › Only <colour>**: narrows a selection to the tiles of one colour.
