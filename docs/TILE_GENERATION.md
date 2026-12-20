# Tile (tessera) generation in MosaicCraft

This document explains how MosaicCraft turns paths, shapes and a reference photo into
tesserae (the individual mosaic pieces). It is written from the code, for developers who will
extend it. Every claim cites `file:line`. The code it covers is:

- `src/model.rs`: the document model, the row-laying engine (`lay_along`), trimming, carving,
  hugging neighbours, the simple fills and colour sources.
- `src/artfill.rs`: the "Follow the picture (edges first)" fill, and filling gaps with cut pieces.
- `src/geom.rs`: the 2D geometry helpers both of them use.

Line numbers are for the versions of these files current when this was written. If they drift,
search for the function name in the index at the end.

---

## 1. Overview

The engine has two layers, and they are kept separate on purpose:

1. **Path planners** decide *where rows go*. Each returns a list of `(polyline, closed)` pairs and
   never creates a tessera itself. They are `contour_paths`, `linear_paths`, `guide_paths`,
   `parallel_paths` (`model.rs:1571-1725`) and `artfill::plan` (`artfill.rs:598`). The comment at
   `model.rs:1532-1533` states the split: "Fills and generators: they compute row paths, the
   document lays the tesserae."
2. **The laying engine** turns one path into tesserae. `Document::add_row` (`model.rs:598`) stores
   a `Row`, and `Document::regenerate` (`model.rs:741`) does the work:
   - `lay_along` cuts the path into pieces (`model.rs:1325`);
   - the pieces are clipped to the row's shape;
   - each piece is trimmed against the pieces laid before it (`trim_against`, `model.rs:1453`);
   - the pieces are coloured.

The order of rows is what makes this work. **A row laid earlier always wins.** Later rows are cut
back so they do not overlap it, the way a mosaicist sets key lines first and nips the following
pieces to fit. The edges-first fill builds on this. It plans rows so that the most important ones
come first (frame, thin dark lines, rows along edges, then the background), lays them in that
order, and closes the leftover gaps with pieces cut to fit (`Document::fill_gaps`,
`artfill.rs:952`).

### Pipeline

```mermaid
flowchart TD
    subgraph Input
        S[Freehand stroke] --> SC[stroke_ctrl<br/>resample, smooth, simplify]
        SC --> HUG{hug?}
        HUG -- yes --> HS[hug_stroke / hug_path<br/>sit one gap from the neighbour,<br/>set anchor side]
        HUG -- no --> AR
        HS --> AR
        F[Fill: Contour / Linear / Guide] --> PP[contour_paths / linear_paths / guide_paths]
        G[Parallel rows generator] --> PAR[parallel_paths]
        A[Fill: Follow the picture] --> PLAN[artfill::plan]
        PP --> AR
        PAR --> AR
        PLAN --> AR
    end
    AR[Document::add_row] --> RG[Document::regenerate]
    subgraph regenerate
        RG --> LA[lay_along<br/>piece lengths, widths, perpendicular cuts, tapers]
        LA --> CL[clip to shape<br/>keep a piece only if more than 20% of it survives]
        CL --> TR[auto trim against earlier rows<br/>trim_against]
        TR --> COL[colours per slot<br/>photo average, optional palette snap]
    end
    COL --> DONE[(Row.tesserae)]
    AR -. draw over .-> CA[carve_around<br/>cut OLDER rows instead]
    A --> POST[remove slivers] --> FG[fill_gaps<br/>Voronoi groups, hull, inset, few_sides, trim]
    FG --> ACR[add_cut_row<br/>RowKind::Cut]
```

The edges-first planner on its own (section 8):

```
photo ──► 1 sample on grid (Lab) ──► 2 k-means + majority filter + merge small areas
      ──► 3 find thin lines ──► Zhang-Suen thinning ──► trace ──► line rows (narrow pieces)
      ──► 4 distance transforms (edges, line skeletons) ──► combined, blurred distance field
      ──► 5 iso-lines at 0.5, 1.5, … pitches ──► outline rows (split at corners)
      ──► 6 frame rows (contour_paths) + background: Echo (blurred iso-lines) | Straight
      ──► ArtPlan { rows, widths }  (in laying order: frame, lines, outlines, background)
```

---

## 2. Data model

| Type | Where | What it holds |
|---|---|---|
| `V2`, `Bounds` | `geom.rs:8`, `geom.rs:80` | 2D point/vector in **millimetres** (`geom.rs:2`), and an axis-aligned box. |
| `Rgb` | `model.rs:7` | 8-bit colour. `shade` (`model.rs:15`) lightens or darkens by a factor. |
| `Rng` | `model.rs:30` | SplitMix64. Deterministic, so the same seed always gives the same row. |
| `RowParams` | `model.rs:259` | How pieces are cut and laid (see below). |
| `Tessera` | `model.rs:317` | `poly: Vec<V2>`, always convex once laid, and `slot`, an index into the row's colour list. |
| `RowKind` | `model.rs:324` | `Stroke` (spline through control points), `Polyline`, `Single` (one rectangle), `Cut` (pieces cut to fit, kept as they are). |
| `Row` | `model.rs:337` | `ctrl`, `closed`, `params`, `seed`, `colors`, `base_color`, `tesserae`, `clip` (shape id, `u64::MAX` = board), `baked`, `photo_snap`. |
| `Document` | `model.rs:448` | Rows (laying order = `Vec` order), shapes, guides, palette, reference image, and `photo: Option<Arc<PhotoPixels>>` (not saved, `model.rs:463`). |
| `ColorSource` | `model.rs:530` | How new pieces are coloured: mode, base colour, palette, photo, snap to palette. |
| `ArtOptions` | `artfill.rs:44` | Options of the edges-first fill. |

### `RowParams` (defaults at `model.rs:281-298`)

| Field | Default | Meaning |
|---|---|---|
| `length` | 12.0 mm | Nominal piece length along the row. |
| `width` | 10.0 mm | Nominal piece width across the row. |
| `gap` | 1.5 mm | Grout joint. |
| `length_min` / `length_max` | 8 / 16 mm | Limits for random lengths. |
| `width_min` / `width_max` | 7 / 13 mm | Limits for random widths. |
| `irregularity` | 0.25 | 0..1. How far each piece may move from nominal towards min or max. |
| `taper_start` / `taper_end` | false | The row narrows to a point at that end. |
| `auto_trim` | true | Trim against earlier rows during `regenerate`. |
| `anchor` | 0.0 | +1 keeps the left edge straight, -1 the right edge, 0 centres the width variation (`model.rs:275-278`). |

