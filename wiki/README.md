# Your first session with Trellis

Open a drawing program, create a circle, and imagine closing it for the day. You expect to reopen it tomorrow and still be able to change its radius. To make that possible, the program needs somewhere to keep the shape while you edit it, a way to turn it into a file, and a way to draw it again when you return. That one task gives you a way into Trellis.

Trellis is a collection of tools written in Rust and a desktop application called the **workbench**. The workbench also lets you inspect a 3D model, explore a circuit, or see how its signals change over time. You can follow this guide without knowing Rust or having a model of your own.

## Find the right folder

Open a terminal in your local copy of Trellis. On Windows, PowerShell is an example of a terminal shell you can use. The **repository root** means the top-level Trellis folder. It contains `README.md`, `Cargo.toml`, `rust-toolchain.toml`, and the `src` and `wiki` folders. In PowerShell, `Get-Location` tells you where you are, and `Get-ChildItem -Name` lists the entries there. Use `cd` followed by the path to your checkout if you started somewhere else.

You’ll need Rust managed by **rustup**, which selects the compiler and installs toolchain components. **Cargo** is Rust’s build and test tool. `Cargo.toml` describes what Cargo should build, while `rust-toolchain.toml` specifies the nightly compiler and components this checkout needs. Run `cargo --version` from the repository root to check that your shell can find Cargo. Then continue in that same terminal. [Pinned toolchain](../rust-toolchain.toml)

## Run one small check

Start by asking Trellis what it can do.

```powershell
cargo run -- --help
```

Cargo builds Trellis and starts it. Read the command in two parts. Everything before `--` tells Cargo what to do. Everything after it is passed to Trellis. When it starts, you should see a usage list that includes `--ui` for the desktop and `-t` for tests. Your terminal prompt then returns.

The first build can take time because it needs to prepare dependencies and compiler components. Trellis also compiles a shader, a small program for the graphics processor, during a normal root build. Once dependencies and components are available locally, you can put `--offline` before the separator, as in `cargo run --offline -- --help`.

Now try a small part of the built-in test suite.

```powershell
cargo run -- -t Karst::FlitAndLinkWireFormat
```

Karst models how requests travel between processors and memory. Cove, the Trellis test runner, looks for a test whose name contains `Karst::FlitAndLinkWireFormat`. The `-t` flag enables assertions, the comparisons between what happened and what the test expected. In this case, one assertion checks that a write request eventually puts the expected bytes in simulated memory.

Look for `[ PASS ] Karst::FlitAndLinkWireFormat` and a summary beginning with `1 tests run, 1 passed, 0 failed.` You may also see a count of skipped tests. Those are the cases outside the filter. If the summary says zero tests ran, check the spelling of the filter. [Walk through the memory request](modules/karst.md)

| What you see | What to check |
| --- | --- |
| Cargo cannot find `Cargo.toml` | Change to the folder that contains the top-level manifest and run the same command there. |
| The shell cannot find `cargo` | Check that Rust is installed through rustup and open a fresh terminal after setup. |
| Offline mode cannot find a dependency | Use the command without `--offline` when you have network access so Cargo can fetch it. |
| The build stops before Trellis starts | Read the first compiler, toolchain, or dependency error. A test result appears only after the build succeeds and the executable runs. |

## Put something on screen

Run `cargo run -- --ui` from the same folder. Leave the terminal open while the workbench window is running.

1. Choose **New Sketch** from the toolbar or the **File** menu. This opens a blank canvas, the area where you draw.
2. Choose **Circle**. Click once for the center, move the pointer outward, and click again to set the radius. The outline should remain when you move away.
3. Switch to **Select** and click the circle’s outline. In the properties panel, look for **Radius**. Move the pointer back over the canvas and zoom with the wheel. The circle takes up more or fewer pixels and the radius field keeps its value.
4. Enter a different positive radius and choose **Apply changes**. The stored geometry now describes a different circle. You can check the new radius in the same field.
5. In the sketch tab’s **File** menu, choose **Save Text (.tflx)**. For a new sketch, this uses `Sketch.tflx` in the folder where you launched Trellis. Wait for the **Saved** message. If Trellis asks whether to replace an existing file, cancel to keep that file and continue to the viewer walkthrough. Otherwise, close the saved tab, open `Sketch.tflx` from Explorer, select the circle, and check its radius.

