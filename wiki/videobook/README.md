# The Trellis Videobook — Script Collection

**A 12-chapter guided video series explaining the Trellis framework from first principles.**

Welcome! This directory holds the complete Markdown scripts for the **Trellis Videobook**—a beginner-friendly, visually driven video series designed for viewers who want to understand how Trellis works from the lowest-level memory containers up through geometry, formal verification, domain simulations, the desktop workbench, and Python bindings.

You do not need prior experience with Trellis, CAD kernels, or hardware simulators. Each chapter walks through one concrete example using real numbers, real commands, and plain-language explanations of unfamiliar terms (with links into the [glossary](../glossary.md) and source files).

---

## Series Overview

- **Total Chapters:** 12
- **Estimated Total Runtime:** ~94 minutes
- **Voice & Tone:** Warm, conversational, curious, unhurried—like a senior engineer drawing on a whiteboard beside you.
- **Core Promise:** After every chapter, you can picture *where the data lives*, *who is allowed to change it*, *where it goes next*, and *when the operation is finished*.

---

## Chapter Map

| # | Script | Runtime | What You Will Learn |
| ---: | --- | ---: | --- |
| 1 | [01-welcome-to-trellis.md](01-welcome-to-trellis.md) | ~6 min | What Trellis is, the four-layer map (`pedestel`, `skene`, `atrium`, `parvis`), and running your first check and UI launch. |
| 2 | [02-pedestel-data-and-memory.md](02-pedestel-data-and-memory.md) | ~9 min | `cove`, `silo` (`Arr`, `MutArr`, `Buff`, `Stash`, `USeg`, `ISortedPairs`), `stalks`, `shard`, and self-describing `flux` files. |
| 3 | [03-skene-execution-and-compute.md](03-skene-execution-and-compute.md) | ~8 min | `heist` work-stealing, `CpuOutputPartition` in `flock`, `symph`, `drove`, and `swarm` (CPU, WGPU, CUDA). |
| 4 | [04-xeom-analytic-geometry.md](04-xeom-analytic-geometry.md) | ~7 min | Double-precision 3D frames, curves, surfaces, scale-aware azimuth checks, and tilted-bore wall clearance. |
| 5 | [05-fleck-sketches-constraints-and-solids.md](05-fleck-sketches-constraints-and-solids.md) | ~10 min | Sketches, undo patches, persistent constraints, extrusions, `TrimmedCurve`, wall warnings, and bore approval (`plate-two-holes.tflx`). |
| 6 | [06-solid-booleans-and-kernels.md](06-solid-booleans-and-kernels.md) | ~8 min | Why centroid CSG failed, exact orthogonal Booleans, `BooleanRecipe`, `Boundary` validation/face lineage, and optional OCCT comparison. |
| 7 | [07-logic-math-and-formal-verification.md](07-logic-math-and-formal-verification.md) | ~9 min | `rube` circuits and staged cycles, `fresco` formulas/derivatives, and `metron` SAT/SMT solving. |
| 8 | [08-systems-and-distributed-simulation.md](08-systems-and-distributed-simulation.md) | ~7 min | `karst` backpressured fabrics, `zephyr` VM cosimulation, `crew` routing, and `labyrinth` decoder experiments. |
| 9 | [09-applied-domain-simulations.md](09-applied-domain-simulations.md) | ~9 min | `traffic` (`road-20m.tflx` vs `road-25m.tflx` and multi-route networks), `shelf` (1,200 mm layout), `CrankSlider`, `Trajectory`, and `AggregateSeries`. |
| 10 | [10-parvis-workbench-and-headless-host.md](10-parvis-workbench-and-headless-host.md) | ~8 min | `fenst` (`HeadlessHost`, bounded replay, monotonic expiry, 20-case eval harness) and `fascia` (5 themes, GPU viewer, road panel). |
| 11 | [11-python-and-automation.md](11-python-and-automation.md) | ~6 min | PyO3 bindings in `parvis/python`, `truss/kaa/trellis`, type stub parity, and driving simulations from Python. |
| 12 | [12-engineering-discipline-and-whats-next.md](12-engineering-discipline-and-whats-next.md) | ~7 min | Ownership invariants, `jeeves_test!`, safety/zero-alloc gates, CI GPU reporting, and building your own module. |

