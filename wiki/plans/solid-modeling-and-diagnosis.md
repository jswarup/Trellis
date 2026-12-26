# Solid modeling, visualization and fast diagnosis

**Engineering proposal, 23 December 2026, reviewed at `6a13572`.** The cube results below are observations. The plate example, tools, milestones and performance targets describe proposed work. See also the [simulation roadmap](geometry-simulation-roadmap.md).

## The first demonstration

“Enlarge this hole to 12 mm. Keep at least 3 mm of material between the hole and the outside of the plate.”

Imagine a rectangular plate 60 mm wide, 40 mm high and 8 mm thick. A 10 mm diameter through-hole sits 8 mm from the left edge, measured to its center, halfway up the plate. The 3 mm limit is a design requirement supplied for this example.

| Hand calculation | Diameter | Center from left | Material remaining on left | Verdict |
| --- | ---: | ---: | ---: | --- |
| Original | 10 mm | 8 mm | 8 − 5 = 3 mm | Meets the limit |
| Requested | 12 mm | 8 mm | 8 − 6 = 2 mm | Short by 1 mm |
| Proposed alternative | 12 mm | 9 mm | 9 − 6 = 3 mm | Meets the limit if the center may move |

Within the same view, show the proposed bore, the closest wall and a dimension across the 2 mm gap. Selecting the warning opens the diameter edit and the rule it violates. The assistant can now say **“The larger hole leaves 2 mm on the left. Moving its center 1 mm right restores the required 3 mm. Is the center fixed by a mating part?”** If it is fixed, report the largest allowed diameter at that location, 10 mm. Do not move an attachment point without resolving its constraints.

The important handoff is from a visible defect to its cause and then back to a verified change. A developer should be able to exercise this entire sequence without starting the desktop or contacting a model provider.

## A failure to fix before trusting solids

**Original finding, 23 December 2026.** I ran a CPU probe against the public Fleck library using the two boxes in [SketchCsgBooleanOperations](../../src/atrium/fleck/_tests.rs). Each is a square from 0 to 20 in both sketch directions, extruded 20 along the workplane normal. Keep A at the origin. Translate B's workplane along X. Use millimetres for this check.

| B origin X | Expected intersection | Actual intersection from `SketchCsg::Apply` | Expected union X bounds |
| ---: | --- | --- | --- |
| 10 mm | 10 × 20 × 20 = 4,000 mm³, X from 10 to 20 | Success, 8 faces, X from −0.57735 to +0.57735 | 0 to 30 mm |
| 40 mm | Empty, with a 20 mm gap | Success, 8 faces, same X bounds | 0 to 60 mm |

The union also returned X bounds of approximately −0.57735 to +0.57735 in both cases. The original input bounds were correct. The existing test checks successful operations and positive face counts. It passes even when the physical answer is wrong.

