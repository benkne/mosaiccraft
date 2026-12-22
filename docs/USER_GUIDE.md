# MosaicCraft user guide

[← Back to the README](../README.md)

## The four stages

The work runs through four stages, chosen with the tabs in the middle of the header:

1. **Picture** – import a reference picture, move and resize it on the board, mirror, rotate and enhance its colours.
2. **Design** – lay the tiles. The tools sit in a floating dock at the bottom of the board: **Rows**, **Tiles**, **Guide lines**, **Areas**, **Fill**, **Echo rows**, **Select**, **Hand**, then the eraser, paint brush and eyedropper.
3. **Preview** – the realistic view in light (V).
4. **Tiles** – the tile list for buying, sorting and cutting the pieces (L).

The **inspector** on the left follows the stage and, while designing, the active tool: the essentials first, the rest under a collapsed **More options**. Its **Colour** section holds the current colour with the eyedropper, how new tiles get their colour (One colour, Palette mix, Shades, From picture) and the palette as a grid of swatches (+ adds the current colour, right-click edits or removes a swatch, ⋯ opens palettes and palette tools). The **Board** section (size, grout, export resolution, what is shown, tile summary) sits at the foot of the Design inspector and opens from File › Board settings… or View › Board settings…. The header also holds the menus, undo/redo, the document name with its save state (click to save) and **Export**. Zoom sits in a small pill at the bottom right of the board (with the pointer position in cm), messages appear briefly at the top of the board. The board refits itself when the window changes size.

The look is light: warm paper panels, ink text, a deep teal accent and terracotta for warnings; the board lies on a light grey table with a soft shadow.

## Features in detail

- **Freehand andamento**: drag to draw a row; tesserae are laid along the curve, cut square to its flow, with optional pointed start/end pieces (rows narrow towards a point, like strands of hair).
- **Gold, silver and mirror** tiles: chosen in the colour mixer (click the current colour, right-click a palette swatch, or "Other colour…" in the right-click menu of a tile) and then used like any colour. A palette made from the picture includes them when the picture has a similar colour. Palette mix, "From picture" and picture fills only use the ordinary colours of the palette; special tiles are placed by hand. They reflect the light in the Preview (tilt the board to see it), are listed by name in the tile list and the building guide, and are never merged with a similar colour.
- **Right-click a tile** to change its colour (palette or "Other colour…") or delete it. When the tile is part of a selection, this applies to all selected tiles. Not in the Preview, where the right button tilts the board.
- **Rows laid against their neighbours**: a row drawn alongside one that is already laid settles one gap away from it and keeps the edge facing it straight, so hand-drawn rows lie snug and even. Rows that cross others, or are drawn over tiles already laid, stay as drawn; hold Shift while drawing to switch this off for one row.
- **Eraser and paint brush**: drag across tesserae to remove them (X) or give them the current colour (B); `[` and `]` change the brush size.
- **Precision tessera placement**: the Tiles tool places single pieces; drag to set their direction (T switches between Rows and Tiles).
- **Automatic trim**: where rows meet, pieces are nipped along straight cuts. Either the existing pieces make room for a new row, or the new row fits around them.
- **Curve-based filling**: fill an area (or the whole board) with rows that follow its outline, run straight at any angle, or follow a guide line.
- **Follow the picture (edges first)**: with a reference photo, the Fill tool finds the edges of the picture and lays rows along them first (thin dark lines get one row of narrower pieces along their middle). The areas around are then filled with rows that keep following the edges, or with straight rows. Finally, the gaps where rows meet are closed with pieces cut to fit: triangles, wedges and small polygons. Options: rows along each edge, detail (number of colours), border rows, background style, cut pieces. The button "Close the gaps on the board with cut pieces" (Fill › More options, or Edit › Close the gaps with cut pieces) also works on any existing design. Methods: Hausner 2001 (Simulating Decorative Mosaics), Elber & Wolberg 2003 (Rendering Traditional Mosaics), Di Blasi & Gallo 2005 (Artificial Mosaics), Battiato et al. 2007 (Digital Mosaic Frameworks – An Overview). Try it with `cargo test --release scenario_art -- --ignored --nocapture`; set MOSAIC_PHOTO (and MOSAIC_BOARD_W) to use your own photo.
- **Row and tessera editing** (Select): select rows or single pieces; move, turn, resize, duplicate or delete them; recolour them with the current colour, a palette mix, shades or the picture's colours; drag a row's blue points to reshape it and its tesserae are laid again.
- **Tile size** (default 10 × 10 mm): the size of your stock tiles and the largest piece the design uses. Pieces only vary downwards (smallest size, irregularity); rows on curves and cut pieces are nipped so every piece fits on one stock tile. Gap, smallest size and irregularity are under More options.
- **Reset tiles**: the **Reset** button next to Undo and Redo at the top of the Design inspector (and Edit menu) removes all tiles to start again; the picture, areas and guide lines stay, Ctrl+Z brings the tiles back.
- **Board pill** (top left of the board in Design and Tiles): **Picture** shows or hides the reference picture (also P), so the tiles lie on the grout alone; **Grout** changes the grout colour at once (white, ivory, light grey, grey, anthracite, black or any colour); **Textures** turns the material patterns on and off.
- **Textures**: every colour can have a texture of its own: glass smalti, vitreous glass, glazed ceramic, stone, marble or travertine. Choose it under **Texture of this colour** in the Colour section, by right-clicking a palette swatch, or with "Texture of this colour" in the right-click menu of a tile; ⋯ › Texture of all colours sets the whole palette at once. Colours without one use the mosaic's default texture (Preview › Textures). Shades of a palette colour take its texture. The presets come with theirs: Marble in marble, Byzantine in smalti, Venetian glass in vitreous glass, and Stone & travertine. Each piece shows its own part of the slab (veins, grain, bands and pores, bubbles, flecks) in the Design view and, with relief and gloss, in the Preview.
- **Narrow a selection by colour**: right-click a selected tile, then **Selection › Only …** keeps just the selected tiles of that colour (with their count).
- **No overlapping pieces**: a row that crosses itself or curls tightly trims its later pieces against its earlier ones; reshaping, resizing or moving rows and tiles settles them against their neighbours.
- **Custom colour palettes**: presets, add/edit/remove swatches, a palette made from the picture, and colour sources for new tiles (one colour, palette mix, shades, from picture).
- **Guide lines, areas and mirroring**: guide lines to plan the flow of rows, areas (rectangle, ellipse, polygon, freehand) to fill and trim against, plus left↔right and top↕bottom mirroring (More options of the drawing tools, or the Edit menu).
- **Reference image overlay**: import a PNG or JPEG and adjust its opacity, size and position (drag it; drag its corner to resize). "Hide tiles" on the Picture page shows the picture without the tiles; "Fit board to picture" makes the board exactly the picture's size. A new mosaic starts on the Picture page. A newly imported picture sets the palette to its 12 main colours and new tiles take the picture's colours, matched to them. "Follow the picture" is the default fill.
- **Import colours (JSON)**: File › Import colours, or the palette menu, loads the colours of your tiles; Export saves the palette in the same format:

  ```json
  {
    "format": "mosaiccraft-palette",
    "version": 1,
    "name": "My glass tiles",
    "colors": [
      { "hex": "#3d6b55", "name": "Jade", "code": "G-112", "texture": "smalti" },
      { "rgb": [200, 120, 40], "name": "Amber" },
      "#f4efe6"
    ],
    "texture": "marble"
  }
  ```

  Each colour is a hex string or an object with `hex` or `rgb` and optional `name`, `code` (shown when you hover a swatch) and `texture`. A `texture` next to `colors` applies to every colour without its own. Textures: `smalti`, `vitreous_glass`, `ceramic`, `stone`, `marble`, `travertine`. A plain array of colours works too.