---

## Visual Style & Production Guide

Each script uses four consistent cues so you can turn it straight into slides, animated diagrams, or recorded screen captures:

- **`[TIMESTAMP]`** — Target pacing assuming ~135–145 spoken words per minute, with short pauses after diagrams and command outputs.
- **`[VISUAL / ON-SCREEN]`** — Exact slide, diagram, terminal command, or desktop capture to show.
- **`[NARRATION]`** — Spoken script written for natural voice-over.
- **`[CALLOUT / TEXT OVERLAY]`** — Short label, equation, or file path pinned briefly on screen for viewers pausing the video.

### Suggested Visual Palette
- Match Trellis's `WindowsDark` theme for terminal/code captures (`#1E1E1E` background, crisp sans-serif labels, accent highlights for *read-only borrows* vs *exclusive mutable ranges*).
- Whenever a diagram shows ownership or data flow:
  - **Cool blue arrows** = read-only borrow (`Arr`, `&T`)
  - **Amber/orange boxes** = exclusive writable slice (`MutArr`, `CpuOutputPartition`)
  - **Green check badge** = verified invariant / replay match
  - **Red badge** = rejected input / stale revision

### Companion Files Referenced Across the Series
- [plate-two-holes.tflx](../examples/plate-two-holes.tflx)
- [road-20m.tflx](../examples/road-20m.tflx)
- [road-25m.tflx](../examples/road-25m.tflx)
- [architecture.md](../architecture.md)
- [glossary.md](../glossary.md)
- [implementation-review.md](../plans/implementation-review.md)
- [geometry-simulation-roadmap.md](../plans/geometry-simulation-roadmap.md)

---

## Next Step After Reviewing the Scripts

Once you are happy with the narration and pacing in these Markdown scripts, the next production steps are:
1. Capture the terminal and `cargo run -- --ui` screen recordings for each chapter.
2. Render the Mermaid/whiteboard diagrams as vector slides.
3. Record voice-over (human or TTS) aligned to the `[TIMESTAMP]` markers and assemble the video chapters with captions.

---

## Master Framework Data-Flow Map

Every chapter in this videobook plugs into the single end-to-end architecture below:

```mermaid
flowchart TB
    subgraph Parvis["parvis (User & Client Boundaries)"]
        Fascia["fascia (Iced UI, 5 themes, GPU viewer, RoadPanel)"]
        Host["fenst::HeadlessHost (typed requests, 64-event replay, 64-job FIFO)"]
        Py["python (PyO3 _trellis + truss/kaa/trellis stubs)"]
    end

    subgraph Atrium["atrium (Domain Models & Solvers)"]
        CAD["xeom + fleck (Frame3, SketchDocument, Extrusion, CSG, Boundary, Recipe)"]
        Logic["rube + fresco + metron (Circuits, IStagedWork, Expressions, SAT/SMT)"]
        Sys["karst + zephyr + crew + labyrinth (NoC, VM, Routing, Decoder)"]
        Domains["traffic + shelf + CrankSlider + Trajectory + AggregateSeries"]
    end

    subgraph Skene["skene (Execution & Compute)"]
        Heist["heist (PriorityScheduler, Atelier, CancellationToken)"]
        Flock["flock (CpuOutputPartition disjoint ranges)"]
        Swarm["swarm + drove + symph (CPU / WGPU / CUDA parity)"]
    end

    subgraph Pedestel["pedestel (Foundation)"]
        Silo["silo (Arr, MutArr, Buff, Stash, Stk, USeg, ISortedPairs)"]
        Infra["cove (jeeves_test!) + stalks (SpinMutex) + shard (grammars)"]
        Flux["flux (FluxFile .flx / .tflx self-describing schemas)"]
    end

    Fascia & Host & Py --> CAD & Logic & Sys & Domains
    CAD & Logic & Sys & Domains --> Heist & Flock & Swarm
    Heist & Flock & Swarm --> Silo & Infra & Flux
```
