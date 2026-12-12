# Trellis glossary

Use this page when a word interrupts your reading. The examples use the same sketch, geometry, and simulation tasks as the [first-session guide](README.md). Each group links to a guide where you can see the terms in use.

## Running the program and reading the code

| Term | What it means here |
| --- | --- |
| Terminal and shell | The terminal is the window where you type commands. The shell, such as PowerShell, reads the commands and runs programs. |
| Repository root | The top-level folder of your Trellis checkout. It contains the main `Cargo.toml` and the `src` folder. |
| Cargo and rustup | Cargo builds and tests Rust packages. rustup manages Rust compiler versions and components. |
| Package, crate, and module | A Cargo package is described by a `Cargo.toml`. A crate is a unit the Rust compiler builds, such as a library or executable. A module groups related code inside a crate, such as `trellis::silo`. |
| Workspace | A group of Cargo packages that can be built together. The root workspace includes the main package and the Drove shader package. |
| Trait | A Rust contract that says what operations a type offers. A caller can use those operations with any type that implements the trait. |
| Assertion | A comparison between an expected and an observed result. A test might assert that the first byte in memory is `78` in hexadecimal. |
| Workbench | The Trellis desktop application. Its Explorer helps you find files and examples, while its tabs hold the documents and views you open. |

See the [first-session guide](README.md), [architecture map](architecture.md), and [Cove test runner](modules/cove.md).

## Following data through a program

| Term | What it means here |
| --- | --- |
| Ownership | Responsibility for keeping data alive. A `Buff` can own the coordinates of a model and release its storage when it is done. |
| Borrow | Temporary access to someone else’s data. An `Arr` borrows values for reading. A `MutArr` borrows them for exclusive writing. |
| Index, ID, and segment | An index is a position, usually counted from zero in Trellis code. An ID is a value used to identify something in an owning model. A `USeg` describes a span of indexes to visit. |
| Contiguous storage | Elements that lie next to each other in memory. Visiting neighboring elements follows that same order in memory. |
| Size and capacity | Size counts the usable elements already stored. Capacity counts how many elements fit in the current storage. |
| Parsing and grammar | Parsing recognizes structure in input. A grammar describes that structure, such as a letter followed by three coordinates in an OBJ vertex line. |
| Serialization and schema | Serialization encodes values for a file or a message. A schema describes what those values mean, such as which fields give a circle’s center and radius. |
| Transaction | A group of operations with a defined completion or rollback point. A failed edit can be discarded so readers continue to see the previous usable document. |
| Queue and backpressure | A queue holds items until something can handle them. When a full queue makes a sender wait, that waiting is a form of backpressure. |

See the guides to [Silo](modules/silo.md), [Shard](modules/shard.md), [Flux](modules/flux.md), and [Karst](modules/karst.md).

## Running work and drawing results

| Term | What it means here |
| --- | --- |
| Thread, job, and worker | A thread is a sequence of instructions the operating system can schedule. A job describes a piece of work. A worker takes a ready job and runs it. |
| Scoped execution and join | Workers borrow data for the duration of a scope. A join waits for them to finish so the caller knows when their borrowed access has ended. |
| Kernel and dispatch | A kernel describes a calculation, often for one position in an array. A dispatch asks a backend to run it for a range of positions. |
| Backend | The implementation that carries out an operation. For example, Swarm’s built-in compute backend runs standard kernels on the CPU. |
| Shader and uniform | A shader is a program built for the graphics processor. A uniform supplies values shared across a draw, such as camera settings. |
| Vertex, face, mesh, and point cloud | A vertex is a corner or position. A face connects vertices to form a surface. A mesh stores faces, while a point cloud stores individual samples in space. |
| Viewport, camera, and projection | The viewport is the on-screen area that displays a scene. The camera describes the viewpoint. Projection maps positions in the scene to positions in the view. |

See the guides to [Heist](modules/heist.md), [Flock](modules/flock.md), [Swarm](modules/swarm.md), and the [geometry viewer](geometry-viewer.md).

## Modeling circuits, machines, and formulas

| Term | What it means here |
| --- | --- |
| Signal, waveform, and VCD | A signal carries a modeled value. A waveform shows how that value changes over time. Value Change Dump (VCD) is a file format used to record those changes. |
| Cycle and flit | A cycle is a step in a simulation. In Karst, a flit is a small unit of traffic that fits in a link transfer. |
| Host, guest, and firmware | The host runs a simulation. A guest runs inside the simulated machine. Firmware is the program prepared to run on that guest’s processor. |
| MMIO and register | Memory-mapped input/output (MMIO) lets software talk to a device by reading and writing addresses. A register is a named device value or control at one of those addresses. |
| Expression graph and binding | An expression graph stores parts of a formula and which parts use other parts. A binding gives a variable a value for a particular calculation, such as `x = 3`. |
| Scalar and tensor | A scalar is one value. A tensor arranges values in a shape, such as a vector with three entries or a matrix with two rows and three columns. |
| Folio | A system model (such as a biological ODE network) loaded into Fresco's `ExprRepos` with named aggregate variables (`m_ParamAggr`, `m_FluxAggr`, `m_SpeciesAggr`, `m_SpeciesRateAggr`). |
| SAT and SMT | **SAT** (Boolean satisfiability) searches for true/false variable assignments satisfying clauses. **SMT** (satisfiability modulo theories) pairs SAT with a domain solver such as integer difference bounds (`x - y <= c`). |
| Miter and AIGER | AIGER represents combinational AND-inverter graphs. A **miter** compares two circuits and outputs true wherever their outputs differ, turning equivalence checking into SAT. |

See the guides to [Rube](modules/rube.md), [Karst](modules/karst.md), [Crew](modules/crew.md), [Zephyr](modules/zephyr.md), [Fresco](modules/fresco.md), and [Metron](modules/metron.md).
