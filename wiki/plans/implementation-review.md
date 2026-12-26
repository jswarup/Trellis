# From sketch to screen and back to the model

**Implementation review and next steps, 23 December 2026.** The original review began at Trellis `1578414`. The first phase builds on the registry and preview changes in `0602bb4` and the job and replay changes in `d4f9a90`. This review follows representative paths from the viewer into storage, computation and the headless host. It does not certify every solver or graphics device.

## Try one edit

Draw a closed rectangle 50 by 30, set the sketch units to centimetres and extrude it by 25. Look for **Extrude · 25 cm**, the sketch title and the revision in the preview inspector. A revision is the document's edit counter. Switch back to the sketch and request a wireframe. A wireframe connects vertices with lines. **Wire** should show those lines and **Points** should show their endpoints. Neither view requires triangles.

Now imagine that the extrusion started on revision 12 and you edited the sketch to revision 13 before the result arrived. The workbench skips the old preview, records cancellation and tells you which revision changed. A save of revision 12 has a different purpose. Its file can finish writing, while revision 13 must remain dirty. These paths are exercised in the [Fascia tests](../../src/parvis/fascia/_tests.rs) by `Sketch3dViewportAndExtrusionIntegration`, `SketchPreviewRejectsEditsAndReportsFailure` and `SketchAsyncOrderedSaveMarksCleanOnlyIfRevisionMatches`.

**Assessment.** Trellis can generate a mesh, display it and handle a delayed result. A mesh is a set of drawing primitives. A dependable editable solid also needs persistent identities for faces and edges, explicit inside and outside regions and checks that survive edits. The next useful milestone is a plate with a hole whose wall thickness can be checked, explained and edited from either the viewer or a model client. The [solid modeling plan](solid-modeling-and-diagnosis.md) and [simulation roadmap](geometry-simulation-roadmap.md) give the wider context.

## Who owns the data today?

