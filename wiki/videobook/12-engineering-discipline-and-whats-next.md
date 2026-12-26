# Chapter 12 — Engineering Discipline, Verification Gates, and Building Your Next Module

- **Estimated Runtime:** ~7 minutes
- **Audience:** Contributors, reviewers, and AI coding collaborators
- **Prerequisites:** Chapter 1–11 (or skim as a standalone contributor guide)
- **Companion Files:** [agents/AGENTS.md](../../agents/AGENTS.md), [agents/FORMATTING.md](../../agents/FORMATTING.md), [.github/workflows/ci.yml](../../.github/workflows/ci.yml), [tests/safety_comments_gate.rs](../../tests/safety_comments_gate.rs), [tests/zero_alloc_gate.rs](../../tests/zero_alloc_gate.rs)

## Learning Goals
- Run the complete Trellis verification suite and understand what each automated gate enforces.
- Follow a simple 5-step checklist when adding a brand-new domain module.
- Understand what is automated in CI versus what requires human/hardware review.

---

## Script

### [00:00 – 01:00] Why Discipline Keeps Code Fun
**[VISUAL / ON-SCREEN]**
Show a clean green CI pipeline badge above a tidy workshop bench. Title: **Chapter 12: Engineering Discipline & What's Next**.

**[NARRATION]**
Big frameworks usually collapse under their own weight—hidden allocations, mystery state, stale docs, and flaky tests.
Trellis stays approachable because a handful of clear, repeatable gates enforce the rules automatically so humans and AI assistants don't have to argue about them in review.

---

### [01:00 – 02:45] The Five Core Invariants
**[VISUAL / ON-SCREEN]**
Five crisp numbered cards:
1. **Explicit Ownership:** Private `_Field` on non-record structs; public fields only on passive records.
2. **No Runtime Aliasing Traps:** Zero `Rc`, `Cell`, `RefCell`; minimal `Arc`; `u32::MAX` instead of `Option<u32>`.
3. **Visible Ranges:** `Arr`, `MutArr`, `Buff`, `Stash`, `USeg` traversal instead of raw `for` loops.
4. **Honest Failures:** Separate `Ok(None)` (empty valid result) from `Err(...)` (invalid/stale/cancelled).
5. **Reproducible Evidence:** Conservation checks, `Replay()`, and versioned Flux recordings.

**[NARRATION]**
Whenever you review a pull request in Trellis—whether written by a colleague or an AI—check these five habits first. If a function follows them, you can usually spot a bug in seconds just by reading its signature.

---

### [02:45 – 04:45] Running the Full Verification Suite
**[VISUAL / ON-SCREEN]**
Terminal recording in the repository root:
```powershell
cargo check --all-targets
cargo clippy --all-targets -- -D warnings
cargo test -p trellis --lib --tests
```
Highlight the five integration test gates passing:
- `geometry_flow` — Sketch extrusion + batched PTS flow
- `phase5_integration` — HeadlessHost replay/retry + contact + Zephyr/Crew
- `python_stub_parity` — PyO3 export/stub parity
- `safety_comments_gate` — Every production `unsafe` block has a `// SAFETY:` comment
- `zero_alloc_gate` — Hot-path kernels allocate zero heap bytes

And show the opt-in GPU test command:
```powershell
$env:TRELLIS_GPU_TEST = '1'
cargo test -p trellis --lib -- ViewportGpu --nocapture --test-threads=1
```

**[NARRATION]**
Every change passes the same trio: `cargo check --all-targets`, `cargo clippy --all-targets -- -D warnings`, and `cargo test -p trellis --lib --tests`.
Notice the special integration gates! **`safety_comments_gate`** refuses any production `unsafe` block without a documented `// SAFETY:` rationale. **`zero_alloc_gate`** guarantees hot-path kernels perform zero heap allocations. And our GitHub Actions workflow in `.github/workflows/ci.yml` explicitly notes skipped GPU checks in `$GITHUB_STEP_SUMMARY` while offering an opt-in self-hosted `gpu` job.

