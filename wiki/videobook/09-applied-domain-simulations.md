# Chapter 9 — Applied Domain Simulations: Traffic, Shelf Space, and Phase 6

- **Estimated Runtime:** ~9 minutes
- **Audience:** Beginners wanting to see Trellis's contracts applied to concrete real-world problems
- **Prerequisites:** Chapter 2 (`flux`), Chapter 5 (`fleck`), Chapter 7 (`rube`)
- **Companion Files:** [src/atrium/traffic/](../../src/atrium/traffic/), [src/atrium/shelf/](../../src/atrium/shelf/), [src/atrium/fleck/crank_slider.rs](../../src/atrium/fleck/crank_slider.rs), [trajectory.rs](../../src/atrium/fleck/trajectory.rs), [src/atrium/series/](../../src/atrium/series/), [road-20m.tflx](../examples/road-20m.tflx), [road-25m.tflx](../examples/road-25m.tflx)

## Learning Goals
- Follow the hand-worked **20 m vs 25 m toll gate** example and see why a longer road doesn't double throughput.
- Understand how `traffic::network` guarantees order-independent merges, forks, loops, and travel delays.
- See the exact same snapshot/conservation/replay pattern reused across `shelf`, `CrankSlider`, `Trajectory`, and `AggregateSeries`.

---

## Script

### [00:00 – 01:00] Why Everyday Examples Matter
**[VISUAL / ON-SCREEN]**
Three icons: a toll gate (`road-20m.tflx` vs `road-25m.tflx`), a retail shelf (`1,200 mm`), and a piston mechanism (`30 mm` crank). Title: **Chapter 9: Applied Domain Simulations**.

**[NARRATION]**
A great framework proves itself when a brand-new problem feels *familiar* from line one.
In this chapter, we'll walk through five simple, concrete simulations—each one small enough to check with a pencil and paper—and watch them all reuse the exact same snapshot, conservation, replay, and Flux recording pattern.

---

### [01:00 – 03:30] Single-Road Gate: Does a Longer Road Clear More Cars?
**[VISUAL / ON-SCREEN]**
Draw a 20 m road (4 spaces at 5 m/car) and a 25 m road (5 spaces). Two cars arrive per second; Gate A lets 1/s through.
Show the table filling row by row:

| End of second | Arrived | 20 m on road | 20 m outside | 25 m on road | 25 m outside | Departed |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 2 | 1 | 0 | 1 | 0 | 1 |
| 2 | 4 | 2 | 0 | 2 | 0 | 2 |
| 3 | 6 | 3 | 0 | 3 | 0 | 3 |
| 4 | 8 | 3 | **1** | 4 | **0** | **4** |

**[NARRATION]**
Imagine two cars arriving every second at a gate that can only pass one car per second. Each stopped car needs 5 meters.
With a **20-meter** road, only 4 cars fit. At second 4, 3 cars are on the road, **1 car spills outside**, and **4 cars have passed through**.
Now extend the road to **25 meters** (5 spaces). At second 4, 4 cars fit inside, **0 spill outside**, and... **still only 4 cars have passed through!**
The longer road improves *spillover*, not *throughput*. If you want to clear all 8 cars, you need Gate B serving 2/s.

Inside `traffic/mod.rs`, `RoadRun` steps both gates in lockstep using Rube's `CycleRunner` and disjoint `CpuOutputPartition` slots, checks `outside + on_road + departed == arrived` every second, and saves the verified run as a `trellis.road-gate` Flux file.

**[CALLOUT / TEXT OVERLAY]**
`20 m vs 25 m at second 4: spillover drops (1 → 0), throughput unchanged (4 → 4).`

---

### [03:30 – 05:30] Multi-Route Traffic Networks (`traffic/network.rs`)
**[VISUAL / ON-SCREEN]**
Four mini-diagrams:
1. **Merge:** Two approaches feeding one gate road (priority order breaks ties)
2. **Fork with bypass:** One approach splitting to main gate and bypass
3. **Blocked-exit loop:** Vehicles circulate forever, total count preserved
4. **Non-junction crossing:** Two lines cross visually, zero exchange

**[NARRATION]**
**`RoadNetworkRun`** extends that exact same discipline to up to 64 roads and 600 seconds.
Nodes and links are sorted canonically by ID and `(priority, from_road, to_road)`—so **swapping input record order never changes the result**.
Each vehicle traverses at most one link per step, departures free downstream space on the *next* step, travel delays use explicit pipelines, and periodic signals gate both exits and turns.
Every network recording uses the shared **`IRecordedSample`** helper in `src/atrium/recording.rs`.

**[CALLOUT / TEXT OVERLAY]**
`Swapping stored road or link order produces byte-identical traces.`

---

### [05:30 – 07:00] Retail Shelf Space (`src/atrium/shelf/`)
**[VISUAL / ON-SCREEN]**
Draw a `1,200 mm` shelf holding twelve `100 mm` boxes. Place a `200 mm` sign in the middle—now only `10` boxes fit. Demand arrives for `11` items:
- No sign: sells `11`, misses `0`, remaining `1`
- With sign: sells `10`, misses `1`, remaining `0`

**[NARRATION]**
Now switch industries completely—from traffic to retail.
A 1,200 mm shelf holds twelve 100 mm products. Reserve 200 mm for a sign and ten fit. With demand for 11 items, the layout without the sign sells all 11 and keeps 1 on the shelf; the layout with the sign sells 10 and **misses 1 sale**.
`ShelfRun` rejects overlaps, zero widths, and out-of-bounds spans, tracks rejected deliveries separately, enforces `opening + accepted == sold + remaining` at every step, and saves to `trellis.shelf-space` Flux files—all without duplicating any host or recording infrastructure.