That experiment gives three modules a purpose. **Fenst** holds the sketch model, including the radius. **Fascia** handles the window, the controls, and what you see on the canvas. **Flux** encodes the document when you save it. You can open the saved text file in an editor to inspect what the program stored, or try the viewer walkthrough to load a four-line triangle model. [Sketch model](modules/fenst.md) · [Saved sketch walkthrough](formats/flux-file-format.md) · [Geometry viewer walkthrough](geometry-viewer.md)

## Choose a subject to explore

| If you’re wondering… | Start here |
| --- | --- |
| Where do values live, and who can change them? | [Silo and borrowed views](modules/silo.md), then [Flock and shared work](modules/flock.md) |
| How do I review AI-generated Rust in Trellis? | [Follow a calculation through the Rust code](trellis-ai-generated-rust-review.md) or read the [Rattle and Rust comparison](rattle-rust-review.md) |
| How does a line of text turn into a shape? | [Shard and parsing](modules/shard.md), then [Fleck and geometry](modules/fleck.md) |
| Where does work go after I click a button? | [Fascia and the desktop](modules/fascia.md), [Heist and jobs](modules/heist.md), then [Stalks and synchronization](modules/stalks.md) |
| What does the computer run to produce an answer or draw a frame? | [Swarm and compute](modules/swarm.md), [Symph and camera math](modules/symph.md), and [Drove and shaders](modules/drove.md) |
| How does a circuit remember what happened over time? | [Rube and waveforms](modules/rube.md) |
| How does a memory request travel? | [Karst and the modeled interconnect](modules/karst.md) |
| How can memory and a decoder work on consecutive letters at the same time? | [Run the unified simulation example](unified-simulation.md) and [Labyrinth module guide](modules/labyrinth.md) |
| What does it mean to run a machine inside a simulator? | [Zephyr and guest machines](modules/zephyr.md), then [Crew and messages](modules/crew.md) |
| How can a program do algebra with an unknown number? | [Fresco and expressions](modules/fresco.md) |
| How does Trellis prove circuit equivalence or solve Boolean and integer constraints? | [Metron SAT & SMT](modules/metron.md) |
| Can I use Trellis from a Python prompt? | [The optional Python module](modules/python.md) |
| How do all the parts fit together? | [Architecture and the complete module map](architecture.md), then [the bottom-up Trellis Story](Trellis-Story.md) |

## Plans & References

A name such as `trellis::silo` is how Rust code refers to a group of related code called a module. The **Path** near the top of each module page takes you to its source, and the [Project Reference](project-reference.md) indexes every source file, class-like struct/enum, trait, and primary method across all 21 modules. Look up unfamiliar terms as you encounter them in the [Glossary](glossary.md).

When you open the source, start with its file summary, then the type descriptions and operation headings. [Read a source file](project-reference.md#read-a-source-file) walks through a result record, a writable partition, and the traits that describe array access.

For a walkthrough of a sketch from editing through background computation to the display, read the [implementation review and phased plan](plans/implementation-review.md). It also tracks open issues in geometry, storage and job handling.

If you’re contributing, start with the [Workbench and simulation evolution roadmap](plans/remaining-implementation-roadmap.md). It follows a simulated result from the workbench into the framework and tracks the active integration stages, while the [Metron implementation plan](plans/metron-implementation-plan.md) and [Metron enhancement plan](plans/metron-integrated-enhancement-plan.md) record the completed SAT/SMT phases. [Flux file format](formats/flux-file-format.md) · [Engineering and documentation guidance](../agents/AGENTS.md#writing-documentation)
