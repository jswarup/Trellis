# Chapter 1 — Welcome to Trellis

- **Estimated Runtime:** ~6 minutes
- **Audience:** Absolute beginners; no prior Trellis or Rust experience required
- **Prerequisites:** A terminal and the Trellis repository cloned locally
- **Companion Files:** [src/lib.rs](../../src/lib.rs), [agents/AGENTS.md](../../agents/AGENTS.md), [architecture.md](../architecture.md)

## Learning Goals
- Understand *why* Trellis exists and the four layers that organize the codebase.
- Know the single guiding question Trellis forces every piece of code to answer.
- Run your first automated test suite and launch the Trellis desktop workbench.

---

## Script

### [00:00 – 00:45] Opening Hook
**[VISUAL / ON-SCREEN]**
Split screen: on the left, a 3D plate with two drilled holes; in the middle, a digital logic waveform; on the right, a line of cars queuing at a toll gate. Fade in the title: **Chapter 1: Welcome to Trellis**.

**[NARRATION]**
What do a drilled aluminum plate, a digital multiplier circuit, and a line of cars waiting at a toll gate have in common?
Normally, they live in completely separate software tools—each with its own file format, its own way of running background work, and its own hidden assumptions.
**Trellis** is a framework built in Rust that brings geometry, math, circuits, compute kernels, and applied simulations under one roof—using the *same* clear rules for where data lives, who is allowed to change it, and how every result is checked before you trust it.

**[CALLOUT / TEXT OVERLAY]**
`One question everywhere: Who owns the data, who can change it, where does it go next, and when is it done?`

---

### [00:45 – 02:15] The Four Layers (Whiteboard Map)
**[VISUAL / ON-SCREEN]**
Animated four-tier stacked diagram resembling a Greek theater—bottom to top:
1. **`pedestel`** — Foundation: `cove`, `silo`, `stalks`, `shard`, `flux`
2. **`skene`** — Execution & Compute: `heist`, `flock`, `symph`, `drove`, `swarm`
3. **`atrium`** — Domain Models & Solvers: `xeom`, `fleck`, `rube`, `fresco`, `metron`, `karst`, `zephyr`, `crew`, `labyrinth`, `traffic`, `shelf`, `series`
4. **`parvis`** — Host, UI & Python: `fenst`, `fascia`, `python`

**[NARRATION]**
Think of Trellis like a theater with four clearly named layers.

At the very bottom is **`pedestel`**—the stone base. It gives us our test harness, our memory containers, our lock-free helpers, our parser grammar, and our self-describing file format called Flux.

Above it sits **`skene`**—the stage machinery. It handles thread scheduling, safe parallel output splitting, and running compute kernels on the CPU, WebGPU, or CUDA.

In the center is **`atrium`**—where the real engineering domains live. Analytic 3D geometry in `xeom`. Sketches, solids, and extrusions in `fleck`. Digital circuits in `rube`. Formulas and derivatives in `fresco`. Formal SAT and SMT solving in `metron`. Plus systems simulators (`karst`, `zephyr`, `crew`), machine-learning experiments (`labyrinth`), traffic flow (`traffic`), retail shelf layouts (`shelf`), and synthetic aggregate time series (`series`).

And at the front is **`parvis`**—everything a person, script, or AI assistant talks to: the headless host in `fenst`, the desktop workbench in `fascia`, and the Python bindings in `python`.

**[CALLOUT / TEXT OVERLAY]**
`pedestel (foundation) → skene (execution) → atrium (domains) → parvis (host, UI, Python)`

---

### [02:15 – 03:30] The Human–AI Collaboration Idea
**[VISUAL / ON-SCREEN]**
Show a clean three-step loop:
`Human defines intent & constraints` → `AI writes clear Trellis code` → `Reviewer sees ownership, ranges & proof`

**[NARRATION]**
Trellis is designed around a simple idea: humans and AI tools should collaborate to produce code that is *calm, readable, and easy to verify*.
Instead of burying mutable state behind mystery wrappers or reference-counted pointers, Trellis makes ownership visible right in the function signature.
You won't find `Rc`, `Cell`, or `RefCell` in Trellis code. Instead, you'll see explicit read-only borrows, explicit writable ranges, `u32` indexes, and `u32::MAX` for "missing"—so a reviewer can trace a bug just by reading the types.

**[CALLOUT / TEXT OVERLAY]**
`Banned in Trellis: Rc, Cell, RefCell, Option<u32>`
`Preferred: Arr, MutArr, Buff, Stash, USeg, u32::MAX`

---

### [03:30 – 05:10] Hands-On: Your First Two Commands
**[VISUAL / ON-SCREEN]**
Terminal recording in the repository root (`c:\Work\Lapwing\Trellis`).
Type:
```powershell
cargo test -p trellis --lib -- RoadFlowReference
```
Wait for output showing:
`test atrium::traffic::_tests::RoadFlowReference ... ok`
`test result: ok. 1 passed; 0 failed`

Then type:
```powershell
cargo run -- --ui
```
Show the desktop workbench opening cleanly with Explorer, Command Palette, and themes.

**[NARRATION]**
Let's run two quick commands from the folder that contains `Cargo.toml`.
First, `cargo test -p trellis --lib -- RoadFlowReference`.
That runs a single hand-calculated traffic test and compares every single number against the model. When you see `1 passed; 0 failed`, you know your Rust toolchain and Trellis build are working.

Second, `cargo run -- --ui`.
In a few seconds, the desktop workbench opens. You can press `Ctrl+P` to jump to any file or example, or `Ctrl+Shift+P` for commands. If you're on a machine without a desktop window, Trellis also ships a CPU-only headless profile—we'll cover that in Chapter 10.

**[CALLOUT / TEXT OVERLAY]**
`Success signal: test result: ok. 1 passed; 0 failed`

---

### [05:10 – 06:00] Recap & Next Chapter
**[VISUAL / ON-SCREEN]**
Show the four-layer diagram again, highlighting **`pedestel`** for the next chapter.

**[NARRATION]**
You now have the full map of Trellis in your head: `pedestel`, `skene`, `atrium`, and `parvis`.
In **Chapter 2**, we'll open up the foundation layer—`pedestel`—and see how Trellis stores arrays, traverses ranges without raw loops, parses files, and saves self-describing Flux recordings.

---

## Chapter Recap & Exercise
- **Check your understanding:** Which layer owns `SketchDocument`? (*Answer: `atrium`, inside `fleck`.*) Which layer owns the desktop window? (*Answer: `parvis`, inside `fascia`.*)
- **Try it:** Run `cargo run -- -t` in the repository root to execute the registered test harness and watch the test categories scroll by.