`spacing()` = `width + gap` (`model.rs:301`) is the distance between row centre lines. The
edges-first code calls this the *pitch* (`artfill.rs:602`). `clamp()` (`model.rs:304`) keeps the
values consistent.

### Row path

`Row::path` (`model.rs:357`):

- `Stroke` rows become a Catmull-Rom spline with 8 samples per segment (`geom.rs:291`). For a
  closed stroke the first control point is appended again.
- `Polyline`, `Single` and `Cut` rows use the control points as they are.

### Flags that control regeneration

- `baked = true` means the pieces were changed by hand (brush, carve, clear, sliver removal).
  `regenerate_all` and `regenerate_after` skip baked rows (`model.rs:837-857`), so that work is
  not lost.
- `photo_snap = Some(snap)` means the row takes its colours from the photo, and every
  `regenerate` reads them again (`model.rs:804-818`). Painting a piece by hand clears it
  (`model.rs:714`).
- Colours live in `Row.colors[slot]`. A piece's slot is its index along the row in `lay_along`
  (`model.rs:1443`), so after the row is laid again, the same pieces keep their colours even if
  some were trimmed away.

---

## 3. Laying tiles along a path: `lay_along` (`model.rs:1325-1447`)

This is the core of freehand *andamento* (the flow of the rows).

### Step 1: resample and parametrise by arc length

- The path is resampled every **0.5 mm** (`geom::resample`, `geom.rs:213`). It is wrapped in an
  `Arc` that stores the cumulative arc length `s` of each point (`model.rs:1271-1322`).
- `Arc::at(s)` interpolates linearly, using a binary search on `s`.
- `Arc::tangent(s)` takes the chord over a window of **±1.5 mm** (`model.rs:1311-1321`). Small
  wiggles therefore do not tilt the cuts. For closed rows the window wraps around.
- A path shorter than `0.5·min(length_min, length)` produces nothing (`model.rs:1332`).

### Step 2: piece lengths with irregularity (`model.rs:1336-1361`)

For each piece, the code draws `jit = rng.sym()·irregularity`, a value in [-irr, irr). The piece
length interpolates **asymmetrically**:

- if `jit >= 0`: `length + (length_max − length)·jit`
- else: `length + (length − length_min)·jit`

Each piece then gets `gap` added. Pieces are added while
`acc + l <= total + l/2`. A row may therefore overshoot by up to half a piece, so it never ends
with a stub. Every length is then scaled by `target/acc`:

- open rows: `target = total + gap` (the last piece ends exactly at the path end);
- closed rows: `target = total` (the last joint meets the first piece).

There is a safety cap of 20 000 pieces. If no piece fits, a single piece covers the whole path.

### Step 3: piece widths

`jw = rng.sym()·irregularity` changes the width towards `width_max` or `width_min`, but only by
**half** as much as the length (`model.rs:1371-1376`).

### Step 4: perpendicular cuts and the outline

Piece `i` covers the arc interval `[a, b]` with `b = a + l − gap` (`model.rs:1368-1370`). Its
outline is built from:

- the points `pa = at(a)` and `pb = at(b)`, offset along the local normals `na` and `nb` (the left
  perpendicular of the tangent, `geom.rs:36`). **Both cut faces are therefore perpendicular to the
  local flow.**
- a middle point `pm`, added when the path bends more than `0.08·w` between `pa` and `pb`
  (`model.rs:1418-1427`). Without it, long pieces on tight curves would cut the corner.
- the `convex_hull` of all these points (`model.rs:1440-1441`, hull at `model.rs:1506`, monotone
  chain). The comment says why: "Real tesserae are cut with straight edges".

Pieces with area ≤ 0.5 mm² are dropped.

Because each cut is perpendicular to its own end of the piece, the joint between two pieces on a
curve is a narrow **wedge**: `gap` wide on the centre line, wider on the outside of the curve,
narrower on the inside. Real mosaics look like this too, unless pieces are cut as trapezoids.

### Step 5: anchor (which edge stays straight)

The closure `halves(f)` (`model.rs:1392-1403`) splits the width `w·f` into a left half and a right
half:

- `anchor > 0`: the left half stays at the nominal `width·f/2` (capped at 0.9 of the piece width)
  and the right half takes the rest, so the left edge is straight.
- `anchor < 0`: the same, mirrored.
- `anchor == 0`: the width is split evenly.

This is what lets a row laid against a neighbour keep a clean joint on the side that faces it
(section 5).

### Step 6: tapers (pointed ends)

`narrow(j)` (`model.rs:1381-1390`) scales the width by the number of joints `j` from a tapered end:

| Joints from the tapered end | Width factor |
|---|---|
| 0 or 1 | 0.62 |
| 2 | 0.80 |
| 3 | 0.93 |
| 4 or more | 1.00 |

It is applied separately at the start and the end of each piece, so pieces become trapezoids. The
very first piece of a `taper_start` row starts at the single point `pa` instead of two corners,
which makes it a **triangle** (`model.rs:1413-1417`). The same happens at the end with `taper_end`
(`model.rs:1428-1433`). The test `taper_makes_triangle` (`model.rs:1863`) checks this. Closed rows
never taper.

### Single tesserae

`RowKind::Single` skips `lay_along` and uses `single_tessera` (`model.rs:1255`): one
`length × width` rectangle centred on `ctrl[0]`, pointing towards `ctrl[1]`.

### Freehand strokes: `stroke_ctrl` (`model.rs:1241`)

Raw pointer samples become control points in four steps:

1. Resample at `clamp(2 px in mm, 0.2, 1.0)` mm.
2. Laplacian-smooth 6 times (`geom::smooth`, `geom.rs:242`, end points fixed).
3. Ramer-Douglas-Peucker simplification with `eps = clamp(1.5 px in mm, 0.2, 1.5)`
   (`geom::simplify`, `geom.rs:263`).
4. If only two points remain from a long stroke, add the middle point back.