**[CALLOUT / TEXT OVERLAY]**
`692 tests passing · safety_comments_gate · zero_alloc_gate · python_stub_parity`

---

### [04:45 – 06:15] Recipe: Adding Your Own Domain Module in 5 Steps
**[VISUAL / ON-SCREEN]**
Animated 5-step checklist mirroring `src/atrium/shelf/` and `src/atrium/traffic/`:
1. Create `src/atrium/<domain>/mod.rs` with passive input/sample records and a private-field `Run` struct.
2. Enforce domain invariants and conservation checks inside `Run()`, plus an exact `Replay()`.
3. Add `recording.rs` with a versioned Flux schema (`trellis.<domain>` v1) that replays on `FromFile`.
4. Put `jeeves_test!` reference, limit, and tamper tests in `_tests.rs`.
5. Wire into `src/atrium/mod.rs`, `src/lib.rs`, and (when needed) `HeadlessHost` and `parvis/python`.

**[NARRATION]**
Want to build a new simulation domain in Trellis—maybe warehouse pick-paths, battery thermal curves, or water reservoirs?
Just copy the blueprint you saw in `shelf` and `traffic`. Define pure input and sample records, validate invariants on every step, add exact `Replay()`, write a versioned Flux recording, and prove it with hand-worked `jeeves_test!` cases.

---

### [06:15 – 07:00] Closing Remarks
**[VISUAL / ON-SCREEN]**
Montage of the four layers (`pedestel`, `skene`, `atrium`, `parvis`), the 3D plate, the toll-gate chart, the shelf layout, the crank-slider, and the green test output. Fade to: **Thank you for watching The Trellis Videobook**.

**[NARRATION]**
Thank you for walking through all twelve chapters of the Trellis Videobook.
From contiguous memory views in `silo`, to safe parallel partitions in `flock`, to exact 3D math in `xeom`, solids in `fleck`, formal proofs in `metron`, applied simulations in `traffic` and `shelf`, and unified UI/host/Python front doors in `parvis`—every piece shares the same goal: **code you can actually understand, verify, and trust.**

Happy building!

---

## Chapter Recap & Exercise
- **Check your understanding:** What does `tests/safety_comments_gate.rs` enforce? (*Every production `unsafe` block must carry an explicit `// SAFETY:` comment.*)
- **Try it:** Run the full verification trio (`cargo check --all-targets`, `cargo clippy --all-targets -- -D warnings`, `cargo test -p trellis --lib --tests`) after your next change and inspect the summary!

---

## Exhaustive Repository Entry Points & Gates Reference

| File | Role |
| --- | --- |
| `src/lib.rs` | Crate root re-exporting all four layers (`pedestel`, `skene`, `atrium`, `parvis`) and top-level subsystem shortcuts. |
| `src/main.rs` | CLI entry point: `-t` (Cove tests), `-c` (console tests), `-e` (examples), `--ui` (Fascia desktop app). |
| `tests/geometry_flow.rs` | End-to-end Heist sketch extrusion (square + nested hole volumes) and batched PTS import benchmark/test. |
| `tests/phase5_integration.rs` | `HeadlessHost` replay/retry/protocol/dedup, `FleckContactImpulseBounce`, and `ZephyrHypervisorSnapshotAndCrewMmio`. |
| `tests/python_stub_parity.rs` | Enforces exact match between PyO3 exports and `truss/kaa/trellis/__init__.pyi` plus perf baseline parsing. |
| `tests/safety_comments_gate.rs` | Enforces `// SAFETY:` comments on every production `unsafe` block. |
| `tests/zero_alloc_gate.rs` | Enforces zero heap allocations in hot-path kernels. |
| `.github/workflows/ci.yml` | Runs `git diff --check`, `cargo check --all-targets`, `cargo clippy --all-targets -- -D warnings`, `cargo test --lib --tests`, reports skipped GPU status in `$GITHUB_STEP_SUMMARY`, and provides opt-in `workflow_dispatch` `gpu` job (`TRELLIS_GPU_TEST=1`). |
| `tools/trellis.natvis` | MSVC debugger visualizers for core Trellis storage types. |
