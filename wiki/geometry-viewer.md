# GPU geometry viewer

## Try a triangle you can recognize

You can make a model small enough to check by eye. With a plain-text editor, save the following four lines as `triangle.obj` in a directory you can reach from the workbench Explorer. Make sure the filename ends in `.obj` when you save it.

```text
v 0 0 0
v 1 0 0
v 0 1 0
f 1 2 3
```

Each `v` declares one vertex, or corner, with three coordinates. The `f` line makes one face by connecting the first, second, and third vertices. Start `cargo run -- --ui` from the repository root, open the file in Explorer, put the pointer over the viewport, and press **F** to fit it. You should see a single triangular surface when looking at its face. Drag to orbit it. Seen edge-on, a flat triangle can look like a line. Press **1** for the front view and **F** to frame it again.

### See what changes between viewing modes

In **Solid** mode, you see the filled face. Switch to **Wireframe** to trace the three edges, then to **Points** to see the positions individually. Each mode uses the same triangle data. When you orbit, the camera moves relative to that data. When you fit, the viewer chooses a camera scale and target that bring the triangle into view. If the file is hard to find in Explorer, make sure the editor saved it as `triangle.obj` and check the directory you saved it in.

For a comparison, a PTS file supplies points to display as separate samples. Think of three dots on a page and the outline you would get by joining them. The face line in the OBJ supplies those connections explicitly. A point cloud can still describe the shape of an object through many samples, but the dots are what the viewer is given to draw. [Geometry models in Fleck](modules/fleck.md)

### Follow the load and redraw

