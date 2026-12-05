# Shard: Composable Parser Combinator Framework

## How does a line of text become data?

Consider the line `v 0 1 0` in a Wavefront OBJ geometry file. A person familiar with the format recognizes a vertex, a point with three coordinates. A program needs rules for recognizing the letter, separating the fields, and reading each number. A parser applies such rules to input.

A parser combinator builds a larger rule from smaller ones. Sequence means that one rule must succeed and then the next. Choice lets the grammar try alternatives. When reading a grammar below, first describe in ordinary words one line it should accept. Then follow the rules that consume that line.

### Walk a rule by hand

For a small teaching grammar, imagine that a line starts with `point`, then contains two numbers separated by spaces. On `point 2 5`, the first rule consumes the word, the next consumes whitespace, and the remaining rules recognize the two numeric values. The position in the input advances after each successful match. The sequence example below expresses that order.

Now try `point 2 north`. The grammar has matched a word and a number, but it still needs a second number. A larger grammar that tries this rule as one option needs to know where to resume if the option fails. Shard uses a position in the input, called a **mark**, to manage that. If a rule also constructs objects or records names in a separate context, that context needs its own staging or rollback. This distinction matters when a successful inner match sits inside a failing outer rule. [Parser and grammar implementation](../../src/pedestel/shard/parser.rs) · [Fresco expression parsing](fresco.md#parsing-and-construction)

**Path:** [`src/pedestel/shard/`](../../src/pedestel/shard/)\
**Crate Member:** `trellis::shard`  
**Status:** Parsing & Grammar Framework

---

## 1. Module Overview & Mission

`shard` is Trellis's composable, PEG-style (Parsing Expression Grammar) parser combinator framework. It allows complex formal syntax—including JSON, IEEE-1364 Verilog, Wavefront OBJ, PTS point clouds, and VCD digital waveforms—to be specified directly as executable grammar trees in Rust without requiring external parser generator tools (such as Lex/Yacc or Pest).

### Design Principles
- **Stream-driven.** Uses `flux::IStream` to access input and records offsets to resume after failed alternatives.
- **Composable Operator Grammar**: Grammars compose naturally using operator overloads (`>>` for sequence, `|` for choice, `*` for repetition) and declarative macros (`ShardTree!`).
- **Embedded Semantic Actions**: `ActionShard` allows inline semantic callbacks to populate domain objects during successful branch matches.
- **Bounded Recursion**: Built-in recursion depth protection preventing stack overflows on malicious or heavily nested inputs.

---

## 2. Component Hierarchy & File Map

```mermaid
flowchart TD
    subgraph ParserCore
        Parser[parser.rs: Parser]
        Marker[parser.rs: input offsets]
        IGrammar[parser.rs: IGrammar Trait]
        TreeMacro[shardtree.rs: ShardTree! Macro DSL]
    end
    subgraph Combinators
        Leaves[leaves.rs: Str, Char, Keyword]
        BinShard[binshard.rs: Seq >>, Choice |]
        RepeatShard[repeatshard.rs: Optional ?, Repetition *]
        ActionShard[actionshard.rs: Semantic Action Callbacks]
    end
    subgraph PrebuiltGrammars
        Charset[charset.rs: Character Sets, Ranges]
        Numbers[numbers.rs: Int, UInt, Real, Hex]
        JsonShard[jsonshard.rs: Complete JSON Parser]
        PrimeShard[primeshard.rs: WSpc Whitespace, Comments]
    end

    Parser --> Marker
    IGrammar --> Leaves
    IGrammar --> BinShard
    IGrammar --> RepeatShard
    IGrammar --> ActionShard
    BinShard --> PrebuiltGrammars
    TreeMacro --> BinShard
```

| File | Primary Types & Functions | Description |
|---|---|---|
| `parser.rs` | `Parser`, `IGrammar` | Core parsing engine managing stream positions, backtracking, and recursion limits. |
| `binshard.rs` | `BinShard` | Binary combinators: Sequential composition (`And` / `>>`) and Alternative choice (`Or` / `\|`). |
| `repeatshard.rs` | `RepeatShard` | Unbounded repetition (`*`), positive repetition (`+`), and optional match (`?`). |
| `actionshard.rs` | `ActionShard` | Attaches transformation functions or closure actions to grammar nodes upon match. |
| `leaves.rs` | `Str`, `Ch`, `Eof` | Terminal grammar leaves matching exact byte sequences, strings, or end-of-file. |
| `charset.rs` | `Charset` | Bitset-accelerated character class matching (alphanumeric, whitespace, custom ranges). |
| `numbers.rs` | `Int`, `UInt`, `Real`, `Hex` | High-speed numeric parsers directly extracting integers and floats without intermediate allocations. |
| `primeshard.rs` | `WSpc`, `PrimeShard` | Whitespace handling, line skipping, and lexical token framing. |
| `jsonshard.rs` | `Json`, `JSon` | Full standard RFC 8259 JSON parser grammar returning structured values. |
| `shardtree.rs` | `ShardTree!` | Declarative macro for constructing optimized combinator trees with inline action blocks. |

---

## 3. Core Data Structures & Types

### 3.1 `IGrammar` Trait
Every grammar shard implements `IGrammar`:
```rust
// Required method, shown without the provided parsing helpers.
pub trait IGrammar<Ctx = ()> {
    fn Match(&self, parser: &mut Parser, ctx: &mut Ctx) -> bool;
}
```

### 3.2 Parser and input position

`Parser` borrows a Flux input stream and keeps a stack of marks. Each mark is a byte offset. `ParseGrammar` pushes the mark for an attempted rule. On success it updates the enclosing mark to the position reached by the rule. On failure it drops the attempt’s mark. `ParseStr` also checks that the successful match reached the end of the input, so it can report trailing characters separately. [Parser source](../../src/pedestel/shard/parser.rs)

---

## 4. Feature-by-Feature Deep Dive

### 4.1 Compose a sequence

The `<` operator inside `ShardTree!` sequences the grammar pieces. This example uses literal spaces to match the teaching input exactly. A full match returns the byte offset at the end of the input.

```rust
use trellis::{ShardTree, shard::{IGrammar, Real}};

let grammar = ShardTree!("point" < " " < Real < " " < Real);
assert_eq!(grammar.ParseStr("point 2 5", &mut ()), Ok(9));
assert!(grammar.ParseStr("point 2 north", &mut ()).is_err());
```

### 4.2 Declarative ShardTree Macro (`shardtree.rs`)

The macro also accepts a character set in square brackets. For example, `["+-"]` matches one plus or minus sign, and `"point"` matches the whole word. Grammars can combine sequences, alternatives, repetition, and actions that store a recognized value in the caller’s context. [Macro implementation](../../src/pedestel/shard/shardtree.rs)

### 4.3 High-Performance Numeric Parsing (`numbers.rs`)
Directly consumes ASCII characters from the input stream and computes floating point values and integers using Horner's method, avoiding allocating intermediate string slices or invoking `str::parse::<f64>()`.

---

## 5. Integration Boundaries

- **Upstream Dependencies**: `flux` (`IStream`, `FixedStream`), `silo` (`Arr`).
- **Downstream Consumers**:
  - `rube::verilog_shard`: Parses IEEE 1364 Verilog netlists.
  - `rube::vcdio`: Parses multi-gigabyte VCD digital waveform files.
  - `fleck::waveobjio`: Ingests 3D Wavefront OBJ models.
  - `fresco::exprshard`: Parses infix symbolic algebraic expressions.