The tolerances shrink as the user zooms in, so fine detail drawn close up (curls, eyelids) is kept.

---

## 4. Trimming and carving

### 4.1 Clip to the shape (`model.rs:753-774`)

A row with a `clip` (a shape id, or `u64::MAX` for the board) intersects every piece with the shape
polygon using `clip_by_convex(&shape, &piece)`. This is Sutherland-Hodgman (`geom.rs:346`), and the
*piece* is the convex clipper, so the shape may be concave. A piece survives only if more than
**20%** of its area remains. `Cut` rows are never clipped: their pieces already fit.

### 4.2 Automatic trim against earlier rows (`model.rs:776-800`, `trim_against` at `model.rs:1453`)

When `auto_trim` is on (and the row is not `Single` or `Cut`):

1. Collect candidates: the convex hulls of all pieces of **earlier rows** (`rows[..idx]`) whose
   bounds touch the new row's bounds grown by `gap + 0.5`.
2. For each new piece, `trim_against` visits every candidate whose bounds, grown by `gap`, overlap
   the piece. The pair counts as **touching** if any of these is true (`model.rs:1465`):
   - they overlap by more than 0.01 mm²;
   - a vertex of the piece lies inside the earlier hull;
   - a vertex of the piece is closer than `gap/2` to the earlier hull.
3. For a touching pair, it tries every edge of the earlier hull, offset outwards by `gap`, as a
   cutting line. It keeps the half-plane cut that leaves **the most material**
   (`model.rs:1469-1494`, `geom::clip_half_plane` at `geom.rs:393`). One straight cut per
   neighbour is how a mosaicist nips a piece.
4. A piece is dropped once less than `MIN_KEEP` = **12%** of its original area remains
   (`model.rs:1450`).

The cuts always follow the earlier piece's edges, so the joint between the two pieces is a
parallel band exactly `gap` wide.

### 4.3 Carving older rows instead: `carve_around` (`model.rs:627-655`)

"Draw over" mode works the other way round (`app.rs:473-477`). The new row is laid with
`auto_trim = false`, and then **every other row** that touches it is trimmed against the new row's
hulls with the same `trim_against`. Rows whose pieces changed are marked `baked`, and rows left
empty are removed. The test is `new_row_carves_existing_ones` (`model.rs:1816`).

### 4.4 Keeping later rows consistent

- `regenerate_after(idx)` (`model.rs:847`) lays again the later, non-baked, auto-trimmed rows that
  overlap an edited row, so their trims follow the edit.
- `regenerate_all` (`model.rs:837`) lays every non-baked row again in order (the "Trim" command).

---

## 5. Hugging neighbours: `hug_path` (`model.rs:969-1196`)

When a stroke is drawn next to existing rows, `Document::hug_stroke` (`model.rs:1216`) moves it so
it sits **one gap away** from its neighbour, and returns which side the neighbour is on. The caller
puts that side into `params.anchor` (`canvas.rs:632-643`), so the edge that faces the neighbour
stays straight (section 3, step 5).

### Inputs

- `RowLine::of(row)` (`model.rs:911`) gives each nearby row's centre line, resampled at 1 mm, with:
  - tangents;
  - `half_left` and `half_right`: how far its pieces reach on each side. The free side of an
    anchored row is estimated a little wider: `+ (width_max − width)·irr·0.25`.
  - a `widths` profile that mirrors the tapering in `lay_along`. It is measured by arc length in
    piece lengths, not by joints, so it is an approximation (`model.rs:931-959`).
- `TileGrid` (`model.rs:861`): a spatial hash of piece hulls with 12 mm cells, built by
  `tile_grid_near` (`model.rs:1200`). It answers "is there really a piece here?".

### Algorithm

1. **Resample** the new path at 1 mm. Take normals from a copy smoothed 4 times, so hand tremor
   does not swing them (`model.rs:974-981`).
2. **Distances.**
   - Target: `want = width/2 + gap` from the neighbour's facing edge.
   - Search distance: `reach = want + 0.9·width`.
   - The neighbours' centre-line points go into hash buckets (`model.rs:987-995`).
3. **Find the nearest neighbour point.** For each point of the new row, find the nearest point of
   each neighbour within `look`. Only neighbours **running alongside** count:
   `|tangent · tangent| ≥ 0.86`, about 30°. Rows that are crossed are ignored (`model.rs:1023-1026`).
4. **Pick the side by majority vote** of the clamped lateral offsets, per neighbour
   (`model.rs:1033-1036`). A stretch drawn on top of the neighbour is then still pushed out to the
   correct side.
5. **Signed distance to the facing edge**, `d = m·lateral − half`. A reading is skipped when:
   - the neighbour is tapered at that point (`widths < 0.97`);
   - `d` is out of range;
   - none of 5 probes along the neighbour hits a real piece in `TileGrid`, i.e. the pieces were cut
     away or erased (`model.rs:1043-1062`).

   Distances are kept separately for the left and right side of the new row.
6. **Reject crossings and touches** (`model.rs:1064-1098`):
   - readings whose distance changes by more than 1.1 mm over ±2 samples are dropped, because the
     row is crossing the neighbour, not running alongside it;
   - runs shorter than 5 samples are dropped, because those are the corner of a single piece.
7. **Offset per point** (`model.rs:1101-1132`):
   - **Neighbours on both sides and too narrow a channel**: centre the row between them,
     `(l − r)/2`.
   - **Otherwise**: pull towards the nearer side by `(d − want)`. The pull fades to zero between
     `full = want + 0.4·width` and `reach`, so a row drawn gradually away from its neighbour leaves
     it gradually.
   - The offset is clamped to ±1.3·width.
8. **Clean up the offsets** (`model.rs:1137-1186`):
   - a median of 5 removes single odd readings (for example a joint between the neighbour's
     pieces);
   - 4 Laplacian passes along the hugging stretches;
   - stretches between hugging parts are bridged with a smoothstep, and the parts before the first
     and after the last hug are moved rigidly with it.
9. **Result** (`model.rs:1187-1195`):
   - the moved points;
   - `side = ±1` if one side dominates by more than 3:1, otherwise 0;
   - `share` = the fraction of points that hug a neighbour.

`hug_stroke` simplifies the result back to control points with
`eps = clamp(0.2·gap, 0.08, 0.3)` (`model.rs:1231`). That keeps the snug fit but leaves few enough
points to reshape by hand.

