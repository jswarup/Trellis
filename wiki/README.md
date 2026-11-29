# Your first session with Trellis

Trellis is a collection of Rust tools with a desktop application called the **workbench**. You can use it to draw a sketch, inspect a 3D model, or watch signals change in a simulated circuit. Those activities share a basic problem. The program needs to bring data into memory, do something with it, and show you a result you can understand.

## Run one small check

You’ll need a local copy of the repository and a Rust installation managed by rustup. Open a terminal (PowerShell works on Windows) in the folder containing the top-level `Cargo.toml`. That file describes what Cargo, Rust’s build tool, needs to compile. Trellis also specifies a particular nightly Rust compiler and components in [rust-toolchain.toml](../rust-toolchain.toml).

Start with a command that prints help and exits.

```powershell
cargo run -- --help
```

Cargo builds Trellis, then runs it. The first `--` ends Cargo’s options, so `--help` reaches Trellis. The first build can take time and needs access to dependencies and compiler components. Seeing shader compilation here is expected. The build includes programs for the graphics processor even when you plan to use the terminal. Once Trellis starts, look for a usage list with `--ui` and `-t`.

Now try a small part of the built-in test suite.

```powershell
cargo run -- -t Karst::FlitAndLinkWireFormat
```

Karst models how requests travel between processors and memory. Here you’re asking Cove, the test runner, to run one case that checks how a small unit of traffic is encoded for a link. An assertion compares an observed result with an expectation. Read the summary at the bottom. A successful run has at least one test run and zero failed. If a test fails, its name tells you which scenario to investigate. If Cargo stops before the usage list or any tests appear, the first compiler or dependency error is the place to start.

## Put something on screen

Run `cargo run -- --ui` from the same folder. In the workbench, choose **New Sketch**, select **Circle**, and draw one on the canvas. Zoom with the wheel, then select the circle and edit its radius in the properties panel. Both actions change the picture. Only editing the radius changes the geometry that should come back when you save and reopen the sketch.

That little experiment gives three modules a purpose. **Fenst** holds the sketch model, including the radius. **Fascia** handles the window, the controls, and what you see on the canvas. **Flux** encodes the document when you save it. If you prefer working with a file you can inspect by eye, the viewer guide includes a complete four-line triangle model you can type yourself. [Geometry viewer walkthrough](geometry-viewer.md)

## Choose a subject to explore

| If you’re wondering… | Start here |
| --- | --- |
| Where do values live, and who can change them? | [Silo and borrowed views](modules/silo.md), then [Flock and shared work](modules/flock.md) |
| How does a line of text turn into a shape? | [Shard and parsing](modules/shard.md), then [Fleck and geometry](modules/fleck.md) |
| How does a circuit remember what happened over time? | [Rube and waveforms](modules/rube.md) |
| What does it mean to run a machine inside a simulator? | [Zephyr and guest machines](modules/zephyr.md), then [Crew and messages](modules/crew.md) |
| How can a program do algebra with an unknown number? | [Fresco and expressions](modules/fresco.md) |
| How do all the parts fit together? | [Architecture and the complete module map](architecture.md), then [the bottom-up Trellis Story](Trellis-Story.md) |

Each module guide begins with an example and goes on to describe the implementation. A name such as `trellis::silo` is how Rust code refers to a module. The **Path** near the top of its page tells you where its source lives in the checkout. When you want to know what contributors are still building, the [implementation roadmap](plans/remaining-implementation-roadmap.md) records outstanding work and how its results will be checked.
