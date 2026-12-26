# Chapter 2 — `pedestel`: Data, Memory, Parsing, and Flux Files

- **Estimated Runtime:** ~9 minutes
- **Audience:** Beginners learning how Trellis stores and serializes data
- **Prerequisites:** Chapter 1
- **Companion Files:** [src/pedestel/silo/](../../src/pedestel/silo/), [src/pedestel/flux/](../../src/pedestel/flux/), [src/pedestel/cove/](../../src/pedestel/cove/), [src/pedestel/shard/](../../src/pedestel/shard/), [src/pedestel/stalks/](../../src/pedestel/stalks/)

## Learning Goals
- Tell the difference between `Arr`, `MutArr`, `Buff`, `Stash`, and `USeg`.
- Read and write Trellis traversal code instead of native `for` loops.
- Understand why `ISortedPairs` replaces hash maps in small registries.
- See how `flux` makes saved files self-describing and safely verifiable.

---

## Script

### [00:00 – 01:00] Why Start With Containers?
**[VISUAL / ON-SCREEN]**
Show five neatly labeled trays on a workbench: `Arr`, `MutArr`, `Buff`, `Stash`, `USeg`. Title: **Chapter 2: `pedestel` — Data, Memory, and Flux**.

**[NARRATION]**
In most languages, people grab a generic growable list or a hash map without thinking twice.
In Trellis, memory containers are part of the *design conversation*. When you see a type in `silo`, you immediately know whether the function is borrowing data to read, borrowing data to mutate, owning a fixed array, or building a growable buffer.

---

### [01:00 – 03:30] Meet the `silo` Family
**[VISUAL / ON-SCREEN]**
Animate each container one at a time with color coding:
- **`Arr<'a, T>`** (cool blue): read-only borrowed view (`ptr + u32 len`)
- **`MutArr<'a, T>`** (amber): exclusive writable borrowed view (`ptr + u32 len`)
- **`Buff<T>`** (teal): owned fixed-capacity array
- **`Stash<T>`** (purple): owned growable builder that converts into `Buff<T>` with `.IntoBuff()`
- **`USeg`** (white dashed bracket): index range `[first .. first + len)`

**[NARRATION]**
Let's meet the five types you'll see in almost every file.

**`Arr`** is a borrowed read-only view over contiguous items. A function taking `Arr` promises it will only look—never modify.
**`MutArr`** is an exclusive writable view. You can only get one from storage you actually own or borrow mutably—you can never sneak a `MutArr` out of an `Arr`.
**`Buff`** owns a fixed-size block of items. Once built, it stays compact and predictable.
**`Stash`** is your builder. Push items into a `Stash` while you're collecting them, then call `.IntoBuff()` to freeze the finished result into a `Buff`.
And **`USeg`** is just a range of `u32` indexes—like "elements 10 through 19".

**[CALLOUT / TEXT OVERLAY]**
`Collect into Stash → freeze with .IntoBuff() → lend as Arr (read) or MutArr (write)`

---

### [03:30 – 05:00] Traversal Without Raw Loops
**[VISUAL / ON-SCREEN]**
Side-by-side comparison:
Left (crossed out): `for i in 0..arr.len() { ... }`
Right (highlighted green):
```rust
arr.USeg().Traverse( |i| { ... });
arr.USeg().TraverseRev( |i| { ... });
let all_ok = arr.USeg().Span( |i| arr[i] <= limit);
```

**[NARRATION]**
In Trellis algorithms, we avoid raw `for` loops over integer ranges. Instead, we ask a `USeg` to walk itself.
`Traverse` visits every index forward. `TraverseRev` walks backward. `TraverseMut` gives mutable access. And `Span` walks until your check returns `false`—perfect for validation, where you want to stop at the very first broken invariant.

**[CALLOUT / TEXT OVERLAY]**
`Span stops early on the first false check.`

---

### [05:00 – 06:30] Sorted Pairs Instead of Hash Maps & `Stk`
**[VISUAL / ON-SCREEN]**
Show a sorted table of `(JobId, CancellationToken)` pairs with binary-search arrows landing on key `42`. Then show `StashNonCopyEmptyFullAndDrop` test output.

**[NARRATION]**
For small registries—like open workbench tabs, pending saves, or active cancellation tokens—Trellis avoids hash maps and uses **`ISortedPairs`** over a private `Stash`. Keys stay sorted and unique, lookups use binary search, and removing an entry closes the gap in place with zero extra allocation.

And when a low-level buffer needs thread-safe pushing into pre-allocated slots, **`Stk`** pairs a `MutArr` with an `AtomicU32` counter whose top bit acts as a tiny spinlock. Our audit in `cast.rs` confirms raw-pointer helpers like `MutAliasPtr` have zero production callers—keeping unsafe code isolated at documented boundaries.

**[CALLOUT / TEXT OVERLAY]**
`ISortedPairs: binary-search lookup, in-place gap close, private Stash invariant.`

---

### [06:30 – 08:15] `cove`, `stalks`, `shard`, and `flux`
**[VISUAL / ON-SCREEN]**
Show a four-card grid:
- **`cove`**: `jeeves_test!`, `jeeves_assert!`, `jeeves_assert_eq!`
- **`stalks`**: low-level concurrency primitives (`SpinMutex`)
- **`shard`**: composable grammar parser (powers `.obj`, `.pts`, expressions)
- **`flux`**: self-describing `.flx` (binary) and `.tflx` (text) files

Show a snippet of a `.tflx` file header containing `Schema`, `SchemaVersion`, and `Payload`.