Tests: `new_row_settles_one_gap_from_its_neighbour`, `crossing_row_is_not_bent` and
`anchored_row_keeps_one_edge_straight` (`model.rs:1902-1945`).

---

## 6. Fill modes

`FillMode` (`model.rs:1536-1554`) is the "Fill" option in the UI:

| Label | Variant | Planner |
|---|---|---|
| Follow the picture (edges first) | `FollowPicture` | `Document::art_fill` (sections 8 and 9) |
| Follow the outline | `Contour` | `contour_paths` |
| Straight rows | `Linear` | `linear_paths` |
| Follow a guide curve | `FollowGuide` | `guide_paths` |

The UI (`app.rs:1039-1091`) runs the chosen planner. It then calls `add_row(RowKind::Polyline, …,
Some(clip))` for each path, with tapers switched off, so every row is clipped to the area and
trimmed against the rows before it.

### 6.1 `contour_paths`: follow the outline (opus vermiculatum) (`model.rs:1571-1608`)

1. Resample the outline at 1 mm. Find which side is "inward" with `inward_sign`, which tests about
   12 probes 0.5 mm along the normal (`model.rs:1556`).
2. Row `k` is the outline offset inwards by `d = width/2 + gap/2 + k·spacing`. The outer edge of
   the first row is therefore `gap/2` from the outline. `offset_polyline` (`geom.rs:339`) is a
   simple per-vertex normal offset that does **not** remove self-intersections.
3. Self-intersections and folds are removed afterwards. `split_runs` (`geom.rs:502`) keeps only
   points that are inside the shape and at least `0.92·d` from the outline. A loop stays closed
   only if every point survives.
4. Each run is smoothed 4 times and simplified (eps 0.15). Runs shorter than `max(length, 2)` are
   dropped.
5. Stop when a level produces no run, or after `min(max_rows, 400)` rows.

### 6.2 `linear_paths`: straight rows (opus regulatum) (`model.rs:1611-1631`)

- Parallel lines at `angle_deg`, `spacing` apart, cover the shape's bounding circle.
- Each line is split into the runs inside the shape.
- Each run is **extended by one piece length** past both ends, so that clipping to the shape
  (section 4.1) cuts the end pieces exactly at the outline.

### 6.3 `guide_paths`: rows parallel to a guide curve (`model.rs:1634-1677`)

1. The guide is extended straight at both ends by the area's diagonal, then resampled and smoothed
   3 times.
2. Offsets `k·spacing` are taken on both sides. Self-intersections are removed with the same rule
   as 6.1 (keep points at least `0.92·|d|` from the base curve).
3. A side stops when no point of an offset lies inside the shape any more, or after 400 rows.

### 6.4 `parallel_paths`: generator next to an existing row (`model.rs:1687-1725`)

- `count` offsets on the left, the right or both sides, optionally limited to a polygon.
- A closed base stays closed only if the whole offset survived. The check is
  `runs[0].len() > off.len()`, because `split_runs` re-appends the first point when nothing was
  dropped.

The UI calls it at `app.rs:997`.

---

## 7. Colour assignment

### 7.1 Sources (`ColorSource::pick_for`, `model.rs:548`)

| Mode | Colour of a new piece |
|---|---|
| `Manual` | `base` |
| `Random` | A uniformly random palette entry. |
| `Shades` | `base.shade(±0.12)`: random lighter or darker. |
| `Photo` | `PhotoPixels::average` over the piece outline. Snapped to the nearest palette colour if `snap` is on. |

### 7.2 Photo sampling (`model.rs:103-194`)

- `PhotoPixels::at` maps a board point to a pixel. The reference image has a top-left `offset` and
  a `width_mm`; its height follows the pixel aspect ratio. Lookup is **nearest pixel**, with no
  interpolation.
- `average(poly)` (`model.rs:132`) samples a **7×7 grid** over the piece's bounding box. It keeps
  the samples inside the polygon and averages them as `sqrt(mean(v²))`. That approximates averaging
  in linear light with gamma 2.0, not the exact sRGB curve, so dark and bright details mix like
  paint. Very thin pieces with no sample inside fall back to the centroid pixel.
- `around` (`model.rs:169`) is the eyedropper: the same average over a 12-gon.

### 7.3 Palette snapping

`nearest_in_palette` (`model.rs:93`) returns the palette colour with the smallest squared distance
in CIE L\*a\*b\* (ΔE76). The conversion `to_lab` (`model.rs:74`) uses sRGB to XYZ with D65. "Snap"
means the photo colours become the tesserae you actually own.

### 7.4 Palette from the photo: `main_colors` and `kmeans_colors` (`model.rs:175`, `model.rs:197`)

1. About 6000 photo pixels that lie on the board are sampled on a regular stride.
2. `kmeans_colors` runs k-means in Lab:
   - **farthest-point seeding** starting from the middle sample, which stops early when two
     centres would coincide;
   - **12 Lloyd iterations**.
3. For each centre it reports the **real sample nearest to it**, so every colour actually occurs in
   the photo. The result is sorted light to dark.

The UI calls it at `app.rs:429`. The test is `palette_from_photo_finds_both_colours`
(`model.rs:1777`).

### 7.5 Colours during `regenerate` (`model.rs:802-831`)

- **Photo rows** (`photo_snap = Some`): every slot is read again from where its piece lies now,
  using `average` and an optional snap. Moving a row and laying it again changes its colours
  (test `photo_colours_follow_the_picture`, `model.rs:1752`).
- **Other rows**: existing slot colours are kept. New slots are filled from `colors`, or from the
  base colour if no source is given. The colour generator is seeded with `seed ^ 0xC0105` and
  advanced past the existing slots, so colours are reproducible and adding pieces does not reshuffle
  old ones.
- **Cut rows** get a slot per piece (`add_cut_row`, `model.rs:658`). Their shapes are never laid
  again; only their colours are re-read (`model.rs:748-749`).

---

## 8. The edges-first fill: `artfill::plan` (`artfill.rs:598-847`)

The entry point is `Document::art_fill` (`artfill.rs:1039`), called from the UI at `app.rs:1114`.
It needs a reference photo. The module header (`artfill.rs:1-17`) cites the four papers.

