# Trellis Rust Formatting Guide

`rustfmt.toml` defines the enforced mechanical style. This guide records the source-level conventions that are not fully expressed by `rustfmt`.

## File Layout

- Begin implementation files with a filename banner, for example:
  ```rust
  // arr.rs ---------------------------------------------------------------------------------------------------------
  ```
- Use separator lines to divide substantial top-level sections or major implementation groups:
  ```rust
  //-------------------------------------------------------------------------------------------------
  ```
- Surround a separator with one blank line when it appears within a file. Do not add a separator merely to frame an empty block.

- After the opening `use` block, add a short comment describing the file's contents and responsibility. In a file without imports, place it after the filename banner and any crate/module attributes or module documentation.
- Describe each record, non-record struct, and trait immediately above its declaration and attributes. Use `///` for new type descriptions. Explain what a record carries, what an operational struct owns or borrows, and what behavior a trait requires.
- Give non-access functions and methods descriptive comment headings explaining their operation. An existing descriptive comment or Rustdoc summary can serve as the heading. Simple getters and setters do not need individual headings. Keep headings with their function's attributes and use blank lines between definitions.

- End each file with a separator line
  ```rust
  //-------------------------------------------------------------------------------------------------
  ```

- There should be an empty line between 2 functions or struct or trait defintion


## Whitespace, Indentation & Line Endings:
- 4 spaces, Unix (LF). No literal tabs.  and use UTF-8 encoding.
- all open paranthesis must be followed by space unless they enclose nothing.
- Spaces up to next tab stop (col % 4 == 0) after fn, let, and use keywords. the number of space must atleast else fill spaces upto next tabstob.

##  Braces
- uses next-line braces for definitions and control flow.
- For multi-line imports, keep the outer `{` on the `use` line:
  ```rust
  use crate::flux::{
      FieldExp, FieldImp, IFluxExportSource, IFluxImportSource,
  };
  ```

## Alignment
- Align related struct fields and multi-line initializers .
- Align all variable and type-declaration and their definition, ( structs, local variables, constructions) to tabstop that follow 3 spaces.
- **In-line Comments**: All trailing/in-line comments (comments sharing a line with code, excluding full-line comments and separator lines) must be formatted to begin at column 72 onwards.
- **Type Alignment**: All type definitions for struct data members must be vertically aligned into consistent columns across field declarations.
- **Initialization Alignment**: The RHS (right-hand side) in struct field initializations must also be vertically column-aligned.