| Handoff | Owner and allowed change | What crosses the boundary |
| --- | --- | --- |
| Tab to sketch | [DocumentStore](../../src/parvis/fascia/document.rs) owns each document by stable tab ID. Only a mutable borrow can edit it. Replacement and removal cancel the outgoing document's jobs. | [SketchViewerState](../../src/parvis/fascia/sketch_view/mod.rs) captures a document copy, revision, metadata and title before dispatch. |
| Sketch to worker | [ISketchGeometry](../../src/parvis/fascia/sketch_job.rs) reads either a live document or a snapshot. The same projection, extrusion and revolution settings serve both. | An owned geometry asset or an error. The asynchronous path shares the finished asset across the worker and UI lifetime. |
| Worker to workbench | [Heist](../../src/parvis/fascia/heist_bridge.rs) registers cancellation tokens under a lock. [Sketch completion](../../src/parvis/fascia/app/sketch_jobs.rs) checks the job record, tab, generation, cancellation token and preview revision. A generation counts requests on a tab. | One accepted result can open a tab. Failure goes to the source and job history. A generic worker finish cannot overwrite a terminal record. |
| Sketch to disk | [Close and save flow](../../src/parvis/fascia/app/close_flow.rs) owns pending saves by job ID. It checks both the tab and file destination. | The captured [history save point](../../src/atrium/fleck/sketch_edit.rs) marks the written state. A later edit keeps its dirty flag. |
| Asset to screen | [GeometryViewerState](../../src/parvis/fascia/geometry_view.rs) owns the camera, display choices and preview information. [Fleck](../../src/atrium/fleck/geometry.rs) owns the geometry buffers. | [Swarm](../../src/skene/swarm/viewport.rs) resolves the requested display mode from the primitives available at the selected depth and prepares the drawing resources. |
| Data to compute | [Silo](../../src/pedestel/silo/traits.rs) provides borrowed array access. [CpuOutputPartition](../../src/skene/flock/kernel.rs) pairs a global offset with an exclusive output range. | Splitting a partition transfers disjoint ranges. [Rube's IStagedWork](../../src/atrium/rube/cycle.rs) separates submission, polling, publication and discard for staged simulation work. |

## Implementation decisions

- **Small registries.** `ISortedPairs` gives the document, pending save and worker token stores the same ordered lookup, replacement and removal rules. A key lookup takes logarithmic comparisons. Insertion and removal can move a linear suffix. Save completion used to allocate a second list and reverse the survivors. It now closes the gap in place. `IArr::Any` stops at the first matching tab or destination. No speedup has been benchmarked.
- **One invariant to protect.** The trait assumes ascending unique keys. Keep each `Stash` private, start empty and change its membership through the trait. Direct `Push` or a mutable key can violate ordering. If more writers need access, put the storage behind a dedicated sorted container before exposing it. Keep tab order, job history and event order in their original sequences.
- **Shared computation, explicit publication.** `ISketchGeometry` returns owned data. The caller decides when to share it. Sketch preview completion now lives outside the close queue. The event carries a job ID and the job list records kernel failures. Worker panics have a separate failure variant. Consumers that construct or exhaustively match these messages must account for the new field and variant.
- **Display.** The inspector retains source title, revision and operation detail after the source closes. A generated preview has no file refresh button. The toolbar offers only available primitives. The footer counts the selected depth. Edge-only drawings skip surface and transparency passes. A preview is a snapshot and does not automatically follow subsequent edits.
- **Low-level compatibility.** [SwapAt](../../src/pedestel/silo/arr.rs) now requires a mutable view. [ICastExt](../../src/pedestel/silo/cast.rs) requires plain data (`bytemuck::Pod`) on both ends and checks size in release builds too. Callers with arbitrary types must use a typed conversion. This change covers value casts only.

## Phase 1 results

### Following an edit through the workbench

The [job store](../../src/parvis/fascia/output.rs) binds a sketch request to its tab, generation and revision before the worker runs. A matching worker reply carries queue and computation times. The [workbench](../../src/parvis/fascia/app/update.rs) accepts one terminal outcome per job. A missing result fails the job. A late reply after completion, cancellation or closure cannot open another preview. The Output panel explains skipped replies. Cancelling a preview does not cancel an independent file save.

For a concrete check, [SketchPreviewPublicationOrderAndClosure](../../src/parvis/fascia/_tests.rs) holds two real worker results, delivers the second one twice, then delivers the first. Only one geometry tab should appear. It also delivers replies after a missing result, a user cancellation and a tab close. The same file tests refreshed imports and duplicate import replies.

### Recovering a delayed simulation client

Ask the [headless host](../../src/parvis/fenst/host.rs) to run 80 cycles under request ID 17. With the same inputs, a retry returns the original job ID. Asking for 81 cycles under ID 17 produces a conflict. A fresh request must specify 1 to 256 cycles. Invalid requests no longer silently change the requested length.

Once all 80 events are published, a reader that last received event 4 asks for `since_seq = 4`. The host retains 64 events, so it returns events 17 through 80, `oldest_seq = Some(17)` and `missed_events = 12`. Events 5 through 16 are unavailable. Flag the discontinuity before interpreting the trace. A reader that already has event 16 sees no gap. The final cycle and completion share a lock, so a later cancellation cannot rewrite completion. Clients matching the typed response must handle the new snapshot fields, the `Failed` state and a false cancellation acknowledgement. [Retry and replay integration tests](../../tests/phase5_integration.rs)

### Measurements on one machine

The [geometry flow test](../../tests/geometry_flow.rs) sends a square and a nested pair of squares through Heist and sends a generated PTS point cloud through the [import queue](../../src/parvis/fascia/geometry_load.rs). The square measures 20 × 20. The nested case adds a 10 × 10 inner loop. Both use depth 10. These Phase 1 timings predate the hole fix. At the time, both loops were filled. The test now checks both volumes.

Each column is the median of five trials after one warm-up on the same Windows machine with Intel Iris Xe graphics and Vulkan. Both runs used the unoptimized Rust test profile with debug information disabled. The reference was `35f2432`. The second run used the batched PTS reader. Times are in microseconds. One millisecond is 1,000 microseconds.

| Input | First result | Queue | Compute | GPU preparation | Peak extra Rust heap, bytes | Separate cancellations confirmed |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Square | 219 | 135 | 52 | 1,109 | 8,471 | 5/5 |
| Nested squares | 205 | 128 | 51 | 888 | 8,991 | 5/5 |
| 100,000 points, whole file | 475,991 | 36 | 475,899 | 1,726 | 6,564,766 | 5/5 |
| 100,000 points, batched | 321,389 | 26 | 321,316 | 1,547 | 5,600,592 | 5/5 |

In the initial comparison, the median time to the first point-cloud result fell by **32.5%** and peak tracked heap growth fell by **14.7%**. Individual times ranged from 463 to 519 ms before the change and 312 to 333 ms afterwards.

**Repeatability.** A later five-trial run of the batched reader during compilation gave a 463 ms median. After the build finished, two more five-trial runs gave 419 and 423 ms, including a non-incremental build that verified the full 100,000 points. The median peak stayed near 5.60 MB. The initial timing difference is specific to that pair of runs. Use repeated measurements on the target machine before setting a latency budget.

The [reader](../../src/atrium/fleck/ptio.rs) reuses the PTS grammar, checks cancellation between reads and parses complete lines in batches of about 64 KiB. It also avoids trying to parse a comment at every numeric token. The measurements cover both changes together. An unusually long line can still grow the text buffer, and the points and final display asset still need memory.

- The first diagnostic in these success cases is the accepted workbench result. The clock starts at dispatch and stops before GPU preparation. It excludes creating the test document, writing the fixture and painting a desktop frame.
- Queue time ends when the worker starts. Compute includes file reading, parsing and conversion for PTS. The medians are independent and need not sum to the first-result time.
- GPU preparation includes resource setup, upload submission and waiting for the graphics queue. No frame presentation is timed. Peak heap growth uses a process-wide Rust allocator counter above a per-trial starting value. It excludes device memory.
- Each success has a separate cancellation check. The benchmark requests a sketch cancellation or supplies a cancelled import token. The [Fleck tests](../../src/atrium/fleck/_tests.rs) also check cancellation during a read, malformed text and parity across line and batch boundaries.

To repeat the comparison, use a new PowerShell session in the repository root with the pinned toolchain, dependencies and a working graphics adapter. Omit `TRELLIS_GPU_TEST` to skip GPU measurements. Trial 0 warms up each case. Compare trials 1 through 5 and check for `cancelled=1` on each line and a passing test.

```powershell
$env:CARGO_PROFILE_TEST_DEBUG = '0'
$env:TRELLIS_FLOW_BENCH = '1'
$env:TRELLIS_GPU_TEST = '1'
cargo test -p trellis --test geometry_flow -- --nocapture
```

## Phase 2 results for planar extrusions

**24 December 2026.** [Try the plate and bore](../geometry-viewer.md#inspect-a-plate-with-a-hole).
Start with a 60 × 40 × 8 mm plate. A circular hole of radius 5 mm centred
8 mm from the nearest edge leaves 3 mm of material. Increasing the radius to
6 mm leaves 2 mm. Undo restores 3 mm.

| What to verify | Evidence |
| --- | --- |
| Nested contours cut material | [Geometry flow](../../tests/geometry_flow.rs) checks 4,000 and 3,000 cubic units after the worker publishes the square and nested square. |
| The surface closes | [Fleck tests](../../src/atrium/fleck/_tests.rs) count two opposite uses of each mesh edge and sum signed volumes from the triangles. They exercise both depth signs, loop order, winding, islands, multiple openings and invalid boundaries. |
| Measurements survive an edit | `ExtrusionBoreIdentityAndHistory` changes drawing detail, edits the radius, undoes and redoes it, moves the plate by a billion units and reopens the binary sketch. The same bore key finds all its new wall triangles. |
| A user can identify a face | [ExtrusionFacePicking](../../src/parvis/fascia/_tests.rs) selects the near cap, tests a miss through a hole and identifies a curved wall. |

The [geometry flow benchmark](../../tests/geometry_flow.rs) ran again on
24 December with the volume assertions enabled. The table uses the same
[measurement procedure](#measurements-on-one-machine) as Phase 1, with a
non-incremental test build and Intel Iris Xe graphics over Vulkan. Times are
medians in microseconds over five trials after one warm-up. The first result
excludes graphics preparation and frame presentation.

| Input | First result | Queue | Compute | GPU preparation | Peak extra Rust heap, bytes | Cancellations confirmed |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Square | 218 | 92 | 75 | 894 | 9,097 | 5/5 |
| Square with an opening | 228 | 116 | 77 | 744 | 10,193 | 5/5 |

The opening took 162 to 252 microseconds to reach the workbench. These small
examples establish a baseline for the corrected geometry. More complex
sketches need their own measurements.

The [model](../../src/atrium/fleck/extrusion.rs) covers planar sections extruded
straight through a signed depth. A circular opening comes from a nested sketch
contour. Reopening currently requires regenerating the preview at the same depth.
The source sketch stores entity IDs. Preview selection and extrusion settings
are transient. Broader solid editing still needs persistent operations, references
that survive topology changes and reliable intersections between separate solids.

## Phase 3 wall diagnostics

**24 December 2026.** With the radius set to 6 mm, the [plate example](../geometry-viewer.md#find-the-thin-wall)
leaves 2 mm at the left wall. Select the warning in the inspector or request
the report in code. Both paths use [Fleck's wall check](../../src/atrium/fleck/wall_check.rs).
The report identifies the sketch, its revision, the rule in sketch units and
one result per circular through-hole. A result identifies the two faces and
the closest points in world coordinates. In the original XY plane the points
are (0, 20, 4) and (2, 20, 4) mm. A different workplane moves the points with
the plate.

| Stable code from `check.status.Code()` | How to use the result |
| --- | --- |
| `wall.too_thin` | Read the shortfall and the optional radius limit at the existing centre. Check other holes and design constraints separately. |
| `wall.meets_minimum` | This enclosing wall meets the requested value. Equality passes. |
| `wall.sampled` | An arc or ellipse in the enclosing contour makes the result approximate. Withhold a compliance decision. |

### Inspect from a Rust client

The [in-process host](../../src/parvis/fenst/host.rs) holds one validated
extrusion. Give it the sketch and a session-unique model ID. The workbench
uses the source tab ID. Use the same ID, sketch revision and depth when
comparing the reports. If only the depth changes, use a fresh model ID in
the host. Replacing the same ID requires a newer sketch revision. This
example assumes `doc` is the plate sketch and `bore` is the entity ID
returned when adding its circle.

```rust
use trellislib::fenst::host::{ HeadlessHost, HostRequest, HostResponse, WallRule };

let mut host = HeadlessHost::New();
let rule = WallRule {
    model_id: 3, revision: doc.Revision(), units: "mm".into(), minimum: 3.0,
};
host.OpenExtrusion( rule.model_id, doc, 8.0).unwrap();
let HostResponse::Walls( report) = host.Handle( HostRequest::InspectWalls( rule.clone()))
    else { panic!( "Expected a wall report"); };
assert_eq!( report.checks[0].status.Code(), "wall.too_thin");
let preview = host.Handle( HostRequest::PreviewBoreRadius { rule: rule.clone(), bore, radius: 5.0 });
assert!( matches!( preview, HostResponse::BorePreview { .. }));
```

An empty report means there were no circular holes. A wrong model or
revision returns `StaleModel`. Invalid units, an impossible extrusion or a
locked layer reject the request. A radius preview rebuilds a private sketch
copy and reports its candidate measurements with the base revision. Reading
the published model again still returns the original 2 mm gap. The host
keeps its last valid asset if a replacement fails.

The [viewer and host test](../../src/parvis/fascia/_tests.rs) compares the
reports from a real sketch job and a headless call. The [host tests](../../src/parvis/fenst/_tests.rs)
exercise stale requests and isolated previews. These requests are Rust
calls within one process. The [approval step](#phase-4-bore-approval-and-undo)
uses the preview ID to identify the exact proposal being accepted.

To run the two geometry and host checks without a desktop or graphics card,
open a terminal in the repository root with the pinned Rust toolchain installed.
Run the command below and look for `2 passed` and `0 failed`. For the third
test, which draws the inspector and overlay, omit `--no-default-features`.

```powershell
cargo test -p trellis --lib --no-default-features --features tests -- ExtrusionWall
```

## Phase 4 bore approval and undo

**24 December 2026.** [Try the review in the workbench](../geometry-viewer.md#review-a-smaller-bore-and-undo-the-change).
The selected 6 mm bore leaves 2 mm of wall. For the 3 mm rule the suggested
radius is 5 mm. Previewing the change leaves the live sketch untouched.

The [proposal builder](../../src/atrium/fleck/bore_edit.rs) keeps the centre fixed
and replaces only the selected circle. It rejects a missing or locked layer,
an unchanged or invalid radius and unsupported dimensions linked to the bore.
The [sketch history](../../src/atrium/fleck/sketch_edit.rs) updates linked radius
and diameter annotations as part of the same reversible patch. These annotations
describe geometry. The sketch has no stored set of solver constraints to verify.
Mating-part requirements and hole-to-hole spacing need separate checks.

The builder extrudes the draft at the original signed depth, checks that each
contour has the same parent and material role and recomputes wall measurements.
The selected bore must still face the same wall. Only a verified passing result
for that bore enables approval. An estimate or remaining shortfall blocks it.
Read the other results in the report for other holes.

The [workbench](../../src/parvis/fascia/app/sketch_jobs.rs) uses a background
job for the rebuild. A review tab owns the proposal and source snapshot.
Approval rechecks the live sketch against that snapshot, including its layers,
workplane, dimensions and geometry. The source tab owns undo and redo. An
older preview remains a snapshot of its own revision.

### Approve a specific host preview

Continue the [Rust example](#inspect-from-a-rust-client) only after the user
has reviewed the before and after measurements and approved that preview.
The host retains one pending proposal. A newer preview supersedes its ID.
Approval requires the same model, revision, units and minimum. Success consumes
the ID. A failed or repeated approval never adds a history entry.

```rust
let HostResponse::BorePreview { preview_id, before, candidate, can_apply: true, .. } = preview
    else { panic!( "No passing preview"); };
let approved = host.Handle( HostRequest::ApplyBore { rule: rule.clone(), preview_id });
assert_eq!( approved, HostResponse::Walls( candidate.clone() ));
```

For a separate undo request, use the new revision from the accepted report.
The previous measurements return with a fresh revision number.

```rust
let current = WallRule { revision: candidate.revision, ..rule };
let HostResponse::Walls( restored) = host.Handle( HostRequest::UndoBore( current ))
    else { panic!( "Undo failed"); };
assert_eq!( restored.checks, before.checks );
assert!( restored.revision > candidate.revision );
```

To verify the full example, use the pinned Rust toolchain in the repository
root and run `cargo test -p trellis --lib -- BoreApproval`. Look for three
passing cases across [Fleck](../../src/atrium/fleck/_tests.rs),
[Fenst](../../src/parvis/fenst/_tests.rs) and [Fascia](../../src/parvis/fascia/_tests.rs).
The CPU-only command above also works with `BoreApproval` in place of
`ExtrusionWall` and runs the two cases without a desktop.

## Phase 5 results for road flow

**25 December 2026.** [Try the road gate comparison](../geometry-viewer.md#run-a-road-gate-comparison).
A 20 m line with 5 m per vehicle holds 4 vehicles. Two vehicles arrive each
second for 4 seconds. Gate A serves 1/s and Gate B serves 2/s. At second 4,
Gate A has 3 on the road, 1 outside and 4 through. Gate B has 0 waiting and
all 8 through. A 25 m line holds 5 vehicles and moves that 1 waiting vehicle
inside the road while keeping departures at 4.

The [traffic model](../../src/atrium/traffic/mod.rs) captures a `RoadInput`
snapshot from the sketch (entity ID, revision, units, line endpoints and
`GatePlan`). It advances one second per published row through
[Rube's `CycleRunner`](../../src/atrium/rube/cycle.rs) and updates the two
independent gate alternatives through disjoint
[`CpuOutputPartition`](../../src/skene/flock/kernel.rs) slots. Before
publishing each second, it checks that occupancy stays within road capacity
and that cumulative arrivals equal outside plus on-road plus departed vehicles.
A failed or discarded candidate never enters the published trace.

The [recording](../../src/atrium/traffic/recording.rs) saves the inputs,
revision, timestep and rows in a versioned `trellis.road-gate` Flux file.
`FromFile` decodes the bounded inputs and accepts the trace only after exact
replay reproduces every count. In the workbench, the
[road panel](../../src/parvis/fascia/sketch_view/road.rs) owns the controls,
time cursor and last completed `RoadRun`. Scrubbing, camera changes and
overlay rendering only borrow the trace. **Save new** and **Open run** use
the [sketch job queue](../../src/parvis/fascia/sketch_job.rs). The worker
receives the path and, for a save, the completed run. A load must pass replay
and still belong to the same panel request before the controls change.

| What to verify | Evidence |
| --- | --- |
| Reference counts, units and conservation | `RoadFlowReference` in [Traffic tests](../../src/atrium/traffic/_tests.rs) checks 20 m, 25 m and 20,000 mm against the hand-worked table and replays both runs. |
| Invalid inputs and limits | `RoadFlowLimits` checks 0 capacity, `MAX_SECONDS`, duration/arrival overflow, `NaN`, unknown units, non-lines and deleted entities. |
| Exact replay from saved files | `RoadFlowRecording` round-trips binary and text Flux recordings and rejects tampered rows. |
| Staged discard | `RoadFlowDiscard` checks that discarding a polled Rube step prevents publication without affecting prior rows. |
| Viewer, host and display independence | `RoadFlowViewerAndHost` in [Fascia tests](../../src/parvis/fascia/_tests.rs) compares the panel output against `HeadlessHost::Handle( HostRequest::RunRoad( ...))`, scrubs the cursor, pans and zooms, renders via `tiny-skia`, replays, rejects invalid spacing without altering the run or revision, and tests a closed gate and removed entity. |
| Workbench file handoff | `RoadFlowRecordingInWorkbench` checks 600 seconds, an existing destination, changed controls during a read, corrupt input and preservation of the sketch revision. |

## Follow-up checks on 25 December 2026

### How much clearance does a tilted bore have?

Take a wall at X = 0 and a bore of radius 2. Its centre starts at X = 10 and
moves 0.6 units toward the wall per unit of travel along its axis. At the far
end of an interval from −2 to 5, the centre is at X = 7. The radius projected
onto the wall normal is 1.6, so the smallest signed gap is **5.4**. A minimum
of 5 passes. A minimum of 5.5 fails. Reversing the axis and interval puts the
same minimum at the other end.

[CheckWallToCylinderGapInRange](../../src/atrium/xeom/diagnosis.rs) evaluates
that limiting end. The unbounded check requires a bore parallel to the plane
within the sketch angular tolerance. The [projection tests](../../src/atrium/xeom/_tests.rs)
also cover a translated, rotated axis. Near that axis the angle is uncertain.
A cylinder or ellipse reports ambiguity. A sphere uses longitude zero at a
pole and reports ambiguity at the centre.

### What happens when a sketch solve fails?

The [Fleck solver](../../src/atrium/fleck/sketch_constraint.rs) extracts a
`ConstraintMapping` for lines, circles and circular arcs. Use `PointId` to
look up a control point, then supply the rules to solve. Extraction alone
produces no rules. Python callers can distinguish this case with
[`solve_constraints_report`](../modules/python.md), which returns
`("Unconstrained", 0, False)` for geometry alone.

Direct and staged solves publish only converged points. `CommitToDocument`
checks the original revision, mapped primitives, layer locks and candidate
geometry before handing one patch to the caller's `SketchHistory`. An invalid
arc rejects an earlier line change in the same edit. An unchanged solution
leaves the revision and undo stack alone. `ApplyToDocument` is the convenience
path for callers that only need a changed flag. See
[ConstraintAtomicDocumentEdit and ConstraintResidualChecks](../../src/atrium/fleck/_tests.rs).

### How long can a client retry a job?

The [headless host](../../src/parvis/fenst/host.rs) keeps 64 jobs by default.
`WithJobLimit` configures a minimum of one slot. A retry with the original
request ID and cycle count returns the existing handle while it is retained.
When full, the host replaces the earliest submitted finished job only after
a replacement worker starts. Its retry ID expires with it. An expired handle
is rejected and a new submission with that request ID gets a higher handle.
If all slots are running, retry after one finishes. This history lives only
in the current process. The [expiry test](../../src/parvis/fenst/_tests.rs)
and [capacity test](../../src/parvis/fenst/host/_tests.rs) check both paths.

### Do the two cubes really intersect?

The original centroid test reported eight intersection triangles for
overlapping, touching and separated cubes. The [orthogonal solver](../modules/fleck.md#42-combining-orthogonal-solids)
now takes its input from the physical model. Two 20 mm cubes offset by 10 mm
share 4,000 mm³. At offsets of 20 and 40 mm the intersection is empty.
[The reference table](solid-modeling-and-diagnosis.md#orthogonal-solid-results-on-25-december-2026)
also covers union and difference. Clients can use `SketchCsg::Evaluate` to
distinguish empty results from rejected inputs.

### Can the same sign cost an extra sale?

**Review on 25 December 2026.** On a 1,200 mm shelf, each item needs
100 mm of uninterrupted space. A 200 mm sign leaves 1,000 mm. Its position
determines how many items actually fit. Assume the shelf starts full,
eleven customers each want one item and ten replacements arrive afterwards.

| Sign position | Free widths | Items that fit | Sold | Missed | Deliveries rejected |
| --- | --- | ---: | ---: | ---: | ---: |
| 500 to 700 mm | 500 and 500 mm | 5 + 5 = 10 | 10 | 1 | 0 |
| 550 to 750 mm | 550 and 450 mm | 5 + 4 = 9 | 9 | 2 | 1 |

Previously the calculation pooled the two 50 mm remainders in the second
layout and reported a tenth item. [ShelfRun::Bays](../../src/atrium/shelf/mod.rs)
now reports each free interval, its width and its whole-item capacity.
Adjacent reservations have the same effect as one continuous sign.
The [shelf tests](../../src/atrium/shelf/_tests.rs) check both layouts,
a completely blocked shelf and inventory totals that exceed the count limit.

### What happens when replay differs?

The [shared recording trait](../../src/atrium/recording.rs) lets a gate,
network or shelf define its own row fields. When a recording opens,
Trellis runs the saved inputs and compares one row at a time. A count
mismatch identifies the schema and the first differing step. Step zero
is the opening state. A different row count has its own error.

The version 1 file layout is unchanged. An older recording that counted
a product across a divider can now fail the capacity check. Keep the
original for comparison and recompute with the corrected layout.
Outside queues, departures and shelf totals still use 32-bit unsigned
counts. If a result would exceed 4,294,967,295, the run now identifies
the affected count and step instead of publishing a clipped value.

### Where else can a plausible result be wrong?

| Component | Finding and change | Evidence |
| --- | --- | --- |
| [Road network](../../src/atrium/traffic/network.rs) | A long travel delay allocated a slot for every second and shifted the slots on every step. The schedule now stores arrivals due during the run. Links and signals resolve to road positions once. Signal offsets use wider arithmetic. | [Network tests](../../src/atrium/traffic/_tests.rs) include a three-step run with a delay of 4,294,967,295 seconds and a transfer with two full seconds of travel. |
| [Boolean operations](../../src/atrium/fleck/geometry/recipe.rs) | A new operation had no earlier measurement to compare. Each step now checks its volume against the possible range for its two inputs. | [CsgRecipePublication](../../src/atrium/fleck/_tests.rs) rejects an empty union, an oversized intersection and a cutter too small to remove the whole body. |
| [Crank and piston](../../src/atrium/fleck/crank_slider.rs) | Squaring the lengths could overflow or underflow. The new calculation uses length ratios and avoids subtracting nearly equal lengths at the inner end of the stroke. | [CrankSliderScaleAndDeadCentre](../../src/atrium/fleck/_tests.rs) checks a 3–4–5 triangle at very large and small scales and a rod barely longer than the crank. |

These tests check the model rules. Predictions for a real junction or
store still require comparison with observed traffic or sales.

## Remaining findings in priority order

| Priority and location | What can go wrong | Proposed fix and proof |
| --- | --- | --- |
| P0 · [General Boolean operations](../modules/solid-kernels.md) | The [two-hole recipe](../examples/plate-two-holes.tflx) can be reopened and edited in a fresh Python process. Step numbers refer to one saved expression. They can change when combining branches. | Connect [face lineage](../../src/atrium/fleck/geometry/boundary.rs) to viewer selections, verify those selections after a rebuild and test cancellation during kernel work. |
| P1 · [Extrusion](../../src/atrium/fleck/extrusion.rs) | **Resolved (25 Dec 2026).** `ExtrusionEdge` retains `curved` metadata and analytic `TrimmedCurve` definitions evaluated directly via `xeom::Ellipse3`/`Trim3`. `Extrusion::EdgeForWall` resolves wall keys and `ExtrusionEdge::SplitAt` preserves parent `ExtrusionFace` keys and curve metadata (`ExtrusionEdgeCurveAndSplitInheritance`). |
| P1 · [Sketch constraints](../../src/atrium/fleck/sketch_constraint.rs) | **Resolved (25 Dec 2026).** Lines, circles, circular arcs, ellipse centres (`PointTarget::EllipseCenter`) and polyline vertices (`PointTarget::PolylineVertex`) are mapped and atomically committed through `ConstraintMapping` with append-only arena undo/redo. `SketchDocument` now owns persistent `SketchConstraintRule` records round-tripped through optional `"Constraints"` in `SketchFlux` (`SketchConstraintFluxRoundTrip`). |
| P1 · [Import queue](../../src/parvis/fascia/geometry_load.rs), [file provider](../../src/parvis/fenst/geometry.rs) and [Heist](../../src/parvis/fascia/heist_bridge.rs) | **Resolved (25 Dec 2026).** `geometry_load.rs` enforces a bounded 8-job `sync_channel` with `try_send` backpressure on a single reused `Atelier(1)`. `ReadWaveObj` in [waveobjio.rs](../../src/atrium/fleck/waveobjio.rs) reads `.obj` files in line-aligned 64 KiB batches with cancellation checks between reads (matching `ReadPts`). `HeistProgressReporter::ReportProgress` coalesces duplicate integer-percent updates per job via `AtomicU32` while preserving terminal events. |
| P1 · [Silo views](../../src/pedestel/silo/stash.rs) and [pointer helpers](../../src/pedestel/silo/cast.rs) | **Resolved (25 Dec 2026).** Caller inventory confirms `MutAliasPtr` and `IConstPtrMutRefExt` have zero production callers outside `cast.rs` / tests, and `Stk` is called only by `Stash::Stk`/`Stash::PushX` (documented in `cast.rs`). Added `StashNonCopyEmptyFullAndDrop` in [Silo tests](../../src/pedestel/silo/_tests.rs) covering empty, full, split, pop, and drop paths with non-`Copy` values. |
| P2 · [CI workflow](../../.github/workflows/ci.yml) | **Resolved (25 Dec 2026).** Library and integration tests run on both platforms; the workflow now writes an explicit skipped GPU notice to `$GITHUB_STEP_SUMMARY` and provides an opt-in `workflow_dispatch` `gpu` job (`TRELLIS_GPU_TEST=1`) on self-hosted hardware. |

## Proposed delivery sequence

Each phase ends with a demonstration and a failure case. The order keeps a plausible rendering from becoming evidence for an invalid engineering result.

1. **Measure and stabilize the current path.** Completed for the sketch preview, file import and host replay scenarios in [Phase 1 results](#phase-1-results). Keep the timing fixtures and terminal-state checks as regression tests.
2. **Establish model geometry and topology.** [Planar extrusion results](#phase-2-results-for-planar-extrusions) cover Xeom placement and tolerances, Fleck topology, a plate, a cut and undo. The source face key survives translation, tessellation changes and rebuilding a saved sketch. Persist the feature settings and selected key together to restore the complete working view on reopen.
3. **Make diagnostics usable in the viewer and by a model.** [Phase 3 wall diagnostics](#phase-3-wall-diagnostics) cover the circular bore example. The viewer and host identify the same two faces. Stale edits fail before staging a candidate. Extend this contract as new geometric checks become available.
4. **Verify a proposed edit.** [Phase 4 bore approval and undo](#phase-4-bore-approval-and-undo) covers fixed-centre circular openings. Preview, explicit approval and undo restore the original diameter and wall diagnosis. Broader edits still need persistent geometric constraints and checks for dependent parts.
5. **Apply the same workflow to flow simulation.** [Phase 5 results](#phase-5-results-for-road-flow) cover one approach road, two alternative gate settings, conservation checks, replay and display independence. Reopen the [20 m](../examples/road-20m.tflx) and [25 m](../examples/road-25m.tflx) recordings to compare spillover at second four. The [network implementation](geometry-simulation-roadmap.md#implemented-reference-modules-25-december-2026) now defines competing approaches, turn priorities and admission timing.

For later domains, keep each solver responsible for its own equations, units and validation. Reuse the job, revision, diagnostic and display contracts. Add another trait when two real callers share a rule that can be tested independently.

### What survives a restart?

**Review on 26 December 2026.** The [reopen test](../../truss/kaa/tests/test_smoke.py)
saves a plate, opens it in a new interpreter and moves one hole. The first
file still has the original cutter. The second file retains the edit.
The [Flux tests](../../src/atrium/fleck/_tests.rs) check exact workplane
axes, edge identities, negative depth, bad branch references, inconsistent
measurements and a same-volume result displaced by 20 cm.

The [20 host cases](../../src/parvis/fenst/host/_eval_tests.rs) now report
individual assertion failures. A preview must leave the original 2 mm wall
unchanged. Approval must publish the same report that showed 3 mm in the
preview. The cases exercise the local host. Evaluating a live assistant
on the same tasks remains a separate experiment.

For the [simulation bindings](../modules/python.md#44-review-a-simulation-from-python),
Python sequences are converted directly to Trellis buffers. Rust callers
constructing `HostRequest::SeriesCoverage` now supply `Buff<(f64, f64)>`
for observations. The Python call still accepts sequences of pairs.

## Verification guide

**Verified locally on 26 December 2026.** The non-incremental build passed
686 library tests and 8 integration tests with `TRELLIS_GPU_TEST=1`. The
all-target build check and Clippy with warnings denied passed. The focused
headless run passed 31 tests. With the [Open CASCADE comparison](../modules/solid-kernels.md)
enabled, 58 Python-enabled Rust tests and all 12 Python package tests passed.
With the optional backend disabled, the other 11 package tests passed
and the two-hole test was skipped.

**Traffic comparison on 25 December 2026.** Both road recordings matched
replay in fresh processes. A separate local
comparison varied arrivals and exit capacity from zero to five vehicles per
second and road capacity from zero to seven vehicles. For each recording,
all 288 cases matched the single-road solver at every step over 60 seconds.
The network contained one road with zero travel delay and no signal. This
checks agreement of the two implementations under their common assumptions.

From the Trellis repository root with the pinned Rust toolchain and project dependencies installed, run the following commands. The first selects focused regression tests. The remaining commands check the broader build, lint rules and integration suites. Look for zero failed tests and a successful exit for each command.

```powershell
cargo test -p trellis --lib -- Csg Extrusion Constraint HostProtects HostExpires TiltedBore RoadFlow
cargo test -p trellis --lib --no-default-features --features tests -- CsgRecipe Extrusion Xeom Trajectory AggregateSeries Shelf Network CrankSlider AssistantEval Phase6 SketchConstraintFlux
cargo test -p trellis --lib -- SortedPairs CastTraits ViewportResolves Sketch3dViewport SketchPreview SketchAsync SketchSave
cargo check --all-targets
cargo clippy --all-targets -- -D warnings
cargo test -p trellis --lib --tests
```

To include the Python binding test, use an installed Python interpreter and development libraries that PyO3 can find. The following command skips the desktop. Look for `SketchConstraintReport ... ok` in the results.

```powershell
cargo test -p trellis --lib --no-default-features --features tests,python -- Constraint HostProtects HostExpires TiltedBore RoadFlow
```

The [Swarm tests](../../src/skene/swarm/_tests.rs) gate hardware rendering behind `TRELLIS_GPU_TEST=1`. A normal library run checks mode selection and widget construction. In a fresh PowerShell session with a supported graphics adapter, run the following from the same directory.

```powershell
$env:TRELLIS_GPU_TEST = '1'
cargo test -p trellis --lib -- ViewportGpu --nocapture --test-threads=1
```

Both tests passed on Intel Iris Xe with Vulkan during this review. The new check in `ViewportGpuTransparency` reads the centre pixel of a diagonal line in a mesh with zero triangles. It sees a line in the default shaded wire mode and a clear background in Points. Manual follow-up should check both light and dark themes at narrow window sizes.