### 8.0 Options and their defaults

`ArtOptions::default()` is at `artfill.rs:58-62`.

| Option | Default | Effect |
|---|---|---|
| `outline_rows` | 2 | Rows laid along each edge before the background. |
| `colors` | 8 | Number of k-means colours used to find edges, clamped to 2..32 (`artfill.rs:634`). |
| `background` | `Echo` | `Echo` = keep following the edges; `Straight` = straight rows at `angle`. |
| `angle` | 0° | Direction of the straight background rows. |
| `frame_rows` | 1 | Rows along the outline of the area. |
| `cut_pieces` | true | Close the gaps with pieces cut to fit. |

### 8.1 Stage 1: sample the photo on a grid (`artfill.rs:599-628`)

- `Grid::over` (`artfill.rs:88`) builds a regular grid over the area's bounds.
  - Cell size `r0 = clamp(width/5, 0.4, 3.0)` mm, so a 10 mm piece gives 2 mm cells.
  - `r` grows by ×1.15 until the grid has at most **1.2 M cells**.
- `mask[k]` marks the cells inside the area polygon.
- Each cell's colour is the average of a **3×3 pattern** of photo samples at `±0.33·r`, averaged in
  sRGB and then converted to Lab. Cells with no photo under them are left empty.

### 8.2 Stage 2: reduce to a few colour areas (`artfill.rs:630-698`)

1. **k-means in Lab** (`kmeans`, `artfill.rs:286`) on at most about 30 000 cells (stride sampling).
   - Seeding is farthest-point, with an incrementally updated nearest-centre distance. It stops
     early when the farthest sample is closer than ΔE 2 (`d² < 4`) to all centres.
   - Then **10 Lloyd iterations**.
   - Cells with no photo get an extra label, `no_photo`.
2. **Majority filter**: 2 passes over each cell's 3×3 neighbourhood, which removes speckles and
   rough borders (`artfill.rs:643-667`).
3. **Merge small areas**. Connected areas (`components`, 4-neighbourhood, `artfill.rs:254`) smaller
   than `max(0.8·length·width / r², 4)` cells are smaller than a tessera and cannot be shown. Each
   one takes the label of the neighbour it shares the most border with. Up to 5 passes
   (`artfill.rs:668-698`).

### 8.3 Stage 3: thin lines become one row of narrow pieces (`artfill.rs:700-762`)

This implements "thin dark lines get one row of narrower pieces".

1. **Boundary cells**: cells with a 4-neighbour of a different label. `d_all` is the exact
   Euclidean distance transform to them (`edt`, `artfill.rs:146`; Felzenszwalb and Huttenlocher's
   separable lower-envelope algorithm, `artfill.rs:151-212`).
2. **Measure each area**:
   - thickness `thick = 2·max(d_all)·r + r` (twice the largest inscribed radius);
   - length `≈ area / thick`.
3. **An area is a line** when all of these hold:
   - `thick ≤ 1.3·pitch` (pitch = `width + gap`);
   - `thick ≥ 0.3·width_min`;
   - `length ≥ 2·length`;
   - it is **darker than every neighbouring area by more than 4 L\*, or lighter than every one by
     more than 4 L\*** (`artfill.rs:713-728`).
4. **Skeletonise** the line areas with **Zhang-Suen thinning** (`thin`, `artfill.rs:332`) after
   clearing the grid border. **Trace** the skeleton into chains of cells (`trace`,
   `artfill.rs:371`). Tracing starts from end points (8-degree 1), then from any remaining cell,
   walking both ways from each start. 4-neighbours are preferred so lines do not cut corners
   (`artfill.rs:131`). A chain is closed if its ends are 8-adjacent and it has more than 8 cells.
5. **Make line rows**:
   - chains shorter than `max(1.5·length, 2·width)` are skipped;
   - the rest go through `finish` (section 8.6);
   - row width = `clamp(thick, min_lw, width)` with `min_lw = min(max(0.5·width_min, 2.5), width)`.
     Fine lines use halved tesserae.
6. **Record seeds** for the next stage. Every skeleton cell becomes a seed, with offset
   `seed_off = line_width/2 + gap/2`. The line's area is flagged `has_row`.

### 8.4 Stage 4: the distance field (`artfill.rs:764-795`)

Two distance transforms are combined:

- `de`: distance to **edge seeds**. These are boundary cells between two areas, excluding line
  areas that got a row. The field value is `(de + 0.5)·r`: the edge lies half a cell beyond the
  centre of the boundary cell.
- `ds`, with its nearest seed (`edt_nearest`): distance to the **line skeletons**, **minus that
  line's half width plus half a gap**. The rows next to a line therefore start where the line's own
  row ends, whatever width that row has.

`dist = max(0, min(e, s))`. Cells outside the area are `NaN`, which marching squares treats as
outside. A light 3×3 blur, with the centre counted twice, rounds off grid steps. `max_d` is the
largest value in the field.

### 8.5 Stage 5: outline rows from iso-lines (`artfill.rs:797-805`)

For `k < outline_rows`, take the level line `dist = (k + 0.5)·pitch`. The first row's centre is half
a pitch from the edge, and the rows after it are one pitch apart.

`iso_lines` (`artfill.rs:408`) is marching squares between cell centres:

- crossings are interpolated linearly along cell edges;
- saddle cells are resolved with the cell mean;
- segments are joined into chains through an adjacency map keyed by edge id. Open chains are traced
  from their ends first, then the loops.

Each level then goes through `finish`.

### 8.6 `finish`: smooth, split at corners, order (`artfill.rs:568-595`)

1. Resample at 1 mm and smooth 4 times.
2. **Split at corners** with `split_corners` (`artfill.rs:506`).
   - The turning angle at each point is measured between chords `h` points back and `h` forward,
     with `h = max(0.45·length, 3)` samples (1 mm each).
   - Local maxima above **0.9 rad (about 52°)** are corners.
   - A mosaicist starts a new row at a corner instead of bending pieces round it. A split closed
     loop becomes open pieces.
3. Drop parts that are too short: closed parts under `2.5·length`, open parts under
   `max(0.8·length, width)`. Simplify the rest (eps 0.15).
4. **Sort the parts of this call longest first.** Long rows keep their pieces whole, and short ones
   are trimmed against them (`artfill.rs:592-594`).

