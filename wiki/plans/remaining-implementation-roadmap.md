# Trellis Remaining Implementation Roadmap

## How to read a work item

Imagine you are picking up an unfinished file reader. Knowing that it should “open files” leaves an important question unanswered. What should the user see if the input ends halfway through a document? An acceptance example spells out an observable result, such as reporting the failure and keeping the currently open document usable.

Read each work package by looking for the behavior it aims to deliver, what it depends on, and how someone could check the result. The order below helps contributors decide where to begin. For a first tour of features you can explore today, use the [wiki home](../README.md).

### Read the Math View item as a scenario

Imagine entering a value for `x` and starting an evaluation. Before the worker finishes, you change `x` and start again. The result you want on the screen is the one for the current value. One acceptance test can arrange for the older job to finish last and then check that its result stays out of the view. In the code, the job needs its own inputs and the response needs enough identity to tell which request it answers.

That example gives concrete meaning to terms used later. **Preparation** is the work needed to assemble the job’s inputs. **Supersession** happens when a new request makes an earlier one obsolete. **Acceptance evidence** is something you can observe and repeat, such as the newer answer still being on screen after both jobs finish. Read the implementation task and its acceptance examples together so you can tell when a proposed change is ready to use. [Math View jobs and inputs](../modules/fresco.md#native-math-view-and-layout-engine)

Reviewed against `master` (`9042ea4`) on 2026-11-28. This roadmap tracks unfinished implementation and acceptance work.

Humans define the intended behavior, constraints, and acceptance examples. AI implements them using Trellis conventions. Human review follows the owning data, permitted mutations and ranges, allocation points, and completion or rollback. Use `CpuOutputPartition` as the reference for explicit writes and handoff. Reuse a trait when two concrete consumers share the same guarantees.

## Priority and dependencies

| Order | Work package | Starting point |
| --- | --- | --- |
| 1 | Math View coworking pilot | Fascia command registry, document store, and Heist bridge |
| 2 | Examples and workbench simplification | Math View command and job paths, existing Examples Workspace |
| 3 | Auditable storage, import, and compute boundaries | Silo owner views, Flux codecs, and Swarm operation descriptors |
| 4 | Reuse across model and Python boundaries | Fresco transactions, Fleck patches, and simulation step and trace records |
| 5 | Headless profiles and remote host | Existing execution boundaries and verified desktop workflows |
| 6 | Reference model workloads | Headless profiles and reusable compute contracts |

## Fascia command and workflow pilot

### Connect prepared Math View services to Fascia

1. Measure the cost of preparing the owned snapshot for evaluation and the input for each plot command, including the built-in plot example routes. Separate time spent preparing inputs on the UI thread from time waiting in the queue and time spent sampling.
2. Verify that bindings, `Actions` menu, keyboard focus, narrow layout, and light and dark themes work cleanly in the desktop app, and keep the evaluation/plot completion, supersession, input invalidation, and cancellation regressions. [Math View regressions](../../src/parvis/fascia/_tests.rs)

### Simplify Examples and workbench chrome

- Reconcile the Explorer `Examples` tree with `ExamplesWorkspaceState`: either keep discovery in the Explorer tree and reserve `ExamplesWorkspaceState` for run inspection, or add `CatalogDescriptor` metadata for `Fleck::ExtrudeAndCsg3d`, `Fresco::Plot2dCurves`, and `Fresco::Plot3dSurface` and auto-select `Plot2d`/`Plot3d` detail views. Use one visible suite filter at a time and preserve it when returning from Example Detail.
- Apply the command registry's availability rules to Quick Open, command search, menus, toolbars, context actions, and shortcuts. Give the launcher explicit modes wherever the results have different meanings.
- Persist pane visibility and sizes across restart using the existing splitters. Route Settings through one validated editor with durable persistence. Preserve resource identity across path aliases and reveal operations.
- Reuse Math and Sketch completion handling through the existing job bridge where their lifecycle matches. Move feature decisions out of `AppState::update` when the feature can own them directly.

Acceptance requires keyboard navigation from gallery to run result and back, restored filters and pane state, equivalent command routing, and a desktop review of the narrow layout.

## Explicit memory and compute contracts

### Keep Trellis direct use of `bytemuck`

Leave `bytemuck` untouched across `Cargo.toml`, Silo, Fleck, Swarm, and tests; do not pursue plans to remove or censure it.

### Make writable views originate at the owner

`Arr::FromRaw` already marks raw construction as unsafe. Audit `Arr::GetMut` and `Arr::MutView`, which recover mutable access from shared views. Migrate any callers to owner-derived `MutArr` and remove obsolete entry points after checking consumers. Keep raw operations confined to storage, FFI, and hardware boundaries where the owner can prove lifetime, initialized extent, and access.

Acceptance requires an inventory of remaining raw boundaries, a named owner for each, and Silo regressions for borrowed view and mutable partition behavior.

### Expose and verify Swarm operation review records

CPU and WGPU already implement `IComputeBackend` and use `StandardOpDescriptor::ValidateAndPlan`. Expose its existing review record in a Cove example, including binding layout, touched ranges, alias rules, and completion. Show which facts were validated by the descriptor and which were observed in a run. Record real-adapter parity evidence separately from the default library suite. Track desktop-independent GPU builds under headless profiles.

## Complete Flux file boundaries

The codecs already provide configurable limits, structured errors, descriptor streaming paths, and inspect, verify, and conversion entry points. The remaining review gap is the legacy `BuffStream` path, where `At` and `BytesAt` discard read failures.

- Give I/O-sensitive parsing a fallible boundary that distinguishes a byte, end of input, and a read failure. Choose the smallest adapter that preserves existing in-memory parsing behavior.
- Check existing fault coverage before adding fixtures for missing failure cases at read, validation, or save. Verify the previous destination remains intact on failed publication or replacement. Align the format guide with executable defaults.

Acceptance requires injected short reads and errors that identify the failure correctly, plus retained binary/text golden round trips and sketch persistence regressions.

## Reuse across model and Python boundaries

### Stage, validate, and publish

Fresco has bounded staged publication and `ExprTransaction`. Flux import and Fleck sketch patches have their own commit boundaries. Use the same vocabulary in each review. Specify the owner and changed state at commit and what remains usable on failure. Share small tests or helpers where guarantees match. Include failed parsing or import, a rejected sketch patch, and failed numerical preparation as cases.

### Budget, step, and report

Compare one Rube simulation, Karst trace, and Crew/Zephyr co-simulation workflow. Identify the execution budget, progress, stop reason, trace truncation, and result owner. Preserve domain-specific step types. Use Cove examples to verify the shared expectations before introducing a new interface.

### Verify numerical and Python boundaries

The [Fresco Architecture Evolution Plan](Fresco%20Architecture%20Evolution%20Plan.md) sequences the shared-expression evaluation pilot, structural interning, storage experiments, worker snapshots, and diagnostics. Each package identifies its Trellis ownership contract, baseline, and acceptance tests.

Fresco already ships least squares, compiled multi-root evaluation, forward and reverse differentiation, and workload measurements in [fresco_perf.rs](../../examples/fresco_perf.rs). Python exposes tensors, NumPy exchange, and solver diagnostics with embedded and package smoke fixtures.

- Record reproducible performance runs before proposing changes to expression storage or caching. Use existing preparation, evaluation, import, and solve measurements. If a measured consumer needs an extension, add its workload and acceptance criteria before expanding the solver.
- Document Python repository ownership, handle lifetime, and copy semantics. Compare a context-owned handle design with the existing tensor operator interface before changing it. Preserve cross-context rejection, installed-package and embedded behavior, and type-stub parity.

## Headless profiles and package boundaries

The source has moved into Pedestel, Salvus, Nexome, and Parvis tiers with root compatibility re-exports. The root package still resolves Iced, WGPU, Cosmic Text, and the Rust-GPU build dependency under `--no-default-features`.

Implement:

- Add explicit CPU-headless, GPU-compute, desktop, SPIR-V-artifact, and Python feature boundaries.
- Gate exports, CLI branches, tests, examples, and shader artifact generation consistently.
- Keep the root crate as the compatibility facade while proving independent consumers.
- Extract packages only when an independent consumer or measured build improvement justifies the boundary.

Exit gates:

- CPU-headless checks and dependency trees exclude Iced, WGPU, Cosmic Text, and `spirv-builder`.
- GPU compute runs a WGSL parity fixture without Iced or the Rust-GPU builder.
- Default desktop preserves the current viewer, test registration, and provider behavior.
- Python builds and smoke tests run from a freshly built package.
- The resulting package graph is acyclic.

## Remote host boundary

- Reuse owned document, inspection, job, diagnostic, and result records from the local workflows where their guarantees match. Define versioning and rules for stale handles and cancellation acknowledgment.
- Prove Fresco inspection and Rube execution through one headless host in process before selecting a transport.
- Add bounded event history, snapshot refresh, and result deduplication. Verify that a client can reconnect to a running Rube job and recover one waveform result with the same provenance as desktop and Python callers.

## Reference model workloads

Introduce these only after the headless and compute boundaries pass:

- A CPU heat-diffusion workload with known refinement behavior, explicit field layout, boundary conditions, and accepted-state preservation.
- A small affine neural-network layer with a fixed activation, hand-computed output, declared precision, and CPU/accelerator parity.

Promote numerical storage or execution contracts only after these workloads and an existing consumer share the same layout, lifetime, precision, and error semantics.

## Verification for every completed work package

Run the narrowest owning tests during implementation. Before removing a work package from this roadmap, run:

```powershell
cargo check --all-targets --offline
cargo test --offline
cargo clippy --all-targets --offline -- -D warnings
cargo run --offline -- -t
git diff --check
```

Also run feature-specific Python, GPU, Renode, packaging, and desktop checks when the work package touches those boundaries. Record unavailable hardware or external tools separately from source failures.