1. [Extrusion](../../src/atrium/fleck/sketch_extrude.rs) builds positions using the workplane. [GeometryAsset::FromMeshF64](../../src/atrium/fleck/geometry.rs#L355) centers and scales each asset independently for display, converts positions to single precision and retains its world bounds.
2. [SketchCsg](../../src/atrium/fleck/sketch_csg.rs) reads those display positions as if they shared a coordinate frame. The two translated cubes then occupy the same space. Converting the normalized numbers back to double precision cannot restore the missing placement by itself.
3. There is a second problem. The algorithm keeps or drops whole triangles based on their centers. When a cut passes through a triangle, the new edge has to be constructed. Fixing the coordinate frame alone cannot make those cuts reliable.

**First regression.** Preserve both cases above. Check union volumes of 12,000 and 16,000 mm³ and A minus B volumes of 4,000 and 8,000 mm³ respectively. Distinguish a valid empty intersection from failure. Add translated, rotated, nested, coincident, tangent, barely separated and thin-wall fixtures. A failed geometric check must block publication as a verified solid, even if the preview draws successfully.

### Orthogonal solid results on 25 December 2026

The [Fleck Boolean solver](../modules/fleck.md#42-combining-orthogonal-solids)
now evaluates these cubes from their double-precision profiles and placements.
All lengths below use millimetres. The starting X coordinate of A is zero.

| B origin X | Intersection (mm³) | Union (mm³) | A minus B (mm³) | Union X bounds (mm) |
| ---: | ---: | ---: | ---: | --- |
| 10 | 4,000 | 12,000 | 4,000 | 0 to 30 |
| 20 | Empty | 16,000 | 8,000 | 0 to 40 |
| 40 | Empty | 16,000 | 8,000 | 0 to 60 |

The [regressions](../../src/atrium/fleck/_tests.rs) compare these numbers
with the signed volume of the emitted triangles and check that every shared
edge occurs twice in opposite directions. They also cover reversed depth,
a nested cut, reusing the cut result, a shared rotation, axis permutations,
large translations, small gaps, thin walls and invalid contacts.

The [G0 kernel comparison](../modules/solid-kernels.md) checks the same
12 cube results with Open CASCADE and adds a rotated diamond, a tilted
cavity and a round bore. Keep the native solver as the default. Use the
optional backend for experiments with oblique and circular cuts. Both
distinguish an empty result from an error.

The [two-hole example](../modules/solid-kernels.md#change-one-of-two-holes)
adds a headless editing exercise. An assistant can read the measured steps,
identify a circular cutter, propose a replacement and compare a new solid
with the original. Moving the hole leaves the volume unchanged, so the
example checks material at a known location too. The step numbers are
local to one result. The [Flux replay workflow](../modules/solid-kernels.md#save-and-reopen-the-two-hole-plate)
restores that result and its source revisions in another process.
Linking a selected face to the saved steps and the approval workflow
remains a separate integration task.

## How the components fit

A **feature** is an editable operation such as extruding a rectangle or cutting a hole. A **body** is the resulting solid. An **instance** places a body in an assembly. A **mesh** represents a surface with triangles for display or a particular calculation. Keep these identities distinct throughout editing and inspection.

```mermaid
flowchart TD
    UI[Fascia desktop] --> Commands[Fenst document and operation service]
    AI[Frontier model adapter] --> Commands
    Py[Python and local tests] --> Commands
    Commands --> Draft[Candidate revision]
    Draft --> Params[Fresco expressions and Fleck constraints]
    Params --> Solid[Fleck features, bodies and placements]
    Solid --> Check[Geometry and design checks]
    Check -->|diagnostics| Commands
    Check -->|valid and accepted| Model[Published revision]
    Model --> Store[Flux document and run history]
    Model --> Mesh[Display mesh with face references]
    Mesh --> View[Swarm viewport and Fascia selection]
    Model --> Bind[Measurements, joints and domain inputs]
    Bind --> Run[Simulation and recorded samples]
    Run --> View
    Run --> Commands
    View -->|selected entity and time| Commands
```

| Boundary | Owner and responsibility | Contract to verify |
| --- | --- | --- |
| Authoring | A Fenst document session owns the current revision, editing history and accepted selections. Extend [Fleck's reversible edits](../../src/atrium/fleck/sketch_edit.rs) to named features and placements. Persist construction inputs, dependencies, units, rules and versions through Flux. | Desktop, Python and an assistant submit the same typed changes against an expected revision. Undo and reopen restore equivalent geometry. |
| Calculations | Fresco evaluates named parameter expressions. Fleck solves geometric constraints. Use Metron for compatible discrete constraints such as integer spacing. | Report the offending expression, unit or unsatisfied constraint. Apply a numerical solution only after convergence. The [Python sketch binding](../../src/parvis/python/sketch.rs#L70) currently applies the solution and returns the iteration count. Reuse the acceptance behavior in [ConstraintSolveSlot](../../src/atrium/fleck/sketch_constraint.rs#L582). |
| Solid geometry | Fleck owns double-precision curves, surfaces, connected edges and faces, plus explicit local-to-assembly transforms. A shared part definition can have several placements. | A new placement moves one instance. Editing the definition identifies every affected instance. Construction, Boolean operations, distances and volume use a common physical frame and declared tolerance. |
| Viewing | Fleck derives render assets. Swarm uploads them. Fascia owns camera, shading, clipping, hover and selection. Retain a mapping from each displayed triangle to its instance, body, face and source feature for the displayed revision. | A click, a diagnostic and an assistant query identify the same face. Zooming, changing mesh quality or hiding a part cannot change a measurement. A preview has a visible status. |
| Simulation | A domain model takes a pinned revision and explicit inputs such as the bore axis, hinge point or road length. It owns time-varying state. Reuse [Rube staging](../unified-simulation.md) where appropriate. | A motion sample moves an instance for playback. The design stays intact. A changed attachment invalidates affected results. Historical runs retain the original placement and geometry. |
| Execution | Heist schedules bounded work on snapshots. Workers borrow read-only inputs, write private candidates and join before results become visible. Use [CpuOutputPartition](../../src/skene/flock/kernel.rs) for independent writable ranges such as mesh output. | Publish only when the job generation and base revision still match. Cancellation, late completion or a failed check leaves the last accepted model intact. |

### Choosing the solid representation

Use a boundary representation for editable mechanical parts. It describes each face by its underlying surface and the edges that trim it. A cylindrical bore can keep its radius and axis when the viewer changes the number of triangles. Retain mesh and point-cloud imports as useful reference geometry, with explicit checks before enabling solid-only operations.

The [experimental adapter](../../src/parvis/python/occt.rs) uses Open CASCADE
[Boolean operations](https://occt3d.com/dev/doc/overview/html/specification__boolean_operations.html)
and [shape checks](https://occt3d.com/dev/doc/refman/html/class_b_rep_check___analyzer.html).
Foreign shapes live only for one evaluation. Before choosing a production kernel,
measure peak memory and latency on larger parts, test cancellation and reference
preservation after edits, and review packaging and licensing. Imported meshes
still need a way to establish a valid solid before a Boolean operation.

Keep the editable recipe and stable feature IDs in Trellis. For a face, record how it was created, such as the cylindrical wall of hole 12 on instance 4. After a rebuild, follow the operation's history and check the expected surface and neighbors. If a face splits, disappears or has multiple matches, return the candidates and mark dependent joints or measurements unresolved. Never silently bind a joint to the nearest triangle.

## Give the assistant a short path to evidence

Expose the following local operations through Fenst. The names describe a proposed interface. A model adapter can translate its provider's tool calls into these operations. The desktop must be able to perform every step itself.

| Operation | Minimum useful response |
| --- | --- |
| Inspect selection | Revision, selected instance and feature IDs, editable parameters, units, locked values, governing rules and supported operations. |
| Diagnose | First failed check per independent cause, severity, expected and measured values, closest points or time interval, upstream change and affected downstream features. Mark skipped checks separately. |
| Trace | Follow a result to its input, rule and source feature, or ask what would change if a parameter moved. Return a small neighborhood first. |
| Preview change | Stage a typed, reversible edit. Return the changed parameters, affected objects, before-and-after measurements, remaining failures and a view focused on the issue. |
| Verify and apply | Recheck the exact candidate, its dependencies and user requirements. Apply the approved change only to the matching revision. Return a new revision and undo record, or a specific rejection. |
| Reproduce | Export a small local case with input values, operations, units, tolerances, software versions, expected result and observed evidence. Replay it without the model conversation. |

**Example diagnostic for the plate**. All identifiers below are illustrative.

| Field | Value |
| --- | --- |
| Scope | Document 3, revision 17, proposed edit 6, instance 4, hole 12 |
| Failed rule | Minimum side wall, required 3 mm, measured 2 mm, shortfall 1 mm |
| Evidence | At mid-depth, closest points (0, 20, 4) and (2, 20, 4) mm in plate coordinates. Highlight both faces and the connecting segment. |
| Cause | Diameter increased from 10 to 12 mm. The center stayed 8 mm from the left edge. |
| Dependencies | Check the hole position constraint and any mating pin before proposing movement. |
| Status | Candidate rejected for publication. The original plate remains available. |

Batch inspection, checks and a focused view into one response. Send the model only the permitted fields needed for this question. Offer a section image or a more detailed trace when useful. Preserve authority over files, edits and external data sharing in the host. The model can propose a repair, but it cannot waive a check or declare its own patch valid.

**Choose the response by failure type.** A missing dimension calls for an input. A thin wall calls for a constrained design alternative. An ambiguous face calls for a new selection. A disjoint pair reporting a positive intersection calls for a kernel defect report and a blocked calculation. An upstream failure should explain why later features were skipped, so the assistant does not attempt dozens of unrelated repairs.

## Keep the workbench responsive

Record the dependencies read by each operation. Cache only outputs whose inputs, placement where relevant, units, tolerance and implementation version still match. Compare incremental updates against a full rebuild in tests. Start with these four cases.

| Change | Recompute | Reuse |
| --- | --- | --- |
| Rotate the camera or toggle a section plane | Visible rendering and selection data as needed | Solid, measurements and simulation |
| Move one plate instance | Its transform, spatial index entry, affected clearances and connections | Local shape, triangle buffers and other instances' local geometry |
| Enlarge one hole | Cut, dependent features, affected checks, changed display buffers and dependent simulation inputs | Original plate extrusion, unrelated bodies and earlier run records |
| Change the motor speed | Affected motion samples and time-dependent clearance checks | The rigid parts, their meshes and static dimensions |

During dragging, coalesce edits and cancel obsolete work. Show a cheap preview immediately. On release, run the required checks on the candidate. Show a pending state until verification finishes. The [current sketch jobs](../../src/parvis/fascia/sketch_job.rs) already carry snapshots, revisions and generations. Add cancellation points inside expensive operations where supported, and discard obsolete completions even if a kernel call cannot be interrupted.

### Proposed targets to measure

First record the machine, build, model size and cold-start cost. Then measure 100 warm interactions on the plate and a separate assembly of 100 repeated parts. Report the median and the 95th percentile, the time within which 95 of 100 interactions finish. These are initial targets for the plate, not measurements or commitments for complex assemblies.

| User-visible event | Initial 95th percentile target |
| --- | ---: |
| Hover or highlight a selected face | 50 ms |
| Show a local dimension violation after a change | 100 ms |
| Return the first useful local diagnostic with references and measurements | 250 ms |
| Rebuild, verify and display a one-hole edit | 1 s |

Record user request, model response, local execution, first visible evidence and verified result separately. Measure end-to-end time with a live provider as well as local time with recorded calls. Aim for one call to diagnose and one to verify a proposed edit in the common case, excluding human approval. For slow operations, stream the first independent failure and allow cancellation. Never report partial verification as success.

## Implementation phases and exit tests

| Phase | Work to deliver | Demonstration required to move on |
| --- | --- | --- |
| G0. Geometry evidence | Add the two-cube regression to Fleck's component tests. Define units, tolerances, empty results and failure categories. Compare kernel options. | Reproduce the present failure. Show the chosen approach gives correct placement, volume and emptiness for the reference boxes. Document limitations and estimated integration effort. |
| G1. Editable solid | Create a constrained rectangle, extrude it, add a through-hole, change the depth and diameter, undo, redo, save and reload. Support move, rotate, copy and shared instances. | Check dimensions and volume against `60 × 40 × 8 − π × 5² × 8` mm³ for the original plate within a declared tolerance. Verify a closed boundary, consistent orientation and absence of self-intersections. A failed edit preserves the previous revision. |
| G2. Visual inspection | Add a feature tree, body and face selection, orbit, fit to selection, shaded edges, isolation, transparency, section cuts and measurement. Link the inspector and diagnostic list to the viewport in both directions. | Select the inner wall through a section, reveal the hole operation, then select the warning to highlight the same faces. Repeat after changing mesh resolution, reloading and rotating an instance. |
| G3. AI-assisted repair | Expose inspection, diagnostics, preview and verification through the same service as the workbench. Test recorded calls first and a live model with approved inputs next. | Demonstrate the movable and fixed hole cases. Reject a stale edit. Replay the disjoint cubes as an engine issue. Require an evidence reference for every measured claim. This is the first integrated pilot. |
| G4. Broader modeling | Qualify revolve, sweep, loft, cut, union and intersection one at a time. Add fillets, chamfers, patterns and direct face edits as separate milestones. Include profile holes, degenerate inputs, near-tangency and imported surfaces. | Publish a support table per operation. Each supported case passes geometry, undo, reference preservation and save/reload tests. Unsupported cases give a localized diagnostic. |
| G5. Assembly and simulation | Connect a pin and crank to the plate, bind the bore axis to a joint, then animate one revolution with time-linked clearances. Check candidate collisions using bounding boxes before detailed geometry. | Select the first failing time sample and trace it to an instance, pair of faces and driving dimension. Correct the design and rerun affected checks. Distinguish sampled clearance from a guarantee over continuous motion. |

**First work split.** A geometry engineer owns the cube fixtures, kernel comparison and plate construction. A workbench engineer can use a recorded plate diagnostic immediately to prototype selection, highlighting and change review. Agree first on revision identity, feature references, coordinate frames, units and the diagnostic record. Replace the recording with real measurements at G2. Estimate a release date after G0 measures kernel integration cost.

**Acceptance exercise.** Use 20 recorded cases covering valid edits, missing inputs, constraint conflicts, stale selections, geometry defects and simulation failures. Have a reviewer label the first actionable cause and permitted action in advance. Aim for 18 correct first diagnoses, zero invalid accepted edits and zero unsupported claims of verification. Compare elapsed time and tool calls with a baseline where the assistant has only a screenshot and error text. Repeat after changes to the kernel or model provider.