### 8.7 Stage 6: frame, then background (`artfill.rs:807-846`)

The order of the plan, which is also the laying order and so decides which rows win:

1. **Frame**: `contour_paths(poly, p, frame_rows)` along the area's outline.
2. **Line rows** (8.3), with their narrow widths.
3. **Outline rows** (8.5).
4. **Background**:
   - `Echo`: iso-lines at `(k + 0.5)·pitch` for `k = outline_rows, …` until `max_d` (at most 2000
     levels). Each level uses a field blurred with `blur_field` (`artfill.rs:215`), a separable
     2-pass box filter that ignores NaN and FAR cells. Its radius grows by `0.3·pitch` per step,
     up to `2.5·pitch`. Rows far from the edges therefore calm down instead of copying every
     wiggle.
   - `Straight`: `linear_paths` at `angle`, split where `dist ≥ (outline_rows + 0.5)·pitch −
     0.3·width`, so straight rows stop at the outline rows. Runs shorter than `max(0.8·length,
     width)` are dropped.

`ArtPlan.widths` gives a piece width for each row: the line width for line rows, `width` for every
other row.

### 8.8 `Document::art_fill`: lay the plan (`artfill.rs:1039-1077`)

1. Base parameters: `taper_* = false`, `anchor = 0`, `auto_trim = true`.
2. For a line row (`w < width`), set `width = width_min = width_max = w`. Fine lines are laid with
   narrow pieces of even width (`artfill.rs:1052-1058`).
3. Call `add_row(RowKind::Polyline, path, closed, rp, Some(clip), src)` for each row, in plan
   order, so each row is clipped and trimmed against everything laid before it.
4. **Remove slivers.** In the new rows, pieces narrower than `min(max(0.3·width_min, 1), 0.6·width)`
   (by `convex_width`, `artfill.rs:850`) or with area under `0.22·length·width` are removed. The
   row is marked `baked` so a later "Trim" does not bring them back (`artfill.rs:1063-1074`).
5. If `cut_pieces` is on, run `fill_gaps(poly, …)`.
6. Return an `ArtReport`: rows, tiles, cut pieces and time in ms.

---

## 9. Gap filling with cut pieces: `Document::fill_gaps` (`artfill.rs:952-1035`)

This also runs on its own from the UI (`app.rs:1129-1147`, whole board).

1. **Rasterise the free space** on a finer grid:
   - cell size `clamp(width/10, 0.3, 1.0)` mm, at most 3 M cells;
   - a cell is free if it is inside the area and its centre is at least
     `thr = gap/2 + cell/2` from every existing piece's hull;
   - all existing hulls also go into a spatial hash, `Near` (`artfill.rs:917`, cell
     `max(1.5·length, 8)` mm).
2. **Find the gaps.** Connected free areas are found with `components`. Their thickness is twice
   the largest inscribed radius, from an EDT of the occupied cells. A gap is skipped when:
   - its area is below `0.06·length·width`, or
   - its thickness is below `max(0.28·width_min, 1.2)`.

   Those stay as grout.
3. **Split each gap** into `round(area / target)` compact groups, with
   `target = 0.75·length·width`. `voronoi_groups` (`artfill.rs:1081`) runs **Lloyd relaxation of a
   Voronoi partition**: random seeds, 8 iterations, nearest-seed search in a bucket grid.
4. **Turn each group into a piece:**
   1. take the convex hull of its cell squares;
   2. `inset_convex` by `gap/2` (`artfill.rs:869`; half-plane clips on every edge);
   3. `few_sides(piece, 0.07, 6)` (`artfill.rs:889`): repeatedly cut off the vertex whose removal
      loses the least area. It continues while the piece has more than 6 sides, or while the total
      loss stays within 7%. Real pieces have 3 to 6 straight sides, and **a wedge-shaped gap ends
      up as a triangle**;
   4. `trim_against` the nearby hulls from `Near`, which also include the cut pieces already added;
   5. drop the piece if it is too small or too thin;
   6. otherwise add it to `Near`.
5. **Store the pieces.** Each gap's pieces become one `RowKind::Cut` row via `add_cut_row`, which
   colours them with the same `ColorSource`.

Triangles, wedges and small polygons are **not** separate templates. They come out of steps 3-4:
narrow corner gaps become triangles after `few_sides`, slivers between converging rows become
wedges, and wider gaps become 4-6-sided polygons. The random seed is `0x5EED ^ next_id`, so the
result is deterministic for a given document.

---

## 10. How the implementation maps to the cited papers

| Paper | What it proposes | What MosaicCraft does | Where it differs or simplifies |
|---|---|---|---|
| Hausner, *Simulating Decorative Mosaics*, SIGGRAPH 2001 | Square tiles placed by **centroidal Voronoi** relaxation (computed on graphics hardware), oriented by a direction field from the distance to **user-drawn feature edges**. | Orientation comes from the same idea: tiles follow the iso-lines of the distance to the edges, so they are perpendicular to its gradient. Lloyd/Voronoi relaxation is used **only** in `voronoi_groups` to split gaps. | Edges are found automatically (k-means borders), not drawn. Tiles are not moved by CVT. They are laid one after another along explicit rows, so there is no global packing optimisation. |
| Elber & Wolberg, *Rendering Traditional Mosaics*, Visual Computer 2003 | Feature curves; rows are **offset curves** at tile-width spacing, with self-intersections trimmed; tiles placed along the offsets; remaining gaps filled afterwards. | `contour_paths`, `guide_paths` and `parallel_paths` are explicit offsets. In `plan` the iso-lines of the distance field *are* the union of all offset curves, so merging fronts and self-intersections are resolved automatically. | `offset_polyline` is a per-vertex offset, cleaned by the `≥ 0.92·d` filter instead of a proper intersection-based trim. Corner splitting (`split_corners`) is an added heuristic. |
| Di Blasi & Gallo, *Artificial Mosaics*, Visual Computer 2005 | Edge detection; **distance transform**; level lines of the distance as **chains of tiles**; tiles **cut** where chains meet and at edges. | Stages 4-5 follow this closely: an EDT from the edge cells, level lines at `(k + ½)·pitch`, a tile chain along each line (`lay_along`), and tiles cut where they meet (`trim_against`). | Level lines are extracted as vector polylines (marching squares) and tiles are placed by arc length, not read from a raster level-line image. Cutting is order-based: a later tile is cut along one edge of an earlier one. Edges come from colour quantisation, not from a gradient edge detector. |
| Battiato, Di Blasi, Farinella & Gallo, *Digital Mosaic Frameworks – An Overview*, CGF 2007 | A survey with a taxonomy of styles (opus tessellatum/vermiculatum/musivum/regulatum) and approaches. | Background `Echo` ≈ *opus vermiculatum/musivum*; `Straight` and `linear_paths` ≈ *opus regulatum* (`artfill.rs:27-30`, `model.rs:1570`, `model.rs:1610`). | Mainly a framing reference; no specific algorithm from it is implemented as such. |

