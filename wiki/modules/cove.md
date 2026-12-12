# Cove: Verification Framework & Test Harness

## How can you tell whether a change worked?

Suppose you changed the way a simulator advances one step. You can give it a known starting state, advance it, and compare the result with the state you expected. That comparison is an assertion. A test harness finds tests like this one, runs them, and reports which comparisons failed.

### Read one result from the runner

From the repository root, use this command to select a single case.

```powershell
cargo run -- -t Karst::FlitAndLinkWireFormat
```

Cove prints the case name next to `[ RUN ]`, followed by `[ PASS ]` when the comparisons succeed. The summary should begin with `1 tests run, 1 passed, 0 failed.` The name has two pieces. `Karst` is the suite, and `FlitAndLinkWireFormat` is the case. Filtering matches text anywhere in the full name and ignores capitalization. Try removing everything after `Karst` to see how a broader filter selects a whole group.

The `-t` flag is what enables Cove assertions. If you use `-c` or `-e` alone, you can see console or example output while assertions are bypassed. Use the summary to check both how many cases ran and whether you asked the runner to verify them. If a case fails, find its `jeeves_test!` declaration and read the setup, the action, and the expected result in that order. [Case used in this example](../../src/nexome/karst/_tests.rs)

**Path:** [`src/pedestel/cove/`](../../src/pedestel/cove/)\
**Crate Member:** `trellis::cove`  
**Status:** Verification Foundation

---

## 1. Module Overview & Mission

`cove` is Trellis's integrated test harness and verification runtime. Rather than relying on separate integration test binaries or rigid test registries, `cove` utilizes compile-time inventory collection (`inventory` crate) alongside custom assertion macros (`jeeves`) to allow any subsystem module to declare tests and runnable examples directly alongside source code.

### Design Principles
- **Colocated Tests**: Unit tests and integration benchmarks reside directly within each subsystem (under `_tests.rs`), registering automatically into a central inventory.
- **Dual Verification Modes**: A test declared via `jeeves_test!` can be executed both via the standard Cargo test harness (`cargo test`) and via the custom Trellis CLI runner (`trellis -t <Filter>`).
- **Rich Contextual Assertions**: Assertions record failures into a `TestContext` structure rather than immediately terminating the process, enabling multi-assertion error reports.

---

## 2. Component Hierarchy & File Map

```mermaid
flowchart TD
    subgraph TestDeclaration
        Jeeves[jeeves.rs: jeeves_test! Macros]
        Asserts[jeeves.rs: jeeves_assert! Macros]
    end
    subgraph TestRegistry
        Inventory[inventory::collect! TestCase]
        Context[context.rs: TestCase, TestContext, TestKind]
    end
    subgraph Execution
        Runner[runner.rs: run_all, RunOptions]
        CLI[trellis main.rs -t flag]
    end

    Jeeves --> Context
    Jeeves --> Inventory
    Inventory --> Runner
    CLI --> Runner
    Runner --> Asserts
```

| File | Primary Types & Functions | Description |
|---|---|---|
| `context.rs` | `TestCase`, `TestContext`, `TestKind`, `StandardTestGuard` | Core metadata definitions: test names, categories (`Test`, `Console`, `Example`), pass/fail/assert counters. |
| `jeeves.rs` | `jeeves_test!`, `jeeves_assert!`, `jeeves_assert_eq!`, `jeeves_assert_ne!`, `jeeves_println!` | Declarative macros providing test registration (`Test | Console | Example | XplrExample`) and assertion collection. |
| `runner.rs` | `run_all`, `RunOptions` | Discovers registered tests, applies command-line filters, executes cases, and prints formatted summaries. |

---

## 3. Core Data Structures & Types

### 3.1 `TestCase` & `TestKind`
Every test registered in the application creates a static `TestCase` instance:
```rust
pub struct TestCase {
    pub suite: &'static str,
    pub name:  &'static str,
    pub kind:  TestKind,
    pub func:  fn(&mut TestContext),
}

pub enum TestKind {
    Test,
    Console,
    Example,
}
```

### 3.2 `TestContext`
Passed by mutable reference into every test:
```rust
pub struct TestContext {
    pub kind:            TestKind,
    pub verbosity:       u8,
    pub asserts_enabled: bool,
    pub console_output:  bool,
    pub assert_count:    u32,
    pub pass_count:      u32,
    pub fail_count:      u32,
    pub current_suite:   &'static str,
    pub current_name:    &'static str,
}
```
Constructed via `TestContext::new(suite, name, kind, verbosity, asserts_enabled, console_output)`.

---

## 4. Feature-by-Feature Deep Dive

### 4.1 Declarative Test Registration (`jeeves_test!`)
Defining a test is frictionless:
```rust
jeeves_test!(Heist, WorkStealing, |ctx| {
    let atelier = Atelier::New(4);
    jeeves_assert_eq!(ctx, atelier.SzThreads(), 4);
});
```
This macro expands to two things simultaneously:
1. A static registration with `inventory::submit! { TestCase { ... } }` (plus `XplrExample` registration when tagged `XplrExample`).
2. A standard `#[test]` function guarded by `StandardTestGuard()` that invokes the closure and asserts `ctx.fail_count == 0`, ensuring full compatibility with `cargo test`.

### 4.2 CLI Test Filtering & Runner
The Trellis CLI binary can run specific subsystems on demand:
- `trellis -t Silo`: Runs only tests registered under the `Silo` suite.
- `trellis -t Karst`: Runs all Karst interconnect tests.
- `RunOptions`: Configures `filter`, `verbosity`, `asserts_enabled`, `console_output`, `run_all_tests`, `run_console`, and `run_examples`.

---

## 5. Integration Boundaries

- **Upstream Dependencies**: `inventory`.
- **Downstream Consumers**: Every subsystem in Trellis (`silo`, `stalks`, `heist`, `flux`, `shard`, `fresco`, `fenst`, `fleck`, `flock`, `symph`, `drove`, `swarm`, `rube`, `karst`, `crew`, `zephyr`, `fascia`) imports `cove` to register their test suites.