**[NARRATION]**
Rounding out `pedestel`:
**`cove`** provides our test macros—like `jeeves_test!`—so every test registers automatically with both Cove and Rust's `cargo test`.
**`stalks`** provides tiny synchronization primitives like `SpinMutex`.
**`shard`** is our grammar-driven parser toolkit used for Wavefront `.obj`, `.pts` point clouds, and formulas.
And **`flux`** is our serialization layer—no `serde` anywhere. Every Flux file carries a `Schema` name and `SchemaVersion` right in its metadata, so a reader immediately knows whether it's looking at a sketch, a road simulation, a shelf layout, or a molecular trajectory—and refuses anything with a bad version or tampered rows.

**[CALLOUT / TEXT OVERLAY]**
`Flux formats: .flx (compact binary) · .tflx (human-readable text)`

---

### [08:15 – 09:00] Recap & Next Chapter
**[VISUAL / ON-SCREEN]**
Highlight **`skene`** on the four-layer Trellis map.

**[NARRATION]**
Now you know how Trellis stores, walks, parses, and saves data.
In **Chapter 3**, we step onto the stage machinery—**`skene`**—and meet Trellis's signature pattern for safe parallel execution: `CpuOutputPartition`.

---

## Chapter Recap & Exercise
- **Check your understanding:** Why does `Stash` convert into `Buff`? (*So construction can grow while the finished data stays compact and fixed.*)
- **Try it:** Run `cargo test -p trellis --lib -- StashNonCopyEmptyFullAndDrop` to watch non-`Copy` values be pushed, rejected when full, split, popped, and dropped exactly once.

---

## Exhaustive Module, File & Data-Structure Reference

### Complete File Inventory (`src/pedestel/`)

| Module | File | Responsibility |
| --- | --- | --- |
| `cove` | `mod.rs`, `context.rs`, `jeeves.rs`, `runner.rs`, `_tests.rs` | Test registration (`jeeves_test!`), assertions (`jeeves_assert!`, `jeeves_assert_eq!`), execution context, and CLI runner (`cargo run -- -t`). |
| `silo` | `arr.rs` | `Arr<'a, T>` (read-only view) and `MutArr<'a, T>` (exclusive writable view, `SplitAt`, `SwapAt`, `QSort`). |
| `silo` | `buff.rs` | `Buff<T>` fixed-capacity owning buffer and internal `RawBuff<T>` allocation substrate. |
| `silo` | `stash.rs` | `Stash<T>` growable owning builder with `Push`, `Pop`, `PushX`, `IntoBuff`, and `Stk`. |
| `silo` | `stk.rs` | `Stk<'a, T>` atomic stack view using MSB `LOCK_BIT` spinlock on `AtomicU32` for thread-safe push/pop. |
| `silo` | `useg.rs` | `USeg` index segment (`New`, `FromLen`, `WithLen`) with `Traverse`, `TraverseRev`, `Span`, `BinarySearch`. |
| `silo` | `traits.rs` | Core traits `IArr`, `ISortedPairs` (logarithmic lookup, ordered insert/remove closing gaps in place). |
| `silo` | `cast.rs` | `ICastExt` (`bytemuck::Pod` checked casts), raw pointer helper traits, `MutAliasPtr` (documented zero production callers). |
| `silo` | `dset.rs`, `fifo.rs`, `mod.rs`, `_tests.rs` | `DisjointSet` union-find backed by `Stash`, fixed-capacity `Fifo<T, N>`, re-exports, and unit tests. |
| `stalks` | `mod.rs`, `affinity.rs`, `coro.rs`, `node.rs`, `work.rs`, `_tests.rs` | Core affinity binding, coroutine primitives, intrusive node links, and `SpinMutex<T>`. |
| `shard` | `mod.rs`, `parser.rs`, `shardtree.rs`, `charset.rs`, `leaves.rs`, `numbers.rs`, `actionshard.rs`, `binshard.rs`, `jsonshard.rs`, `primeshard.rs`, `repeatshard.rs`, `_tests.rs` | Composable grammar parser framework powering `.obj`, `.pts`, `.vcd`, `.sdc`, Verilog, and Fresco expressions. |
| `flux` | `mod.rs`, `fluxbasics.rs`, `fluxexport.rs`, `fluximport.rs`, `instream.rs`, `outstream.rs`, `jsonoutstrm.rs`, `compress.rs`, `_tests.rs` | Native serialization traits (`IFluxExportSource`, `IFluxImportSource`), `FluxValue`, byte/text streams, and compression. |
| `flux/file` | `mod.rs`, `codec.rs`, `metadata.rs` | `FluxFile` envelope with `Schema`, `SchemaVersion`, `Encode`/`Decode` (`.flx` binary and `.tflx` text). |

### Data Flow Diagram

```mermaid
flowchart LR
    Src["Input bytes / stream"] --> Shard["shard grammar (parser.rs)"]
    Shard --> Stash["Stash&lt;T&gt; (stash.rs)"]
    Stash -- "IntoBuff()" --> Buff["Buff&lt;T&gt; (buff.rs)"]
    Buff -- "borrow read" --> Arr["Arr&lt;'a, T&gt; (arr.rs)"]
    Buff -- "borrow write" --> MutArr["MutArr&lt;'a, T&gt; (arr.rs)"]
    Arr --> USeg["USeg Traverse / Span / BinarySearch"]
    Buff --> Flux["FluxFile Encode/Decode (flux/file/codec.rs)"]
    Flux --> Disk[".flx (binary) / .tflx (text)"]
```