Parts that are **specific to this app** and not taken from the papers:

- **Thin lines as single rows**: detected by thickness, length and darker/lighter contrast, then
  skeletonised and laid with narrow pieces.
- **The seed offset** that lets rows hug a line of any width.
- **Progressive blurring** in Echo mode.
- **Corner splitting**.
- **Sliver removal** after laying.
- **The `few_sides` simplification** of cut pieces.
- **Hugging hand-drawn strokes** (`hug_path`).

Supporting algorithms: Felzenszwalb and Huttenlocher's EDT (`artfill.rs:144-145`), Zhang-Suen
thinning (`artfill.rs:331`), marching squares, Ramer-Douglas-Peucker, Catmull-Rom splines,
Sutherland-Hodgman clipping, monotone-chain convex hull, and ear-clipping triangulation
(`geom.rs:436`). The triangulation is used only for drawing (`canvas.rs`), not by the tile pipeline.

---

## 11. Complexity and performance

| Step | Cost | Notes |
|---|---|---|
| `lay_along` | O(L/0.5 + P·log L) | L = path length, P = pieces. Each `Arc::at` is a binary search. |
| Clip to shape | O(P·S) | S = vertices of the shape polygon. |
| Auto trim | O(P × E) bounds tests + O(h²) per touching pair | E = earlier pieces whose bounds touch the **whole row's** grown bounds. Long rows (a contour ring round the board) see almost every earlier piece, so a full fill is roughly **quadratic** in piece count. No spatial index is used here (unlike `TileGrid` and `Near`). |
| `carve_around` | Same as auto trim | Over all rows whose bounds overlap. |
| `hug_path` | O(n·k) | n = 1 mm samples; buckets keep k small. |
| `PhotoPixels::average` | 49 samples per piece | Called for every piece of a photo row on every regenerate. |
| `nearest_in_palette` | O(palette) Lab conversions **per call** | Palette Lab values are not cached; calling `to_lab` (`powf`, `cbrt`) for every palette entry on every piece is wasteful. |
| `plan`, stages 1-4 | O(N) each, N ≤ 1.2 M cells | 9 photo samples per cell, three EDTs, components up to 5 times, Zhang-Suen (iterative, O(N) per sweep), k-means O(30 000·k·10). |
| `plan`, Echo background | O(N) **per level** | One `blur_field` and one `iso_lines` (HashMap-based) per level, with roughly `max_d / pitch` levels. Usually the dominant cost of planning. |
| `fill_gaps` | O(N_f) + rasterising every piece + Voronoi 8·pts | N_f ≤ 3 M cells; `point_in_polygon` per covered cell. |

`ArtReport.millis` and the ignored test `stress_timing` (`model.rs:1872`) can be used to measure.

---

## 12. Known limitations and ideas for improvement

**Edge finding**

- Edges are borders between k-means colour areas. Smooth gradients (cheeks, sky) are therefore cut
  into bands, and the result depends strongly on `colors`.
  - *Idea:* an edge-preserving pre-filter (bilateral or mean-shift), or a gradient detector
    (Canny), combined with the colour segmentation. Or let the user paint, erase and weight edges.
- Line detection requires a line to be darker (or lighter) than **all** its neighbouring areas. A
  dark line between a darker and a lighter area is not found.
- Sampling is nearest-pixel. The plan's cell colours are averaged in sRGB, while
  `PhotoPixels::average` uses an approximate gamma-2 "linear" mean. The two are inconsistent.
- There are two k-means implementations (`model.rs:197` and `artfill.rs:286`) that could be shared.

**Laying and trimming**

