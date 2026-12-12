# Silo: Storage, Traversal & Memory Primitives

## Who owns these numbers?

Suppose a file contains three points and you want to draw them twice. Somewhere, one object has to keep the coordinates alive between draws. A `Buff` can own that storage. The drawing code can borrow an `Arr`, a view that lets it read the same coordinates without making another copy. When the owner lends out a `MutArr`, the borrower can change the values in its assigned region.

When you see `USeg`, think of positions within those values. A segment tells you which indexes to visit. The buffer or view supplies the actual values. This distinction matters when two operations visit the same positions in different buffers.

### Draw the owner and its view on paper

Write `[8, 13, 21]` inside a box labeled `Buff`. Below it, draw an arrow from `Arr` to the same box. The arrow gives the caller a way to read the elements while the owner makes them available. There is still one list of numbers. Index 1 means the second slot and reads as 13.

Now imagine the owner lending that box through `MutArr` for an edit. A write to index 1 replaces 13 with 34. When the exclusive borrow ends, the owner can use the same three slots and sees `[8, 34, 21]`. Thinking through that handoff makes it easier to read a signature that asks for a mutable view and to identify when the caller can use the changed values. [Borrowed views](../../src/pedestel/silo/arr.rs) · [Flock’s writable partition](flock.md)

**Path:** [`src/pedestel/silo/`](../../src/pedestel/silo/)\
**Crate Member:** `trellis::silo`  
**Status:** Core Foundation Module

---

## 1. Choose storage by following the values

Imagine importing points one line at a time. After the first line you know you have one point. You may have thousands more before the file ends. A `Stash<T>` keeps the points you have already read and can grow as you push new ones. The letter `T` stands for the kind of value you store. The same container can hold coordinates in one part of Trellis and job identifiers in another.

Two counts matter while you build the list. **Size** tells you how many initialized elements you can use. **Capacity** tells you how many elements the current allocation has room for. A stash with capacity eight and size three has three points you can read. Reserving room in advance can reduce the number of times the importer has to obtain larger storage and move the points it already has.

At the end of the file, `ExtractBuff()` consumes the stash and returns a fixed-size `Buff<T>` containing the initialized values. When size equals capacity, the implementation can hand the allocation directly to the buffer. If three points occupy an allocation with room for eight, it moves the three into storage sized for three. An empty stash yields an empty buffer. This is why the handoff has a different cost depending on how full the builder is. [Stash implementation](../../src/pedestel/silo/stash.rs)

## 2. Borrow the values to read or edit them

The owner keeps the storage alive. Drawing code only needs permission to read the coordinates for the duration of a draw. It can take an `Arr`, a read-only view of consecutive elements. Code that edits the coordinates can take a `MutArr`, a writable view. Both point into existing storage. Changing a value through the writable view changes what the owner will see when the borrow ends.

A buffer’s fixed size and its contents are separate concerns. You can lend out a mutable view of three existing points and translate them. If your operation adds a fourth point, it needs storage that can grow. This is a useful question to ask when choosing an argument type for a new function. [Buffer implementation](../../src/pedestel/silo/buff.rs) · [Borrowed views](../../src/pedestel/silo/arr.rs)

## 3. Count positions with `USeg`

Suppose the next five points you want to visit start at index 10. Count them aloud: 10, 11, 12, 13, 14. The last index is 14, and the first index *after* the segment is 15. Trellis gives each of those answers a name. The following constructors show why it matters which number you have in hand.

| When you know… | Construct the segment | Positions visited by `Traverse` |
| --- | --- | --- |
| First and last positions | `USeg::New(10, 14)` | 10, 11, 12, 13, 14 |
| First position and count | `USeg::WithLen(10, 5)` | 10, 11, 12, 13, 14 |
| Just the number of elements in a whole view | `USeg::FromLen(5)` | 0, 1, 2, 3, 4 |
| The view is empty | `USeg::FromLen(0)` | No visits |

For the first two rows, `First()` is 10, `Last()` is 14, `Len()` is 5, and `End()` is 15. A segment describes positions only. Applying it to a particular buffer still requires those positions to exist in that buffer. To check the five-position example yourself, run `cargo run -- -t Silo::USegBasic` from the repository root. The test checks both endpoints and confirms that position 15 is outside the segment. [Segment implementation](../../src/pedestel/silo/useg.rs) · [Silo test cases](../../src/pedestel/silo/_tests.rs)

## 4. What happens if construction stops halfway?

When you know the number of points before you begin, `Buff::FromDispenser` can ask a function to produce one value per index. Imagine that function produces two values and then panics while making the third. Rust’s cleanup code must release both finished values, and only those two. Inside the constructor a guard counts successful initializations. If the stack unwinds, the guard uses that count for cleanup. On success, the completed buffer takes ownership. This bookkeeping matters when the elements themselves own resources. [Buffer construction](../../src/pedestel/silo/buff.rs)

## 5. Find the next piece of code

| When you need to… | Where to look |
| --- | --- |
| Process waiting items in arrival order | [Fifo](../../src/pedestel/silo/fifo.rs), a fixed-capacity queue that reuses slots as items leave |
| Take the most recently added item first | [Stk](../../src/pedestel/silo/stk.rs), a stack over borrowed storage with synchronized push and pop |
| Track which items belong to the same group | [DisjointSet](../../src/pedestel/silo/dset.rs), which can merge groups and find an item’s representative |
| Understand a shared array interface or a low-level conversion | [Array traits](../../src/pedestel/silo/traits.rs) (`IArr`, `IArrMut`) and [casting helpers](../../src/pedestel/silo/cast.rs) (`ICastExt`, `MutAliasPtr`) |
| Give two workers separate parts of one writable view | [Flock’s worked partition example](flock.md) |
| Complete `Arr`, `MutArr`, `Buff`, `Stash`, `Stk`, `Fifo`, `DisjointSet`, `USeg`, and `cast` method tables | [Silo reference](../project-reference.md#14-silo-srcpedestelsilo) |