- **Echo rows**: add rows that follow a picked row's curve, on either or both sides.
- **Reference picture adjustments** (Picture stage): mirror ↔ / ↕, rotate in 90° steps (keeps the centre, swaps the proportions), and colour enhancement: Auto (levels + a little saturation), brightness, contrast, saturation, vibrance, warmth, tint, gamma and sharpen. Photo colours, the eyedropper and "Follow the picture" all use the adjusted picture.
- **Realistic view** (Preview stage, V): the mosaic rendered with the texture of each colour (glass smalti, vitreous glass, glazed ceramic, stone, marble, travertine: patterns, gloss and edges of their own), bevelled tile edges, slight unevenness, specular glints, grout depth with cast shadows, and light from a set angle (presets: Window, Overhead, Raking, Gallery, or drag the light dial). Renders in the background; "Realistic picture (PNG)…" in the Export menu.
  Right-drag the board to tilt it in your hands (up to 55° each way, double right-click or "Straighten" lays it flat): it is drawn in perspective while the light stays fixed in the room, so highlights, glints and shadows move as you turn it.
- **Tile list** (Tiles stage, L): every piece grouped by colour and shape – full tiles, cut rectangles, angled cuts, wedges, corner cuts, triangles, pointed tips, polygons, small pieces – with counts, median size, stock size and how many stock tiles to buy per colour. Similar colours are merged (adjustable ΔE tolerance). Tick groups off as prepared, click a group to select its pieces on the board, copy as a table, export CSV or a printable SVG sheet.
- **Building guide (PDF)** (Tiles stage, or Export menu): an A4 document to lay the mosaic from. Page 1 shows the whole mosaic under a grid; the number in each field is the page that shows it. Then come the colours, each with a letter and the stock tiles to prepare, and a table with the tiles of each colour for every page. The layout pages follow, with every tile at **actual size** (or **half size**) marked with its colour letter. A tile on a grid line belongs to the page that holds its centre; the neighbouring page shows it pale. Print at 100 %, not "fit to page", and check the 5 cm bar at the foot of each layout page. Similar colours are merged as in the tile list.
- Undo/redo, rulers in cm, zoom/pan, `.mosaic` files (JSON), automatic session restore, export to PNG (at a chosen DPI), SVG, and an SVG outline "cartoon" for printing.

## Keyboard shortcuts

| Keys | Action |
| --- | --- |
| R (or D) / T | Rows / Tiles (T again: back to Rows) |
| G / A / F | Guide lines / Areas / Fill |
| E / S / H | Echo rows / Select / Hand |
| V | Design ↔ Preview (realistic view) |
| L | Tiles stage (tile list) and back |
| I (or Alt+click) | Eyedropper |
| P | Show / hide the reference picture |
| X / B | Eraser / paint brush (Esc to stop), `[` `]` brush size |
| , / . | Smaller / larger tiles for new rows |
| Shift while drawing | Draw a row exactly where you drag |
| Space + drag, middle mouse | Pan |
| Mouse wheel, + / − | Zoom |
| Ctrl+0 | Fit to window |
| Ctrl+Z / Ctrl+Y | Undo / redo |
| Ctrl+S / Ctrl+O / Ctrl+N | Save / open / new |
| Ctrl+E | Export picture (PNG) |
| Ctrl+D, Del, Ctrl+A | Duplicate, delete, select all |
| Arrows (Shift = 1 cm) | Nudge the selection |
| Enter / double-click | Close a polygon area |
| Esc | Cancel, put the brush away, deselect |
