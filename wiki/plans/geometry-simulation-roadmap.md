# Building simulations with geometry and a frontier model

**Proposal, 23 December 2026.** The assessment refers to Trellis at `6a13572`. The worked examples, targets and delivery estimates below are proposals. The [engineering roadmap](remaining-implementation-roadmap.md) tracks individual subsystems.

## Start with an editable solid and a fast diagnosis

Ask Trellis to enlarge a hole in a plate while preserving a minimum wall thickness. The user should see which wall would become too thin, understand why and preview a verified alternative. The frontier model should receive the same measurements and feature references that the user sees. The [solid modeling and diagnosis plan](solid-modeling-and-diagnosis.md) describes how the components work together and documents a reproduced error in the current geometry calculations.

| Order | Geometry and visualization | Simulation and AI |
| --- | --- | --- |
| First | Reproduce the two-cube failure, separate model coordinates from display coordinates and choose a solid modeling kernel. | Agree on the diagnostic record. Use the traffic example below to check that the same tools can explain a flow bottleneck. |
| First integrated demonstration | Create, select, modify, check and reopen a plate with a hole. Highlight the affected surfaces and compare two revisions. | Use one local operation interface for the workbench and an assistant. Return a measured explanation and verify an edit before accepting it. |
| Then | Extend solid operations, assembly editing and motion inspection. | Run the traffic pilot with the shared revision and result tools. Connect an assembly to a motion model and test reuse in retail. |

The two tracks can progress independently after agreeing on document identity, units, edits, diagnostics and results. A traffic study can use a line. A clearance study requires validated solids. Never force a simulation through a 3D mesh when a simpler input fully defines it.

### Worked example on 25 December 2026

