# Trellis Engineering Directives

These directives apply to all code in Trellis. Follow the configured formatter and the conventions already established in the owning module.

## Aim and Human–AI Collaboration

Build a human–AI coworking model that produces Rust code people can read, reason about, and maintain. Humans define the intent and constraints, AI implements them using Trellis conventions, and humans review the result. A reviewer should be able to picture where the data lives, who can change it, and where it goes next.

- Reuse small, purpose-specific traits and established traversal and ownership patterns. Give recurring behavior a consistent name and contract so reviewers can recognize it across modules. Introduce a trait when it captures a meaningful contract that callers or implementations share.
- Make data and control flow visible at the relevant boundary. Use types and signatures to show ownership, read and write access, and the range touched. Make allocation, layout assumptions, and synchronization explicit where they affect correctness or cost.
- Prefer direct code and familiar patterns. Use types, validation, or targeted tests to enforce the guarantees reviewers rely on. During review, check that the implementation follows the intended pattern and that its name accurately describes its behavior.

`CpuOutputPartition` is the reference pattern. It owns one disjoint mutable range, can split that range without overlap, preserves the global index base, and joins scoped workers before returning. New execution abstractions should make equivalent ownership, range, and completion facts visible in their APIs.

## Writing documentation

Write the README and wiki for an absolute beginner. Assume the reader has never used Trellis and may also be new to terminals, Rust, or the domain. Use a conversational voice and give the reader enough detail to follow the reasoning at their own pace.

- Start with a concrete goal or situation. Walk through a small example using specific inputs, explain why each step matters, and show the result the reader can observe or calculate.
- Explain unfamiliar terms and acronyms in plain language when they first matter. Connect them to the example and link to the [wiki glossary](../wiki/glossary.md) or a focused guide where useful.
- When giving a command, explain where to run it, what the reader needs beforehand, and how to recognize success. Explain common failure output when it helps the reader finish the example. Label hand-worked examples as such when there is no corresponding command.
- Keep detailed reference material available after the walkthrough. Explain who owns the data, who can change it, where it goes next, and when an operation is complete whenever those details matter.
- Mark dated findings and proposals as such. Check statements about current behavior against the owning code or tests when revising a guide, and link to the source or a relevant test that readers can follow.

## Architecture and Performance

- Keep hot paths allocation-conscious. Prefer stack storage, borrowing (`Arr`, `MutArr`, `USeg`), moves, and compact contiguous representations.
- Use fixed-capacity `Buff` where practical. Do not add heap-backed storage without a clear ownership or growth requirement.
- Keep traits small and purpose-specific. Pure interface traits use the `I` prefix, such as `IArr`, `IStream`, and `IWorker`.
- Preserve subsystem boundaries. The core subsystems are `cove`, `silo`, `stalks`, `heist`, `flux`, `shard`, `swarm`, `karst`, `zephyr`, `crew`, and `fascia`.
- Do not introduce `serde` or `tokio`; use the project's `flux` serialization and `heist` execution facilities.

## Data and APIs

- Keep struct fields private and name them with a leading underscore, such as `_Ptr`, `_Size`, or `_Inner`. Expose state through methods.
- **Record vs. Non-Record Struct Visibility (Strict Invariant)**:
  - **Only Records may have public data members**: If any data needs to be public, it must be part of a record. A *record* is a passive info store / DTO / POD value carrier (e.g., geometric tuples like `Pt3f`, stats snapshots like `NodeStats` or `KarstCycleTrace`, or configuration records) that does not execute lifecycle algorithms or manage operational state.
  - **All non-record structs must have strictly private data members**: Functional data structures, engines, orchestrators, schedulers, worker actors, caches, and stateful components (e.g., `SimEngine`, `Atelier`, `AtelierState`, `Maestro`, `CrewNode`, `PythonConsoleEngine`) must keep all data members strictly private, prefixed with a leading underscore (`_Field`).
  - **Prohibition of `pub _Field`**: Combining `pub` with a leading underscore is strictly prohibited on non-record structs. Expose state, diagnostics, and mutations exclusively through public methods and accessors.
  - **Legacy Code Note**: Historical UI or prototype structs (e.g., in early `fenst` layouts) that contain `Cell` or non-standard visibility represent technical debt undergoing migration; never use them as precedent for new code.