Opening the file gives the tab a loading job. Once the import succeeds, the tab can show a prepared asset and the renderer can upload the geometry to the graphics device. Dragging the camera after that changes a small set of inputs to the draw. The asset and its uploaded geometry are already available. This is what the implementation section means by reusing a geometry buffer. If you refresh a model and the new load fails, look for the inspector message and **Retry** while the previous successful scene remains visible. [Architecture walkthrough](architecture.md#follow-the-triangles-three-coordinates)

## Shared 3D viewer

Selecting an `.obj` or `.pts` file, or choosing **Cask (3D)** from any Explorer
node's context menu (including the root), opens the shared GPU viewport. This replaces the separate CPU canvas implementations in
`pts_view.rs` and `obj_view.rs`.

Run `cargo run -- --ui`, then select a geometry file in Explorer. Controls use
the application's existing theme, font, and native window shell.

| Input | Action |
| --- | --- |
| Left drag | Orbit |
| Shift-left drag or middle drag | Pan |
| Wheel / trackpad scroll | Zoom |
| Right drag | Dolly |
| F / Fit | Frame the complete object |
| Home / Reset | Reset camera and frame the object |
| 1 / 3 / 7 | Front / side / top view |
| 5 / projection button | Perspective / orthographic |
| Escape | End an active drag |

Keyboard shortcuts apply while the pointer is over the viewport. Each tab keeps
its own camera and display state. OBJ supports solid, solid-with-edges, wireframe,
and point modes. PTS uses adjustable circular point sprites, with RGB, intensity,
or Y-height coloring. Missing color/intensity values receive defaults.

## Sketch previews

Open a sketch and request its 3D wireframe. Choose **Wire** to see connected
edges or **Points** to inspect the vertices. **Solid** and **Solid + edges**
appear when the drawing contains the required triangles. The footer counts
the primitives at the current depth.

An extrusion preview keeps the source title, revision and depth in the sketch's
units. Return to the sketch to request a new preview after an edit. A generated
tab has no backing file to refresh. If an edit arrives before the worker finishes,
the [workbench](../src/parvis/fascia/app/sketch_jobs.rs) skips the older preview.

### Inspect a plate with a hole

In a sketch in millimetres, draw a closed rectangle from (0, 0) to (60, 40).
Add a circle at (8, 20) with radius 5. Extrude the sketch by 8. The circle
cuts through the plate. In the inspector, the volume should be about
18,571.681 mm³ and the outer wall should measure 3 mm. The centre is 8 mm
from the left edge and the hole uses 5 mm of that space.

Choose **Solid** or **Solid + edges**. Hold **Ctrl** and click the plate to see
which sketch contour made the cap. Orbit until you can see inside the hole,
then Ctrl+click its wall. The entity number should match the bore number in
the inspector. Clicking empty space with Ctrl clears the selection. The
[viewer](../src/parvis/fascia/geometry_view.rs) checks the nearest triangle,
even on a transparent surface. The inspector identifies the face by text.
Each preview has its own selection.

### Find the thin wall

Increase the radius to 6 mm and request another preview. In the inspector,
**Minimum outer wall** starts at 3 for sketches in millimetres. This is an
editable example value. Set it to the requirement for your part. For other
units enter a minimum in the displayed units.

Select **Thin wall** for the bore. The camera faces the sketch plane and
centres the 2 mm gap. The highlighted lines follow the bore and its nearest
outer wall at half the extrusion depth. The dashed line connects the two
points used for the measurement. The inspector shows a shortfall of 1 mm.
With the centre fixed, the largest radius that leaves 3 mm at this wall
is 5 mm. **Fit** brings the whole part back into view.

Change the minimum to 2. The same measurement now meets the limit. Changing
this field only updates the check. It leaves the sketch, the preview mesh
and the sketch revision intact. A blank or invalid minimum clears the result.
An estimate for a sampled enclosing curve cannot verify compliance. If
several bores share a wall, select the specific bore to see its measurement.
The [headless example](plans/implementation-review.md#phase-3-wall-diagnostics)
shows how to request the same evidence in code.

### Review a smaller bore and undo the change

Return the minimum to 3 mm and select the 2 mm warning. Choose **Preview
smaller bore**. Trellis keeps the original preview visible while it rebuilds
a copy of the sketch. In the new **Bore review** tab, compare the radius
(6 → 5 mm) and wall (2 → 3 mm). Use **Focus on gap** to inspect the changed
geometry. The centre stays at (8, 20). Closing this tab discards the proposal.

Choose **Apply to sketch** to accept the change. The source sketch now has
a radius of 5 mm. A linked diameter annotation changes from 12 to 10 mm.
The original preview still shows its earlier revision. Switch to the source
sketch and choose **Undo** once to restore the geometry and annotation.
Extrude again at depth 8 to see the original 2 mm warning. **Redo** in the
sketch reapplies the change.

If the source has changed, regenerate its extrusion before reviewing another
change. The check covers the selected outer wall. Check mating parts, other
openings and any required fit separately. See the [approval checks](plans/implementation-review.md#phase-4-bore-approval-and-undo).

The outer wall measurement covers the enclosing contour. Check spacing to
other holes separately. The ≈ sign warns that the sketch includes an arc
or ellipse measured using straight segments. See [how extrusion works](modules/fleck.md#how-a-hole-stays-open).

## Run a road gate comparison

Would extending a road get more cars through a gate? In a millimetre sketch,
draw a straight line from (−20000, 0) to (0, 0). Its end marks the gate.
Select the line and choose **Road flow**. The panel starts with two vehicles
arriving each second. Gate A can serve one per second and Gate B can serve two.
They are alternative settings for the same gate. Each vehicle uses 5 m.

Move the slider to second 4. Each second, vehicles join the outside queue,
enter free spaces and then pass through the gate. A newly freed space is
available the following second. The model ignores travel time.

| Road and gate | Arrived | On road | Outside | Through |
| --- | ---: | ---: | ---: | ---: |
| 20 m, A | 8 | 3 | 1 | 4 |
| 25 m, A | 8 | 4 | 0 | 4 |
| Either length, B | 8 | 0 | 0 | 8 |

Try changing the starting X coordinate to −25000, then select the line and
choose **Run selected**. The extra 5 m gives one waiting vehicle a place
inside. The faster gate changes how many vehicles get through.

The overlay shows Gate A's occupied fraction. The plot compares all waiting
vehicles, including those outside. Panning, zooming and moving the slider
leave the counts alone. An edit to the sketch or settings marks the result
**Previous run** and hides the overlay. **Replay** checks the recorded inputs
even if the controls have changed. Runs may last 1 to 600 seconds.

### Save and reopen a comparison

Two ready-to-open examples show the [20 m road](examples/road-20m.tflx)
and the [25 m road](examples/road-25m.tflx). To inspect one, go straight to
step 3 and enter the full path to the file in your local `wiki/examples` folder.

1. Enter a fresh path in **Recording path**, for example `C:\Work\Lapwing\Trellis\gate20.tflx` on Windows. Choose an existing folder you can write to. Use `.tflx` for readable text or `.flx` for binary.
2. Click **Save new**. This saves the last completed run, including both gates. An existing file stays untouched. Wait for the saved message before sharing the file.
3. In another session, select a straight line and open **Road flow**. Enter the saved path and click **Open run**. Trellis recalculates every row before replacing the previous result. The chart works even on a different sketch. The overlay requires matching geometry, line ID, units and revision.

A rejected file leaves the previous run available. Loading a recording
never edits the sketch. See [Phase 5 results](plans/implementation-review.md#phase-5-results-for-road-flow)
for the conservation checks and recording format.

## Implementation boundaries

- `fleck::geometry`: validates parsed data and creates immutable, contiguous
  `Buff`-owned geometry. Positions are centered and normalized to a unit bounding
  sphere; original bounds are retained. Normalization arithmetic uses `f64`, but
  the existing parsers still read source coordinates as `f32`.
- `fascia::geometry_load`: a bounded eight-job queue bridges Iced tasks to Heist
  execution on a background thread. Loading never waits on the UI thread. Cancel
  and close are checked at import-stage boundaries; closed-tab results are
  discarded. Imports are currently serial, and an individual read or parse is
  not preemptible.
- `fascia::camera` and `geometry_view`: document state, navigation, themed controls,
  and the Iced shader adapter. Rendering uses physical pixels for DPI correctness.
- `swarm::viewport`: GPU buffers and offscreen color/depth targets, using Iced's
  existing wgpu device and queue. No separate graphics device or window is created.
- `symph/viewport.wgsl` and `composite.wgsl`: mesh lighting, instanced circular
  points, and clipped composition into the application content area.

Geometry and label atlases upload once per resident document. Camera, transparency,
and depth changes update uniforms and draw ranges without rebuilding geometry;
refresh replaces geometry while retaining the camera, display settings and render targets;
failed or cancelled refreshes retain the last successful scene and show an inspector
message with Retry. Initial-load and GPU display failures use a document error page.
Resizing rebuilds only render targets. Closed documents are removed from the
renderer cache when no document/primitive retains their asset. Both meshes and
points are depth-tested. Rendering is event-driven rather than a permanent
animation loop. GPU buffer/texture limits are checked before uploads.

## Cask layout and controls

The Explorer hierarchy is the actual filesystem tree, not fabricated AST/module
boxes. Files and symlinks are leaves; symlinks are not followed. Discovery is
breadth-first and sorted, with no depth or sibling truncation. Unreadable entries
and resource-budget failures are reported instead of displaying partial trees.

Root depth is 1. The right-side depth slider defaults to min(4, tree depth), and
its maximum includes every leaf. A single-node tree displays depth 1 without an
inoperative slider. Filtering does not repack boxes, change colors, reset the
camera, resample surfaces, or upload buffers.

Text is shaped and measured using cosmic-text (also used by Iced), then rasterized
into a cached atlas. Labels lie in world XY planes with baselines along positive X.
Leaf Y/Z extents equal measured text height plus padding. Parents are sized
bottom-up from children packed across Y and Z, reserving a title band and padding;
siblings are disjoint and parents contain their entire descendant layout.
Surfaces and wireframe outlines share eight corner vertices per cuboid (12 triangles
and 12 outline edges per box). A separate point stream uses a fixed three-by-three-by-three
grid without its interior point: 26 surface samples per box, independent of tree height.
This bounds geometry construction and storage linearly in node count. Buffers are
preallocated to their exact counts after preflight; atlas dimensions are also checked
before rasterization. Measurement/atlas packing and rasterization live in a private label
module, separate from mesh construction and the viewer's toolbar/inspector helpers.
CPU point samples are prepared in the background; their GPU buffer is uploaded lazily
on the first Points frame and reused across camera, depth, opacity and mode changes.
Replacing an asset invalidates both surface and sample buffers.
A fixed shuffled pastel cycle stays stable during interaction and refresh.

### Directional transparency

Casks default to directional cutaway at full strength; OBJ defaults to opaque.
The inspector offers **Directional surfaces** and a smooth 0.5% strength slider.
Let V be the camera-to-scene ray and N the outward surface normal:

`transparency = strength * (1 - clamp(dot(V, N), -1, 1)) / 2`

At full strength: opposite directions give 100% transparency, equal directions
give 0%, and perpendicular directions give 50%. Perspective and orthographic
cameras use their actual rays. Turning directional mode off restores uniform
transparency. Directional strength affects surfaces only; point samples, labels,
and outlines stay visible. In uniform mode, points also obey transparency.

Transparent surfaces use weighted blended order-independent transparency, without
depth writes. Opaque geometry keeps ordinary depth testing. This avoids invisible
surfaces masking descendants and avoids per-frame triangle sorting. Weighted
blending is an approximation, not physically exact refraction or ordered alpha
compositing. Two intermediate targets cost approximately 10 bytes per viewport
pixel, allocated lazily and retained until resize or document release.

Explicit import limits are 100,000 hierarchy entries, 4 million vertices per stream,
8 million triangles, and a label atlas no larger than 4096 by 4096. These are
resource limits, not hidden depth limits; oversized roots produce an actionable
error. The node limit also applies to borrowed hierarchy providers. Their child
`SpanChildren` visitor stops when it returns false; `FromHierarchy` and `Layout` accept cancellation
tokens and return errors. `FromRoot` is a fallible convenience for synchronous callers.
Cancellation is checked during enumeration, measurement, packing, atlas preparation,
and point sampling. Individual filesystem calls, font operations, and sorting remain
non-preemptible. Generated meshes validate per-depth index prefixes, finite colors,
and containment within their supplied bounds before normalization.
OBJ/PTS imports retain their existing format limitations. Legacy generic
2D cask widgets remain available but are not a second document viewer; the old
fabricated filesystem builder and duplicate cask viewer state have been removed.

## Verification

```powershell
cargo check --all-targets --offline
cargo run --offline -- -t Geometry
cargo run --offline -- -t Fascia
cargo run --offline -- -t Fleck

# Optional: requires a working GPU adapter; skipped without the environment flag.
$env:TRELLIS_GPU_TEST = '1'
cargo run --offline -- -t ViewportGpu
Remove-Item Env:TRELLIS_GPU_TEST
```

The hardware tests validate WGSL/pipelines, near-point occlusion, two independent
viewport regions, upload reuse, resizing, and cache cleanup. Transparency readbacks verify both layers contribute, order
independence, zero uniform opacity, directional endpoints and camera reversal.
CPU tests cover deep filesystem discovery, containment/disjointness, bounded sampling,
label atlases, slider bounds and refresh-generation cancellation. It does not replace
manual checks of mouse input, native window composition, or DPI changes.
The bounded-construction test reports timings for a 1,000-level chain and a 10,000-node
wide tree, asserting exact surface/sample counts and outward-facing triangles rather than
machine-dependent timing thresholds. GPU readbacks also verify independent point depth
prefixes, opaque/transparent point rendering, and lazy sample upload reuse.

Manual checks: select one file of each format; exercise every control; switch tabs;
resize the window; change themes; close a loading tab; open an empty or malformed
file. Geometry should remain within the content area and errors should appear in
the document instead of blocking the shell.

## Remaining milestones

Use these viewer milestones as design context. The integrated roadmap ties their order to import, GPU, and desktop verification and measurements on a benchmark scene. [Geometry in the integrated roadmap](plans/remaining-implementation-roadmap.md#domain-extensions)

1. Import fidelity: concave-polygon triangulation, OBJ smoothing/normal seams,
   materials/MTL and textures, diagnostics, and double-precision source coordinates.
   Current OBJ rendering uses fan triangulation and flat shading.
2. Large assets: chunked reads/uploads, progressive previews, cancellation within
   parsing, memory budgets, spatial indexing, frustum culling, and point-cloud LOD.
   Current files and prepared geometry must fit in CPU/GPU memory; first GPU upload
   can still cause a frame hitch.
3. Rendering quality: MSAA, improved lighting, grid/axes/orientation gizmo, and
   configurable appearance. Current mesh rendering is single-sample; point edges
   use shader smoothing.
4. Interaction: cursor-anchored zoom, picking, measurement, selection, and persisted
   per-document preferences. Current zoom is centered on the camera target.
5. Hardening: explicit GPU out-of-memory/device-loss recovery, performance budgets,
   benchmark scenes, and manual Windows/Linux multi-DPI validation. Current GPU
   allocation failures beyond advertised limits use wgpu's normal error handling.

Kosh's format behavior and subsystem separation informed this integration. The
renderer is an Iced/wgpu implementation, not a transplant of Kosh's graphics API.
