# Chapter 10 — `parvis`: Headless Host and the Fascia Desktop Workbench

- **Estimated Runtime:** ~8 minutes
- **Audience:** Anyone using or automating Trellis via desktop UI or headless clients
- **Prerequisites:** Chapter 3 (`heist`), Chapter 5 (`fleck`), Chapter 9 (`traffic`, `shelf`)
- **Companion Files:** [src/parvis/fenst/host.rs](../../src/parvis/fenst/host.rs), [host/_eval_tests.rs](../../src/parvis/fenst/host/_eval_tests.rs), [src/parvis/fascia/](../../src/parvis/fascia/), [geometry_load.rs](../../src/parvis/fascia/geometry_load.rs), [heist_bridge.rs](../../src/parvis/fascia/heist_bridge.rs), [road.rs](../../src/parvis/fascia/sketch_view/road.rs)

## Learning Goals
- Understand how **`HeadlessHost`** serves desktop, CLI, and AI clients through one typed contract.
- Follow bounded event replay, retry deduplication, and monotonic job expiry.
- Tour the **Fascia** desktop shell, 5 themes, GPU geometry viewer, and road-flow panel.

---

## Script

### [00:00 – 01:00] One Core, Two Front Doors
**[VISUAL / ON-SCREEN]**
Show a single Trellis core with two clean doorways:
- Left door: **HeadlessHost (`fenst`)** — typed requests/responses, no GPU or desktop required
- Right door: **Desktop Workbench (`fascia`)** — Iced UI, 5 themes, interactive 3D viewport

Title: **Chapter 10: `parvis` — Headless Host & Desktop Workbench**.

**[NARRATION]**
Whether a human clicks a button in the desktop app or an AI assistant calls a local tool, both should see the *exact same numbers*, the *exact same revision checks*, and the *exact same errors*.
That's the job of **`parvis/fenst`** and **`parvis/fascia`**.

---

### [01:00 – 03:15] `HeadlessHost`: Safe, Deduplicated, Bounded
**[VISUAL / ON-SCREEN]**
Diagram of `HostRequest` → `HeadlessHost::Handle` → `HostResponse`:
- `RunRubeCycle { request_id: 17, cycles: 80 }` → returns `JobAccepted { job_id: 1, deduplicated: false }`
- Retry with same ID & `80` cycles → `deduplicated: true` (same job!)
- Retry with same ID & `81` cycles → `Rejected` (conflict!)
- Reader asks for `since_seq = 4` when buffer retains events `17..=80` → returns `oldest_seq = Some(17), missed_events = 12`!
- After 64 retained jobs, oldest *finished* job expires; active `Running` jobs are protected; job IDs strictly increase forever so an expired handle can *never* resolve to a new job.

**[NARRATION]**
**`HeadlessHost`** handles Fresco formulas, wall checks, bore previews and approvals, road runs, road networks, shelf runs, crank-slider evaluations, molecular pair distances, aggregate series coverage, and async Rube cycle jobs.

For long-running sessions, replay per job is capped at 64 events—and if a slow reader falls behind, `missed_events` flags the exact gap instead of pretending nothing was skipped. Retained finished jobs are capped at 64 by default with strictly increasing job IDs, so an expired handle can never accidentally point at someone else's job.

**[CALLOUT / TEXT OVERLAY]**
`missed_events > 0 = explicit gap warning · Monotonic job IDs prevent aliasing`

---

### [03:15 – 04:45] The 20-Case Assistant Evaluation Harness
**[VISUAL / ON-SCREEN]**
Scroll through `AssistantEvalSuite20Cases` in `host/_eval_tests.rs` lighting up 20 green checkmarks:
- Valid 20 m & 25 m road runs
- Misleading claim check: longer road does NOT double throughput (`4 == 4`)
- Unknown units (`furlong`), zero spacing, zero/601s horizon
- Stale revisions, wrong model ID, unit mismatch (`cm` vs `mm`)
- Bore preview → wrong ID rejected → apply once → duplicate apply rejected
- Fresco syntax error, invalid Rube cycles, overlapping shelf spans, bad network link

**[NARRATION]**
Before you ever let an AI assistant touch a real model, you test the guardrails.
`AssistantEvalSuite20Cases` exercises 20 deterministic scenarios right against `HeadlessHost`—including misleading claims, stale revisions, unit mismatches, and duplicate approvals—and verifies every single one returns the honest answer or structured rejection.

---

### [04:45 – 07:15] Tour of the `fascia` Desktop Workbench
**[VISUAL / ON-SCREEN]**
Live capture of `cargo run -- --ui`:
1. Switch smoothly across all **5 themes**: `WindowsLight`, `WindowsDark`, `LinuxLight`, `LinuxDark`, `VsCodeDark`.
2. Toggle sidebar open/closed at `1280×800` and `900×600`.
3. Open **Quick Open (`Ctrl+P`)** and **Command Palette (`Ctrl+Shift+P`)**.
4. Open a `.obj` / `.pts` file in the **3D GPU geometry viewer** (switch Solid / Wire / Points; press `F` to fit).
5. Open a sketch and run the **Road flow** panel (`Save new` / `Open run`, scrub slider, `Replay`).

**[NARRATION]**
The desktop shell in **`fascia`** runs on Iced with a wgpu-backed 3D viewport.
Every background import goes through a bounded 8-job `sync_channel` in **`geometry_load.rs`** with a reused `Atelier(1)` worker. Both `.pts` point clouds (`ReadPts`) and `.obj` meshes (`ReadWaveObj`) stream in line-aligned 64 KiB batches with cancellation checks between reads.
And **`HeistProgressReporter::ReportProgress`** coalesces duplicate integer-percent updates per job so a busy worker can never flood the UI event channel—while keeping every terminal completion and error intact.

**[CALLOUT / TEXT OVERLAY]**
`Bounded 8-job queue · 64 KiB batched PTS & OBJ · Percent-coalesced progress`

---

### [07:15 – 08:00] Recap & Next Chapter
**[VISUAL / ON-SCREEN]**
Show a Python terminal running `import trellis`.

**[NARRATION]**
Next, in **Chapter 11**, we drive Trellis from **Python** using PyO3 bindings and stub parity checks.

---

## Chapter Recap & Exercise
- **Check your understanding:** Why does `HeadlessHost` return `missed_events` instead of silently returning only the latest 64 events? (*So a lagging client knows it missed part of the trace.*)
- **Try it:** Run `cargo test -p trellis --lib -- AssistantEvalSuite20Cases ResponsiveLayoutRenderMatrix` to exercise all 20 eval cases and all 20 theme × sidebar × viewport renders.