- Do not expose Rust slices &[T] or `Vec<T>` in core public APIs or Data-Structures. Use `Arr<'a, T>`, `MutArr<'a, T>`, `Buff<T>`, `Stash<T>`, and `USeg` as appropriate.
- Construct `Arr` and `MutArr` from Rust borrows where possible. Raw construction belongs at a documented unsafe boundary. Mutable storage must remain represented by `MutArr`; do not recover mutable access from `Arr`.
- Use checked UTF-8 conversion for untrusted bytes and `bytemuck::Pod` for typed byte reinterpretation.
- Avoid use of Hashmaps, prefer using sorted arrays.
- Prefer the project construction helpers: `Buff![...]`, `Stash![...]`, `USeg::New`, and `USeg::FromLen`.
- Use `u32` for container indexes, counts, and segment bounds unless another width is explicitly required by an external API or address space.
- Never use `Option<u32>`; use `u32::MAX` for invalid values.
- Prefer `From` and `.into()` for conversion. Where callers would otherwise need routine numeric casts, accept `impl Into<u32>` or an equivalent bounded generic type.

## Ownership, Memory & Concurrency

- **Prohibition of `std::rc::Rc`**: Single-threaded reference counting is prohibited across the entire repository. Use contiguous project arenas (`Buff`, `Stash`), zero-cost handles/IDs, or unique ownership (`Box`).
- **Prohibition of `std::cell::Cell` & `std::cell::RefCell`**: Runtime-checked interior mutability and dynamic borrow tracking are prohibited. Single-threaded mutations must use compile-time exclusive references (`&mut self`) or explicit transactional staging.
- **Strict Avoidance of `std::sync::Arc`**: Avoid `Arc` across the codebase. Do not wrap domain models, AST nodes, or simulation endpoints in `Arc`.
  - Prefer ID handles (`u32` node IDs, arena indices) and lightweight copyable handle structs over `Arc`.
  - Prefer `Box<dyn Fn(...) + Send + Sync>` for closures and callbacks instead of `Arc<dyn Fn...>`.
  - Prefer scoped threads (`std::thread::scope`) for borrowing in unit tests and parallel tasks instead of heap-allocating atomic variables inside `Arc`.
  - `Arc` is permitted only where strictly required across asynchronous execution boundaries that outlive the caller without a parent scope (e.g., streaming background 3D file loaders to GUI event loops or global scheduler shutdown detection). Never re-introduce `Arc` around core data types, ASTs, or simulation nodes.
- **`std::cell::UnsafeCell` Constraint**: `UnsafeCell` is reserved strictly as the primitive substrate for low-level concurrency primitives (`SpinMutex<T>`). Never use `UnsafeCell` or raw pointer transmutation to circumvent the borrow checker in non-concurrent data structures.

## Traversal

- Do not use native `for` loops or integer ranges for project algorithms.
- Use `USeg` and the Trellis traversal methods.
    - Use `Traverse` and `TraverseRev` for forward and reverse traversal, `TraverseMut` and `TraverseRevMut` for mutable traversal, and `Span` for early exit.
- Use `USeg` search and sort operations rather than the corresponding std methods.

## Naming and Syntax
- Use `PascalCase` for types, functions, and methods.
- Prefix pure interface traits with `I`, such as `IArr` and `IStream`.
- Use `camelCase` for local variables and parameters.
- Keep standard Rust trait implementation methods in `snake_case`.
- Use private, underscore-prefixed struct fields, such as `_First`, `_Size`, and `_Ptr`.
- Place `return` on its own statement line.

## Formatting
- Follow [FORMATTING.md](FORMATTING.md) for source layout, braces, separators conventions.

## Tests and Verification
- Put component tests in that component's established `_tests.rs`, and declare them with `jeeves_test!` so each case is registered with both Cove and Rust's standard test harness.
- `cargo run -- -t` runs the registered test suite. `-c` runs console tests and `-e` runs examples; without `-t`, their assertions are disabled.
- Before completing a change, run the narrowest relevant check. For broad changes, run `cargo check --all-targets`, `cargo clippy -- -D warnings`, and the relevant test commands.
- Maintain `tools/trellis.natvis` visualizers when changing a core data structure that needs MSVC debugger inspection.

##  Execution Principles & Agent Workflow
- **Think Before Coding**:
  - State assumptions explicitly.
  - Surface trade-offs before implementing changes.
  - If a simpler approach exists, push back. If unclear, stop and ask.
- **Surgical Precision**:
  - Touch only what you must. Do not "improve" adjacent code, comments, or formatting.
  - Clean up only your own mess (remove unused variables/headers orphaned by your changes).
- **Simplicity First**:
  - Write the minimum code needed to solve the problem. Do not build speculative features, "flexible" abstractions, or unnecessary error handling.
- **Goal-Driven Execution**:
  - Define clear success criteria.
  - Loop and verify independently before declaring completion.
- **Verification**:
  - Always verify modifications with a clean build.
- **Commit Directive**:
  - Never run `git commit` or `git push` without an explicit directive from the user.
- **Always Review**:
  - Review the final diff for minimal footprint and strict compliance with project invariants before declaring completion.