The [two-hole plate](../modules/solid-kernels.md#change-one-of-two-holes)
shows why a frontier model needs access to the inputs behind a result.
Moving a bore by 1 mm changes the minimum wall while leaving the volume
unchanged. A script can now identify the cutter, rebuild a separate
candidate and test both locations. The user keeps the original.
A workbench and an assistant should ultimately share that evidence,
including the document revision and the relevant face in the viewer.

The same question arises in traffic. A road can hold more vehicles while
the bottleneck still limits departures. Compare the values that matter
for the decision and keep enough input history to repeat the test.

## Would a longer approach road clear more cars?

Imagine drawing a 20 metre line before a gate. Ask an AI assistant to compare it with a 25 metre line. Two cars arrive each second and the gate lets one through. Does the extension help?

**Hand-worked example.** Start empty. Allow five metres per stopped car, including its gap. Each second, add arrivals to the outside queue, admit as many waiting cars as fit, then let one car leave if possible. Count cars after that departure. The road holds four cars in the first drawing and five in the second. This deliberately simple model ignores driving time.

| End of second | Total arrivals | 20 m on road | 20 m outside | 25 m on road | 25 m outside | Total through either gate |
| ---| ---:| ---:| ---:| ---:| ---:| ---:|
| 1 | 2 | 1 | 0 | 1 | 0 | 1 |
| 2 | 4 | 2 | 0 | 2 | 0 | 2 |
| 3 | 6 | 3 | 0 | 3 | 0 | 3 |
| 4 | 8 | 3 | 1 | 4 | 0 | 4 |

At second four **the longer road moves one waiting car inside. Both gates still pass four cars.** If the objective is to clear cars faster, try a separate experiment with a gate that can serve two cars per second. Under these assumptions all eight pass. If the objective is to keep the entrance clear, measure the outside queue. The two questions lead to different decisions.

**Update, 25 December 2026.** You can now [run this example in the workbench](../geometry-viewer.md#run-a-road-gate-comparison) without an assistant. Each of the [20 m](../examples/road-20m.tflx) and [25 m](../examples/road-25m.tflx) recordings contains both gate settings. Each file was reopened in a separate process and all five samples, including the empty initial state, matched replay. The model covers one road and one gate. Connecting multiple roads and reviewing an assistant's proposed scenario remain future work.

## Where Trellis stood on 23 December 2026

Trellis can already run substantial simulations written by developers. The largest missing piece is a way for a user to describe **which shapes mean what, which quantities flow between them, and how to test the answer**. I found no complete path from an assistant's proposal through an editable scenario to a saved, independently replayable comparison.

| Capability | Evidence in this checkout | Next user-visible gap |
| --- | --- | --- |
| Draw, edit and store geometry | [Fleck sketches](../../src/atrium/fleck/sketch.rs) track entities, revisions, units and a workplane. [SketchFlux](../../src/atrium/fleck/sketch_flux.rs) and [geometry tests](../../src/atrium/fleck/_tests.rs) cover persistence and solid construction. | Link an entity to a physical role. Detect edits that invalidate length, direction, connectivity or an earlier result. |
| Advance a simulation | [Rube](../../src/atrium/rube/cycle.rs) stages and publishes work in one or two slots. [Fleck](../../src/atrium/fleck/hinge.rs) steps hinges and coupled links. [Karst and Labyrinth](../unified-simulation.md) demonstrate overlapping work and backpressure, where downstream capacity limits upstream progress. | Define time, state, routing and simultaneous updates for a user-created network. A controller clock edge need not mean one second of simulated time. |
| Calculate and check | [Fresco](../../src/atrium/fresco/mod.rs) offers formulas, derivatives and least squares fitting. [Metron](../../src/atrium/metron/arith.rs) handles integer difference constraints such as bounds on the gap between two positions. | Attach units, input sources, valid ranges, acceptance checks and uncertainty to each experiment. |
| Run without the desktop | The [feature switches](../../Cargo.toml) and [host test](../../tests/phase5_integration.rs) exist. The [host](../../src/parvis/fenst/host.rs) evaluates a formula or runs a fixed AND gate synchronously for 1–256 cycles and retains up to 64 events per job. | Accept an actual scenario. A job is already complete when the gate request returns, and cancellation can relabel that completed job. Test real interruption and retain a durable result separately from recent events. |
| Inspect and automate | [Fascia](../../src/parvis/fascia/examples_workspace.rs) retains example runs. [Python session run](../../src/parvis/python/session.rs) looks up a registered example and returns a fixed job ID of 101. [Labyrinth](../modules/labyrinth.md) supplies local model experiments. | Give desktop, Python and external assistants the same scenario identity, diagnostics and result queries. Local decoder training is independent of this work. |

The [December 12 plan](remaining-implementation-roadmap.md#remaining-delivery-stages) predates some of these implementations. Keep its run-once workbench and ownership checks. Count the CPU profile and in-process host as available starting points. Recheck live cancellation and recovery before offering remote jobs.

**Verification on 23 December.** All three phase 5 integration tests passed on a fresh CPU build. The first four-thread library run passed 491 of 492 tests. [AffineRubeFailureTimeoutAndConcurrentJob](../../src/atrium/labyrinth/_tests.rs#L182) failed while checking for the responder's completion signal after a timeout. It passed alone and the same four-thread suite then passed all 492. The cause is unresolved. Before relying on interruption, test a timeout before submission separately from a timeout after the responder has started. This review did not exercise the desktop, GPU, Python extension or a live model provider.

To repeat the checks, open PowerShell in the folder containing `Cargo.toml` with the [pinned Rust toolchain](../README.md#run-one-small-check) and dependencies already installed. These commands select the Trellis package without the desktop or GPU features. Look for `test result: ok` and a nonzero test count in both summaries.

```powershell
cargo test --offline -p trellis --no-default-features --features tests --target-dir target/plan-check --test phase5_integration
cargo test --offline -p trellis --no-default-features --features tests --target-dir target/plan-check --lib --quiet -- --test-threads=4
```

## What to build once

Keep three different relationships visible. **Geometry** gives the road its length and position. **Topology** says which road feeds which gate. **Calculation dependencies** say that length determines capacity and capacity limits admission. Two roads can cross on screen without exchanging traffic. Moving a gate label should change none of the calculations.

| Saved item | Contents and owner | What changes it |
| --- | --- | --- |
| Scenario | The author owns a versioned Flux document with a sketch reference and pinned contents, entity IDs, units, connections, component kinds, parameters, initial state, time rules, outputs and checks. Each important value records whether it was measured, supplied, derived or assumed. | A reviewed edit creates a revision. Show the old and new values, units and affected outputs. Keep the last valid revision on error. |
| Run specification | The validator resolves the approved revision into immutable inputs, including any data files, conversions, ordered connections, solver version, time limit, sample schedule, random seed if needed and resource limits. | Prepare it again after a relevant edit. A running job stays on its original inputs. |
| Result | A job owns its changing state. It publishes a run ID, completion status, input snapshot, software version, timestamped measurements, checks and diagnostics. A viewer borrows published data. | New execution produces a new result. Reopening an old result reads its saved geometry and measurements. Editing today's sketch cannot rewrite yesterday's evidence. |

**One step through the traffic model.** Read the last complete state. Calculate requested transfers. Resolve competing requests once in a declared order. Apply the same accepted amount to both ends of each transfer. Check capacity and conservation before publishing the next state. A failure discards the candidate. A cancelled run identifies its last complete step and cannot be mistaken for a finished comparison.

Start with a serial CPU reference. Use existing `Arr` read views and separate writable buffers. If measurement warrants parallel work, give each worker a disjoint [CpuOutputPartition](../../src/skene/flock/kernel.rs), keep global indices, and join through Heist before checks and publication. Keep the domain rules in Atrium, file encoding in Flux, user actions in Fenst and display in Fascia. Reuse Rube's staging semantics where they fit. A road junction need not become a digital circuit.

## Simulation delivery sequence

These estimates cover the simulation track alone, assuming two full-time engineers and a part-time domain reviewer. The 8–11 week range excludes solid kernel development. If the same engineers own both tracks, prioritize the plate demonstration and re-estimate the remaining simulation work once the shared tools exist.

| Phase | Additional time | Demonstration that earns the next investment |
| --- | ---: | --- |
| 0. Agree on the question | 1 week | A user and reviewer can predict the reference cases and name a decision they would change. |
| 1. Run a saved drawing | 2–3 weeks | A developer loads both road lengths from files and reproduces every row without a desktop. |
| 2. Let an assistant propose edits | 2–3 weeks | A user reviews a proposed comparison, repairs a bad input and runs it from a local tool. |
| 3. Inspect and share | 3–4 weeks | A first-time user draws, compares and reopens both runs in the workbench. Traffic pilot in roughly 8–11 weeks of dedicated work. |
| 4. Test multiple routes and real evidence | 4–6 weeks | A domain reviewer can explain when a merge, bypass or blocked exit changes the answer and where predictions fail. |
| 5. Prove reuse in retail | 3–5 weeks | A second team changes shelf geometry and compares stockouts using the same authoring and replay workflow. |
| 6. Extend into mechanics and specialist models | Separate estimates after Phase 5 | Each new domain has an owner, a reference result and a clearly limited intended use. |

### Phase 0. Agree on the question

1. Observe three prospective users solving one layout problem each. Collect a sketch, the current calculation or spreadsheet, the decision metric and a case where a believable animation would be misleading. Use synthetic examples if real data cannot be shared.
2. Have a reviewer sign off on the table above, gate ordering, queue boundary, units and the faster-gate case. Write cases for zero demand, a closed gate, a line shorter than one car and a missing unit. Decide which should fail validation and which should run.
3. Give a frontier model the sketch inventory and the proposed fields as text. Ask it to describe the two runs. Record what it invents or leaves ambiguous. Use those mistakes to design diagnostics before integrating a provider.

**Decision.** Prefer traffic because a single sketch edit changes a count that anyone can check. If no traffic reviewer or comparison data is available and a retailer can supply both, use the shelf example in Phase 5 first. Keep the same approval and replay tests.

### Phase 1. Run a saved drawing

1. Save one line in a Fleck sketch. Bind its entity ID to a queue. Compute capacity as the whole number of five-metre spaces that fit. Convert millimetres explicitly. Prove 20,000 mm and 20 m agree. Reject unknown units, a deleted line and a nonpositive car footprint with the offending field and entity.
2. Implement only arrival, finite storage, gate and exit. Give the queue an integer count and a one-second step. Check after each step that total arrivals equal outside plus on-road plus departed, with all counts nonnegative and occupancy within capacity.
3. Save the three reference runs and their expected traces. Add a local run operation to Fenst, backed by the same library call the tests use. Preserve inputs and results across closing the process. Put component regressions in the owning `_tests.rs` using `jeeves_test!`.

**Exit.** On a clean CPU build, a fresh process reproduces all counts exactly. A rejected document leaves the previous valid revision unchanged. Changing the camera or display scale cannot change capacity.

### Phase 2. Let an assistant propose edits

**Example of a proposed review screen, using the hand-worked inputs**

| What the user sees | Proposed content |
| --- | --- |
| Question | Will an extra five metres reduce the number waiting outside after four seconds? |
| Change | In a copy of revision 7, extend line 12 from 20 m to 25 m at the upstream end. Keep the gate fixed. Recalculate capacity from four cars to five. |
| Assumptions to confirm | Start empty. Each car occupies 5 m. Two arrive each second. Admit before serving. Ignore driving time. |
| Run request | Two local runs of four steps each. Compare the outside queue and total departures at second four. |
| Evidence after execution | Link each reported count to its run, line 12 and time sample. If the user edits line 12 before approval, refresh the proposal. |

1. Expose a small local tool set to a frontier model. It can list supported components, inspect selected geometry, propose a change against a revision, validate it, request a bounded run, read measurements and compare runs. Start with a local command or Python adapter. Keep the same operations available manually.
2. Show the question, proposed edits, inferred assumptions, missing inputs and evaluation cost before approval. Ask for missing decision-critical values. For example, if a line has no known scale, highlight it and request a length. Never silently assign a unit. The host accepts only known operations and bounded data. Keep arbitrary generated Rust, Python, shell commands and external file references outside this path.
3. Pin approval to the exact revision and run limits. Separate permission to send selected data to a provider from permission to run locally. Send only approved fields. Treat imported labels as data. Return structured errors with an entity, field, reason and permitted correction. Cap repair attempts and hand unresolved cases to the user.
4. Record 20 prompts covering valid edits, ambiguity, stale references, unsupported operations and misleading requests. Include “prove the longer road doubles throughput.” Require a response citing the two run IDs, metric, interval and measured difference, even when it contradicts the request.

**Exit.** Proposed target of at least 18 correct outcomes in 20 reviewed cases, including correct requests for clarification. Zero unapproved edits, disclosures or executions. Any such failure stops rollout. Repeat with a second model or recorded tool calls to separate provider behavior from Trellis behavior.

### Phase 3. Inspect and share

1. In Fascia, select a line, assign its role and show derived capacity beside the length. Offer a baseline and a variant. Link the timeline, queue counts and selected shape. Clicking a sample reveals the inputs and rule that produced it.
2. Move runs to bounded Heist jobs. Allocate unique job IDs. A repeated request with identical inputs returns its original job. Reject reuse of the same request ID with different inputs. Test stop during a long run, late completion after editing, duplicate completion and cancel after success. Preserve completed results.
3. Export a self-contained comparison with approved inputs, traces, assumptions and warnings. Test opening it on another machine with the provider disconnected. Distinguish viewing saved data from explicitly recomputing it.

**Exit.** Give five people who did not build the feature a blank sketch and the question. Proposed target of four completing the comparison in 15 minutes unaided and correctly explaining why the gate is limiting flow. Count one execution per requested run and zero on browse, timeline movement or reopen. If users cannot explain the result, fix the inspection workflow before adding components.

### Phase 4. Test different road networks

1. Build four drawings using the same components. Test two approaches merging at one gate, a fork with a bypass, a loop with a blocked exit, and crossing roads with no junction. Make direction, turns, routing fractions, priority and tie resolution inspectable. A vehicle may traverse at most one road connection per step. Freeze the single-gate example as a regression.
2. Add travel time and a scheduled signal as separate changes. Define when a car becomes eligible to leave. Show how a full downstream road prevents transfer. Test that swapping the order of stored road records does not change the result. A loop must preserve vehicles and terminate at the requested horizon, even if nothing moves.
3. Import timestamped counts with units, time zone, sampling interval, missing-data rules and source. Estimate inputs on one interval and reserve a different interval for evaluation. Agree on acceptable error in exit counts and maximum queue length with the reviewer **before** looking at the reserved interval. Compare with the user's current method. For an independent implementation, align the road boundaries and reporting windows with [SUMO's lane and edge measures](https://sumo.dlr.de/docs/Simulation/Output/Lane-_or_Edge-based_Traffic_Measures.html).
4. Vary demand, routing and gate rate across agreed ranges. Report where the preferred layout reverses. If arrivals become random, record seeds and compare alternatives using matching arrival sequences across multiple runs. Show the spread alongside averages.

**Exit.** Every network conserves cars at every step. The report separates agreement with the hand calculation, agreement with another simulator and agreement with observations. Without acceptable held-out evidence, label the result exploratory and document the failed cases. Do not advertise predictive accuracy.

### Phase 5. Prove reuse with shelf space

1. Draw a 1,200 mm shelf and place 100 mm wide products one deep with no gaps. Twelve fit. Reserve 200 mm for a sign and ten fit. Reject overlap, negative widths and placements beyond the shelf. Start with direct arithmetic. Use Metron for compatible spacing constraints only when a real layout requires them.
2. Start both layouts full. With demand for eleven items before replenishment, the first layout sells eleven and retains one. The second sells ten and misses one sale. Add a delivery event, then check that opening stock plus accepted deliveries equals sold plus remaining stock. Track rejected deliveries separately.
3. Ask the assistant to compare space assignments under the same demand. Let the reviewer choose between units sold, empty positions and restocking effort. Replay the comparison using the same revision, run and result tools used for roads.

**Exit.** A retail reviewer verifies both examples. New code should describe placement, demand and replenishment. If the team has duplicated approval, storage, execution or timeline logic, reconcile those differences before starting another domain. Promote shared behavior to a small trait only after both uses are visible.

### Phase 6. Extend by evidence, one domain at a time

| Direction | First two intermediate goals | Evidence required to progress |
| --- | --- | --- |
| Working engine mechanisms | Bind a Fleck sketch to a rotating crank, rod and sliding piston. Then drive the crank through a full turn and plot piston position against angle. | With a 30 mm crank radius, an inline slider and a longer rigid rod, verify 60 mm travel and constant rod length. Next add loads and compare smaller time steps against reference motion. Keep combustion, heat and efficiency claims outside this model. Evaluate [Functional Mock-up Interface](https://fmi-standard.org/) exchange if a partner already has a dynamics model. |
| Molecular visualization | Load an existing reference trajectory with explicit units and stable atom identities. Link a selected pair's distance plot to the same frame in the viewer. | Check a known coordinate pair and frame times against the source. Start with offline outputs such as those described by [OpenMM](https://docs.openmm.org/latest/userguide/application/02_running_sims.html). A viewer alone provides no evidence of predictive chemistry. |
| Drug and disease prognosis research | Begin with synthetic, aggregate time series and a documented research question. Demonstrate uncertainty displays and trace each curve to its inputs. Make geometry optional when it adds no information. | Require a qualified research lead, data governance, an independent evaluation plan, calibration checks and a written review of harmful errors before considering real-world claims. Keep individual prognosis and treatment recommendations outside this roadmap. For drug development, [ICH M15](https://www.fda.gov/media/184747/download) gives a framework for relating a model's intended use to decision risk. |

Each domain needs its own time rules and validation. A replenishment event can jump to a scheduled time. A mechanism may need many numerical steps between displayed frames. Introduce a shared way to exchange time-stamped inputs and outputs only after two running models need to interact. Write down units, update order, allowable error and what happens when one side fails.

## Where to spend engineering time

| Risk or pressure | Investment now | Trigger for further work |
| --- | --- | --- |
| The assistant invents plausible rules | Reviewable templates, examples of invalid edits, a bounded validator and traceable claims | Add more component types when pilot failures show a repeated need. Train a model only if measured failures persist after improving context and tools. |
| A polished display hides a bad model | Keep the hand calculations and failing cases beside each template. Show assumptions, data gaps and the last successful step. | Require observed comparisons before expanding the stated use of a model. |
| Runs get slow or too large | Measure preparation, stepping, recording, memory and redraw separately on small, medium and largest pilot drawings. Cap retained samples and warn when data are reduced. | Try parallel CPU execution first where measured. Consider GPU kernels only after comparing complete run time, including transfers, and checking results against the serial reference. |
| Distributed jobs add recovery complexity | Keep the first pilot local and save complete input snapshots. | Add remote execution for a named workload that exceeds local budgets. Test reconnect, replay gaps, cancellation and duplicate requests first. |
| Every domain grows its own editor | Share selection, review, units, result inspection and comparison. Keep equations and solver choices in the domain. | Review the differences after the shelf pilot before designing a plugin system. |

## First simulation work packages

| Order | Owner | Reviewable deliverable |
| --- | --- | --- |
| 1 | Product lead and domain reviewer | One-page decision brief, the three gate cases, expected rows and incorrect claims the assistant must challenge. |
| 2 | Simulation engineer | One saved line, unit conversion, entity binding and a serial test producing the expected rows. Include invalid references and edits. |
| 3 | Workbench engineer | A manual prototype showing selected geometry, changed assumptions and two aligned traces. Test it with a user before wiring in a model provider. |
| 4 | Both engineers | Run from a saved revision, close the process, reopen the result and reproduce it. Add the CPU integration check to [continuous integration](../../.github/workflows/ci.yml), which currently runs library tests separately. |
| 5 | Workbench engineer and reviewer | Replay one good and one misleading assistant request through the same local operations. Review the proposed edit, diagnostics and evidence together. |

Review one complete comparison at the end of each phase. Track time to a correct comparison, the number of unaided completions, unsupported claims, reproducible runs and prediction error where observations exist. If users can run a model but cannot tell which assumption drove the answer, spend the next iteration on that failure.

## Implemented reference modules (25 December 2026)

The [simulation review](implementation-review.md#can-the-same-sign-cost-an-extra-sale)
works through two shelf layouts and explains how to locate the first
difference in a saved trace. All three recording types retain their own
fields and use the same [row comparison](../../src/atrium/recording.rs).

**Reading a traffic trace.** Step zero shows the initial state. Vehicles
already on a road start ready to leave. At the start of each second,
outside arrivals may enter available spaces. Traffic lights govern both
exits and turns. Exits take priority. A turn can use only a space that
was free immediately after outside admission. A departure frees a space
for the next second.

An outside arrival admitted in step 1 with a two-second travel time may
leave in step 3. A vehicle transferred from another road at the end of
step 1 starts travel in step 2 and may leave in step 4. The network
supports up to 64 roads and 600 seconds. Longer travel times keep cars
on the road until the end of the recording without allocating a longer
schedule. See the [travel tests](../../src/atrium/traffic/_tests.rs).

| Phase | Module & recording | Headless host | Tests |
| --- | --- | --- | --- |
| Phase 1 · Single-road gate | [traffic/mod.rs](../../src/atrium/traffic/mod.rs), [recording.rs](../../src/atrium/traffic/recording.rs) (`trellis.road-gate`), [road-20m.tflx](../examples/road-20m.tflx), [road-25m.tflx](../examples/road-25m.tflx) | `HostRequest::RunRoad` | `RoadFlowReference`, `RoadFlowLimits`, `RoadFlowRecording`, `RoadFlowDiscard`, `RoadFlowViewerAndHost` |
| Phase 4 · Multi-route network | [network.rs](../../src/atrium/traffic/network.rs), [network_recording.rs](../../src/atrium/traffic/network_recording.rs) (`trellis.road-network`) | `HostRequest::RunRoadNetwork` | `NetworkMergeAtOneGate`, `NetworkForkWithBypass`, `NetworkBlockedExitLoop`, `NetworkCrossingNoJunction`, `NetworkTravelTimeAndSignal`, `NetworkRecordingRoundTrip` |
| Phase 5 · Retail shelf space | [shelf/mod.rs](../../src/atrium/shelf/mod.rs), [recording.rs](../../src/atrium/shelf/recording.rs) (`trellis.shelf-space`) | `HostRequest::RunShelf` | `ShelfLayoutDemandAndReplenishment`, `ShelfRejectsInvalidLayouts`, `ShelfRecordingRoundTrip` |
| Phase 2 · Evaluation harness | [host/_eval_tests.rs](../../src/parvis/fenst/host/_eval_tests.rs) | `HeadlessHost::Handle` | `AssistantEvalSuite20Cases` (20 deterministic cases: valid edits, stale revisions, unit mismatches, invalid params, misleading throughput claim) |
| Phase 6 · Crank–rod–piston | [crank_slider.rs](../../src/atrium/fleck/crank_slider.rs) | `HostRequest::EvalCrankSlider` | `CrankSliderFullTurnReference` (30 mm crank, 100 mm rod, 60 mm travel), `CrankSliderScaleAndDeadCentre`, `HostRunsPhase6Modules` |
| Phase 6 · Molecular trajectory | [trajectory.rs](../../src/atrium/fleck/trajectory.rs), [trajectory_recording.rs](../../src/atrium/fleck/trajectory_recording.rs) (`trellis.trajectory`) | `HostRequest::PairDistances` | `TrajectoryPairDistanceReference` (units, stable atom IDs, frame times, pair distances, Flux round-trip) |
| Phase 6 · Aggregate time series | [series/mod.rs](../../src/atrium/series/mod.rs), [recording.rs](../../src/atrium/series/recording.rs) (`trellis.aggregate-series`) | `HostRequest::SeriesCoverage` | `AggregateSeriesUncertaintyAndCalibration` (provenance, bounds, empirical coverage, Flux round-trip) |

Remaining non-code work in this roadmap includes live assistant evaluation (Phase 2), 5-user usability testing (Phase 3), held-out real traffic counts and SUMO comparison (Phase 4), and interactive desktop 5-theme QA from [remaining-implementation-roadmap.md](remaining-implementation-roadmap.md).