- Trimming depends on order and is greedy. `trim_against` only tries the **earlier** piece's edges
  as cutting lines (never the new piece's own edges), and makes one cut per neighbour. Sometimes
  this removes more than necessary.
  - *Idea:* also try the new piece's edges, or a proper separating-axis cut, which always exists
    for two convex pieces.
- Joints are not staggered against the neighbouring row. Mosaicists avoid joints that line up
  across rows; here they are only random.
  - *Idea:* after laying a row, slide its joint positions slightly to maximise the distance to the
    joints of the adjacent row, using the `RowLine` data already available.
- Piece length does not adapt to curvature. On tight curves only the middle point and the hull
  help.
  - *Idea:* shorten pieces where the curvature radius is below a few piece widths, or cut them as
    trapezoids so the joint gap stays parallel.
- Auto trim has no spatial index (section 11).
  - *Idea:* reuse `TileGrid` or `Near` for the candidate search, per piece instead of per row.
- `offset_polyline` does not resolve self-intersections; the `0.92·d` filter is a heuristic and can
  leave small kinks on very concave outlines.

**Edges-first plan**

- Grid resolution is limited (cells up to 3 mm, coarser on huge areas), so iso-lines are smoothed
  versions of the true offsets.
- Echo mode stops at `max_d`. Where fronts from different edges meet (the medial axis), rows end
  with irregular gaps, which `fill_gaps` must close. Gaps thinner than `max(0.28·width_min, 1.2)` mm
  remain as wider grout.
- A piece takes the average colour under it. A piece that straddles a colour border gets a mixed
  colour. Rows run parallel to the edges, so this is rare, but it happens at row ends and in cut
  pieces.
  - *Idea:* snap the cut-piece groups to colour areas: run `voronoi_groups` per label.
- Cut pieces come from a hull of grid cells. Their straight sides do not necessarily line up with
  the neighbouring pieces' edges until `trim_against` cuts them.

**Performance**

- Cache palette Lab values. Use a spatial index in auto trim. Run the per-level Echo work in
  parallel; levels are independent until laying.

---

## 13. Function index

### `src/model.rs`

| Function / type | Line | Purpose |
|---|---|---|
| `Rgb::shade` | 15 | Lighten or darken (Shades mode). |
| `Rng` (SplitMix64) | 30 | Deterministic randomness. |
| `to_lab` | 74 | sRGB to CIE Lab (D65). |
| `nearest_in_palette` | 93 | Palette snap (ΔE76). |
| `PhotoPixels::at` | 118 | Board point to photo pixel. |
| `PhotoPixels::average` | 132 | Piece colour from the photo (7×7 samples, gamma-2 mean). |
| `PhotoPixels::around` | 169 | Eyedropper. |
| `PhotoPixels::main_colors` | 175 | Palette from the photo. |
| `kmeans_colors` | 197 | k-means in Lab, real-sample colours. |
| `RowParams` / `Default` | 259 / 281 | Piece parameters and their defaults. |
| `RowParams::spacing` / `clamp` | 301 / 304 | Row pitch; validation. |
| `Tessera` | 317 | Piece outline and colour slot. |
| `RowKind` | 324 | Stroke, Polyline, Single, Cut. |
| `Row` / `Row::path` | 337 / 357 | Row data; spline or polyline path. |
| `Document` | 448 | The document. |
| `ColorSource::pick_for` | 548 | Colour of a new piece. |
| `Document::add_row` | 598 | Create a row and lay it. |
| `Document::carve_around` | 627 | Cut older rows around a new one. |
| `Document::add_cut_row` | 658 | Store pieces cut to fit. |
| `Document::brush_at` | 685 | Erase or paint pieces. |
| `Document::clear_inside` | 725 | Remove pieces inside a polygon. |
| `Document::regenerate` | 741 | Lay, clip, trim and colour one row. |
| `Document::regenerate_all` | 837 | Lay every non-baked row again. |
| `Document::regenerate_after` | 847 | Lay again the later rows that overlap. |
| `TileGrid` | 861 | Spatial hash of piece hulls. |
| `Hug` / `RowLine` / `RowLine::of` | 889 / 901 / 911 | Hugging data. |
| `hug_path` | 969 | Move a path one gap from its neighbours. |
| `Document::tile_grid_near` | 1200 | Build a `TileGrid` for an area. |
| `Document::hug_stroke` | 1216 | Hug a drawn stroke and return the anchor side. |
| `stroke_ctrl` | 1241 | Raw stroke to control points. |
| `single_tessera` | 1255 | One rectangle. |
| `Arc` (`at`, `tangent`) | 1271 (1291, 1311) | Arc-length parametrisation. |
| `lay_along` | 1325 | Cut a path into pieces. |
| `MIN_KEEP` | 1450 | 12% minimum remaining area after trimming. |
| `trim_against` | 1453 | Cut a piece clear of earlier pieces. |
| `convex_hull` | 1506 | Monotone chain hull. |
| `FillMode` | 1536 | Fill options. |
| `inward_sign` | 1556 | Which side of an outline is inside. |
| `contour_paths` | 1571 | Rows following an outline. |
| `linear_paths` | 1611 | Straight rows. |
| `guide_paths` | 1634 | Rows parallel to a guide. |
| `parallel_paths` | 1687 | Rows next to an existing row. |

### `src/artfill.rs`

| Function / type | Line | Purpose |
|---|---|---|
| `Background` | 26 | Echo or Straight. |
| `ArtOptions` / `Default` | 44 / 58 | Fill options and their defaults. |
| `ArtPlan` / `ArtReport` | 65 / 72 | Planned rows and widths; result statistics. |
| `Grid` (`over`, `pos`, `at`, `cell`, `n4`, `n8`) | 80 (88-138) | Sampling grid. |
| `edt` / `edt_nearest` | 146 / 151 | Exact Euclidean distance transform (and nearest seed). |
| `blur_field` | 215 | NaN-aware separable box blur. |
| `components` | 254 | Connected areas of equal label. |
| `kmeans` / `nearest` | 286 / 320 | k-means in Lab. |
| `thin` | 332 | Zhang-Suen thinning. |
| `trace` | 371 | Skeleton to cell chains. |
| `iso_lines` | 408 | Marching-squares level lines. |
| `split_corners` | 506 | Break rows at sharp turns. |
| `finish` | 568 | Smooth, split, filter and sort rows. |
| `plan` | 598 | Plan the edges-first fill. |
| `convex_width` | 850 | Narrowest extent of a convex polygon. |
| `inset_convex` | 869 | Shrink a convex polygon. |
| `few_sides` | 889 | Reduce a piece to 3-6 straight sides. |
| `Near` | 917 | Spatial hash of hulls. |
| `Document::fill_gaps` | 952 | Fill gaps with cut pieces. |
| `Document::art_fill` | 1039 | Lay the plan, remove slivers, fill gaps. |
| `voronoi_groups` | 1081 | Lloyd-relaxed Voronoi grouping. |

### `src/geom.rs`

| Function | Line | Purpose |
|---|---|---|
| `V2::perp` | 36 | Left normal. |
| `Bounds` | 80 | Axis-aligned box. |
| `signed_area` / `area` / `centroid` | 117 / 131 / 135 | Polygon measures. |
| `point_in_polygon` | 160 | Even-odd test. |
| `dist_point_segment` / `dist_point_polyline` | 181 / 191 | Distances. |
| `polyline_length` | 208 | Length. |
| `resample` | 213 | Even spacing. |
| `smooth` | 242 | Laplacian smoothing. |
| `simplify` | 263 | Ramer-Douglas-Peucker. |
| `catmull_rom` | 291 | Spline through control points. |
| `tangents` / `offset_polyline` | 319 / 339 | Per-vertex tangents and offsets. |
| `clip_by_convex` | 346 | Sutherland-Hodgman. |
| `clip_half_plane` | 393 | Single straight cut. |
| `is_convex` / `triangulate` | 412 / 436 | Used only for drawing pieces (`canvas.rs`), not by the tile pipeline. |
| `split_runs` | 502 | Keep the runs of a polyline that pass a test. |
| `ellipse` | 531 | Ellipse polygon. |