**[CALLOUT / TEXT OVERLAY]**
`Stock invariant: opening + accepted deliveries == sold + remaining`

---

### [07:00 – 08:30] Phase 6 Reference Modules
**[VISUAL / ON-SCREEN]**
Three side-by-side cards:
- **`fleck::CrankSlider`** — 30 mm crank, 100 mm rod → 60 mm stroke, constant rod length across 360°
- **`fleck::Trajectory`** — `AtomCoord`, explicit units, monotonic `time_ps`, `PairDistanceSeries(a, b)`, `trellis.trajectory`
- **`series::AggregateSeries`** — provenance (`id`, `question`, `source`, `units`), `low <= mean <= high`, empirical `Coverage`, `trellis.aggregate-series`

**[NARRATION]**
Trellis also ships three Phase 6 reference modules for future domains:
- **`CrankSlider`** models an inline crank, rod, and piston (verifying exact 60 mm stroke and constant rod length across a full turn).
- **`Trajectory`** validates offline molecular frames with stable atom IDs and computes exact pair-distance series.
- **`AggregateSeries`** stores synthetic aggregate research curves with explicit provenance, uncertainty bands, and empirical coverage checks.

---

### [08:30 – 09:00] Recap & Next Chapter
**[VISUAL / ON-SCREEN]**
Highlight **`parvis`** (`fenst`, `fascia`, `python`) on the four-layer Trellis map.

**[NARRATION]**
In **Chapter 10**, we step up to **`parvis`** to see how both AI assistants and human users interact with everything we just built—through `HeadlessHost` and the `fascia` desktop workbench.

---

## Chapter Recap & Exercise
- **Check your understanding:** Why does `RoadNetworkRun` sort links by `(priority, from_road, to_road)` before stepping? (*So the simulation never depends on input record ordering.*)
- **Try it:** Run `cargo test -p trellis --lib -- traffic shelf CrankSlider TrajectoryPairDistance AggregateSeries`.

---

## Exhaustive Module, File & Data-Structure Reference

### Complete File Inventory (`recording`, `traffic`, `shelf`, `series`, Phase 6 in `fleck`)

| File | Key Types / Schema | Responsibility |
| --- | --- | --- |
| `src/atrium/recording.rs` | `IRecordedSample` | Shared row-encoding and step-by-step replay verification (`VerifyRows`). |
| `src/atrium/traffic/mod.rs` | `GatePlan`, `RoadInput`, `GateCounts`, `RoadSample`, `RoadRun`, `RoadStep` | Single-road gate simulation via Rube `CycleRunner` and `CpuOutputPartition`. |
| `src/atrium/traffic/recording.rs` | Schema `trellis.road-gate` v1 | Binary/text Flux round-trip with exact replay check. |
| `src/atrium/traffic/network.rs` | `RoadNode`, `TurnLink`, `SignalPhase`, `RoadNetworkInput`, `NodeSample`, `NetworkSample`, `RoadNetworkRun` | Order-independent multi-route network (≤ 64 roads, ≤ 600 s) with travel delays and signals. |
| `src/atrium/traffic/network_recording.rs` | Schema `trellis.road-network` v1 | Binary/text Flux round-trip with exact replay check. |
| `src/atrium/traffic/_tests.rs` | 11 `jeeves_test!` cases | Reference, limits, discard, merge, fork, blocked loop, crossing, travel/signal, and recordings. |
| `src/atrium/shelf/mod.rs` | `ShelfSpan`, `ShelfInput`, `ShelfSample`, `ShelfRun` | Non-overlapping millimetre shelf capacity, demand/delivery simulation, and stock conservation. |
| `src/atrium/shelf/recording.rs` | Schema `trellis.shelf-space` v1 | Binary/text Flux round-trip with exact replay check. |
| `src/atrium/shelf/_tests.rs` | 4 `jeeves_test!` cases | Reference layouts, split bays, count limits, invalid layouts, and recordings. |
| `src/atrium/fleck/crank_slider.rs` | `CrankSlider`, `CrankSliderSample` | Exact inline crank-rod-piston kinematics (`Stroke`, `Eval`). |
| `src/atrium/fleck/trajectory.rs` | `AtomCoord`, `TrajectoryFrame`, `Trajectory` | Validated offline molecular trajectory with stable atom IDs and `PairDistanceSeries`. |
| `src/atrium/fleck/trajectory_recording.rs` | Schema `trellis.trajectory` v1 | Flux round-trip and revalidation for molecular trajectories. |
| `src/atrium/series/mod.rs` | `SeriesBand`, `AggregateSeries` | Synthetic aggregate research curves with provenance, `low <= mean <= high`, and `Coverage`. |
| `src/atrium/series/recording.rs` | Schema `trellis.aggregate-series` v1 | Flux round-trip and revalidation for aggregate time series. |
| `src/atrium/series/_tests.rs` | `AggregateSeriesUncertaintyAndCalibration` | Provenance, invalid bands, missing timestamps, empirical coverage, and Flux round-trip. |

### Data Flow Diagram

```mermaid
flowchart LR
    Sketch["SketchDocument line"] --> RI["RoadInput (traffic/mod.rs)"]
    RI --> RR["RoadRun (CycleRunner + CpuOutputPartition)"]
    RR --> Flux1["trellis.road-gate (.flx / .tflx)"]
    Net["RoadNetworkInput"] --> NR["RoadNetworkRun (canonical sort)"]
    NR --> Flux2["trellis.road-network"]
    Sh["ShelfInput"] --> SR["ShelfRun (stock invariant)"]
    SR --> Flux3["trellis.shelf-space"]
    Flux1 & Flux2 & Flux3 --> Shared["IRecordedSample::VerifyRows (atrium/recording.rs)"]
```
