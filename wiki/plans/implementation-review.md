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

The [geometry flow test](../../tests/geometry_flow.rs) sends a square and a nested pair of squares through Heist and sends a generated PTS point cloud through the [import queue](../../src/parvis/fascia/geometry_load.rs). The square measures 20 × 20. The nested case adds a 10 × 10 inner loop. Both use depth 10. These are timing fixtures. The **nested case still fills the inner loop** and cannot certify a hole.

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

## Remaining findings in priority order

| Priority and location | What can go wrong | Proposed fix and proof |
| --- | --- | --- |
| P0 · [Mesh operations](../../src/atrium/fleck/sketch_csg.rs) and [asset construction](../../src/atrium/fleck/geometry.rs) | Each asset can be centred and scaled independently for display. The Boolean code compares those vertices and classifies whole triangles by their centres. Translated parts can coincide and crossing faces cannot be split correctly. | Keep model coordinates in double precision with units and transforms. Gate mesh Booleans as experimental. Repeat the [two-cube case](solid-modeling-and-diagnosis.md) and check disjoint, touching and overlapping volumes before allowing downstream measurements. |
| P0 · [Extrusion](../../src/atrium/fleck/sketch_extrude.rs) | Each closed loop is extruded separately. An inner loop intended as a hole can add material. | Classify nested regions, reject ambiguous intersections and triangulate holes. Hand calculation for a 20 × 20 plate, 10 × 10 opening and depth 10 gives (400 − 100) × 10 = 3,000 cubic units. Two filled profiles would sum to 5,000. Test both loop orders and reversed winding. |
| P0 · [Xeom clearance](../../src/atrium/xeom/diagnosis.rs) and [projection](../../src/atrium/xeom/curve.rs) | Wall clearance samples the cylinder at axial coordinate zero. A tilted bore can get closer elsewhere. An exact zero test for azimuth can give a spurious direction after a rotated coordinate transform. | Require the wall to be parallel to the axis or supply a bounded axial interval and check its extrema. Establish a scale-aware ambiguity tolerance. Test translated and oblique axes, near-axis points and both ends of a tilted bore. |
| P0 · [Sketch constraints](../../src/atrium/fleck/sketch_constraint.rs) and [Python entry](../../src/parvis/python/sketch.rs) | Extracting control points alone can leave zero constraints. Solve then reports convergence in zero iterations. Applying a mapping touches the document even when nothing moved. | Report unconstrained, unsupported and converged separately. Stage changes, check residuals, map all supported targets and publish one undoable edit only when values changed. A no-op must preserve the revision. |
| P1 · [Headless host](../../src/parvis/fenst/host.rs) | Replay is bounded per job. The host still retains job records and retry IDs for its lifetime. | Specify retention, expiry and recovery for long-running sessions. Verify expired handles cannot resolve to a different job. |
| P1 · [Import queue](../../src/parvis/fascia/geometry_load.rs), [file provider](../../src/parvis/fenst/geometry.rs) and [Heist](../../src/parvis/fascia/heist_bridge.rs) | One import consumer now reuses its atelier. PTS reads batches. OBJ still reads the full text, and worker progress uses an unbounded channel. | Bound bytes in flight, coalesce progress by job and preserve results and errors. Test a small request behind a large import. |
| P1 · [Silo views](../../src/pedestel/silo/stash.rs) and [pointer helpers](../../src/pedestel/silo/cast.rs) | Some shared or raw-pointer entry points still require the caller to reason about initialization, exclusive access and lifetime. The sorted registry also relies on caller discipline. | Inventory callers of `Stk` and raw conversions, document each ownership handoff, and require exclusive views or a synchronized producer interface. Test empty, full, split and drop paths with non-copy values. |
| P2 · [CI workflow](../../.github/workflows/ci.yml) | Library and integration tests now run together. Hardware rendering remains opt-in. | Publish a separate graphics-adapter result and report skipped device checks explicitly. |

## Proposed delivery sequence

Each phase ends with a demonstration and a failure case. The order keeps a plausible rendering from becoming evidence for an invalid engineering result.

1. **Measure and stabilize the current path.** Completed for the sketch preview, file import and host replay scenarios in [Phase 1 results](#phase-1-results). Keep the timing fixtures and terminal-state checks as regression tests.
2. **Establish model geometry and topology.** Let Xeom own analytical coordinates and tolerances. Add a separate topology owner for vertices, edges, loops, faces and shells. Preserve a mapping from display triangles to persistent feature IDs. First demonstrate one planar plate, then a cut and one undo. Exit when volume, wall gap and selection survive translation, tessellation changes and reopening.
3. **Make diagnostics usable in the viewer and by a model.** Return a stable issue code, model and revision, feature IDs, measured value, units, limit, location and available edits. Select an issue to focus its faces and show the measurement. Combine labels and line patterns with colour. Keep the last valid view during recomputation. Exit when a user and a headless client identify the same wall and a stale edit fails without changing the model.
4. **Verify a proposed edit.** Hand-worked example for a parallel wall 8 mm from a bore axis and a 6 mm radius gives 2 mm clearance. A 3 mm minimum permits a radius of at most 5 mm with the axis fixed. Preview the smaller bore, rerun clearance and topology checks, show the before and after dimensions and commit only the accepted revision. Exit when undo restores both the geometry and the original diagnosis.
5. **Apply the same workflow to flow simulation.** Start with a road junction whose incoming rate exceeds its outgoing capacity. Use Rube's staged steps for ordered updates and Flock partitions for independent output ranges. Record model revision, timestep, inputs and results. Show queue growth on the selected road alongside a time plot. Exit when replay reproduces counts, arrivals equal departures plus the change in queue length and changing the display leaves the simulation unchanged.

For later domains, keep each solver responsible for its own equations, units and validation. Reuse the job, revision, diagnostic and display contracts. Add another trait when two real callers share a rule that can be tested independently.

## Verification guide

**Verified locally on 23 December 2026.** The non-incremental test build passed 631 library tests and 8 integration tests, including the geometry flow smoke test, worker publication cases and host replay tests. The all-target build check and Clippy with warnings denied passed. Both viewport tests also passed with hardware rendering enabled. The geometry correctness cases in the remaining findings still need separate work.

From the Trellis repository root with the pinned Rust toolchain and project dependencies installed, run the following commands. The first selects focused regression tests. The remaining commands check the broader build, lint rules and integration suites. Look for zero failed tests and a successful exit for each command.

```powershell
cargo test -p trellis --lib -- SortedPairs CastTraits ViewportResolves Sketch3dViewport SketchPreview SketchAsync SketchSave
cargo check --all-targets
cargo clippy --all-targets -- -D warnings
cargo test -p trellis --lib --tests
```

The [Swarm tests](../../src/skene/swarm/_tests.rs) gate hardware rendering behind `TRELLIS_GPU_TEST=1`. A normal library run checks mode selection and widget construction. In a fresh PowerShell session with a supported graphics adapter, run the following from the same directory.

```powershell
$env:TRELLIS_GPU_TEST = '1'
cargo test -p trellis --lib -- ViewportGpu --nocapture --test-threads=1
```

Both tests passed on Intel Iris Xe with Vulkan during this review. The new check in `ViewportGpuTransparency` reads the centre pixel of a diagonal line in a mesh with zero triangles. It sees a line in the default shaded wire mode and a clear background in Points. Manual follow-up should check both light and dark themes at narrow window sizes.
