# Rattle and Rust under the Trellis directives

*Review, 20 December 2026*

Suppose six slots in a larger calculation have indices 10 through 15. You give the first two slots to one worker and the other four to a second worker. How can you tell whether both workers might write to slot 12?

In Trellis, follow the writable views through the Rust code and check the result with a test. Rattle, an experimental Rust-like language, also lets a programmer state a rule mathematically and have a tool check a proof of it. This comparison uses Trellis source and Rattle’s published documentation. The [Trellis engineering directives](../agents/AGENTS.md) describe the project’s review process.

## Who can write to slot 12?

In the Flock test, the caller lends six slots to a `CpuOutputPartition` starting at 10. Calling `SplitAt(2)` consumes that partition and returns two exclusive views of the same array. The left view covers 10 and 11. The right starts at 12, so only its holder can write to slot 12. When each holder writes the global index into each slot, the caller sees `[10, 11, 12, 13, 14, 15]`. [Partition implementation](../src/skene/flock/kernel.rs) · [Flock tests](../src/skene/flock/_tests.rs)

That test runs on one thread. A second test uses `ExecuteScoped` to divide 96 slots among three workers. The caller can read the completed array once the method returns because the executor waits for all three workers. [Flock walkthrough](modules/flock.md) · [Scoped executor](../src/skene/heist/scoped.rs)

## How the languages express guarantees

| Concern | Rust with Trellis directives | Rattle |
| --- | --- | --- |
| Ownership | Borrowing, moves and named storage types | Borrowing and linear types that require explicit consumption unless dropping is allowed |
| Correctness | Types, validation and tests | Mathematical contracts checked during compilation |
| Unsafe operations | The author documents the conditions that make raw pointer access safe | Verified builds require proofs for unsafe operations too |
| Traversal | `USeg` describes the indices, `Traverse` visits them and `Span` can stop early | A proof can state what holds at each iteration and why a loop terminates |

Rattle’s `requires` clause states what a caller must establish. Its `ensures` clause states what holds when the function returns. For a split, one useful guarantee would be that the right view starts at the original base plus the number of elements in the left view. Rattle’s proof assistant, AnTT, checks proofs against the stated rules. A reviewer still needs to check that those rules describe the intended split. [Rattle language guide](https://github.com/anthropics/rattle/blob/main/rattle/docs/GUIDE.md) · [Verification assumptions](https://github.com/anthropics/rattle/blob/main/rattle/docs/THREAT_MODEL.md)

For a Trellis review that you can repeat, [follow a vector addition](trellis-ai-generated-rust-review.md#review-a-vectoradd-run) from its two inputs to the values observed after the workers finish.
