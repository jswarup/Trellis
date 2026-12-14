// aiger.rs ---------------------------------------------------------------------------------------------------
use crate::metron::{ Lit, SatLimits, SatProblem };
use crate::rube::layout::Layout;
use crate::rube::module::{KernelKind, KernelOp};
use crate::rube::port::{ModuleId, PortId};
use crate::silo::{Buff, IArr, Stash, USeg};

// AND-inverter graph construction, AIGER import/export, and SAT equivalence adapters.

//-------------------------------------------------------------------------------------------------

/// Represents a 2-input AND gate in an AND-Inverter Graph: `lhs = rhs0 & rhs1`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct AigGate
{
    _Lhs:  u32,
    _Rhs0: u32,
    _Rhs1: u32,
}

impl AigGate
{
    // Construct AigGate
    pub const fn New(lhs: u32, rhs0: u32, rhs1: u32) -> Self
    {
        Self { _Lhs:  lhs,
               _Rhs0: rhs0,
               _Rhs1: rhs1, }
    }

    #[inline]
    pub const fn Lhs(&self) -> u32 { self._Lhs }
    #[inline]
    pub const fn Rhs0(&self) -> u32 { self._Rhs0 }
    #[inline]
    pub const fn Rhs1(&self) -> u32 { self._Rhs1 }
}

//-------------------------------------------------------------------------------------------------

/// Represents a sequential latch in AIGER with next-state literal and reset value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AigLatch
{
    _Lit:   u32,
    _Next:  u32,
    _Reset: u32,
    _Name:  String,
}

impl AigLatch
{
    // Construct AigLatch
    pub fn New(lit: u32, next: u32, reset: u32, name: String) -> Self
    {
        Self { _Lit:   lit,
               _Next:  next,
               _Reset: reset,
               _Name:  name, }
    }

    #[inline]
    pub const fn Lit(&self) -> u32 { self._Lit }
    #[inline]
    pub const fn Next(&self) -> u32 { self._Next }
    #[inline]
    pub const fn Reset(&self) -> u32 { self._Reset }
    #[inline]
    pub fn Name(&self) -> &str { &self._Name }
}

//-------------------------------------------------------------------------------------------------

/// Symbol table entry mapping an index to a descriptive signal name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AigSymbol
{
    _Kind:  char,
    _Index: u32,
    _Name:  String,
}

impl AigSymbol
{
    // Construct AigSymbol
    pub fn New(kind: char, index: u32, name: String) -> Self
    {
        Self { _Kind:  kind,
               _Index: index,
               _Name:  name, }
    }

    #[inline]
    pub const fn Kind(&self) -> char { self._Kind }
    #[inline]
    pub const fn Index(&self) -> u32 { self._Index }
    #[inline]
    pub fn Name(&self) -> &str { &self._Name }
}

//-------------------------------------------------------------------------------------------------

/// Complete AND-Inverter Graph (AIG) formal model.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Aig
{
    _MaxVar:   u32,
    _Inputs:   Buff<u32>,
    _Latches:  Buff<AigLatch>,
    _Outputs:  Buff<u32>,
    _Ands:     Buff<AigGate>,
    _Symbols:  Buff<AigSymbol>,
    _Comments: Buff<String>,
}

impl Aig
{
    // Construct Aig
    pub fn New(maxVar: u32, inputs: Buff<u32>, latches: Buff<AigLatch>, outputs: Buff<u32>,
               ands: Buff<AigGate>, symbols: Buff<AigSymbol>, comments: Buff<String>)
               -> Self
    {
        Self { _MaxVar:   maxVar,
               _Inputs:   inputs,
               _Latches:  latches,
               _Outputs:  outputs,
               _Ands:     ands,
               _Symbols:  symbols,
               _Comments: comments, }
    }

    #[inline]
    pub const fn MaxVar(&self) -> u32 { self._MaxVar }
    #[inline]
    pub const fn InputCount(&self) -> u32 { self._Inputs.Size() }
    #[inline]
    pub const fn LatchCount(&self) -> u32 { self._Latches.Size() }
    #[inline]
    pub const fn OutputCount(&self) -> u32 { self._Outputs.Size() }
    #[inline]
    pub const fn AndCount(&self) -> u32 { self._Ands.Size() }

    #[inline]
    pub fn Inputs(&self) -> &Buff<u32> { &self._Inputs }
    #[inline]
    pub fn Latches(&self) -> &Buff<AigLatch> { &self._Latches }
    #[inline]
    pub fn Outputs(&self) -> &Buff<u32> { &self._Outputs }
    #[inline]
    pub fn Ands(&self) -> &Buff<AigGate> { &self._Ands }
    #[inline]
    pub fn Symbols(&self) -> &Buff<AigSymbol> { &self._Symbols }
    #[inline]
    pub fn Comments(&self) -> &Buff<String> { &self._Comments }
}

//-------------------------------------------------------------------------------------------------

/// Programmatic builder for creating normalized AND-Inverter Graphs with constant folding.
pub struct AigBuilder
{
    _MaxVar:   u32,
    _Inputs:   Stash<u32>,
    _Latches:  Stash<AigLatch>,
    _Outputs:  Stash<u32>,
    _Ands:     Stash<AigGate>,
    _Symbols:  Stash<AigSymbol>,
    _Comments: Stash<String>,
}

impl Default for AigBuilder
{
    // Construct the default AigBuilder
    fn default() -> Self { Self::New() }
}

impl AigBuilder
{
    // Construct AigBuilder
    pub fn New() -> Self
    {
        Self { _MaxVar:   0,
               _Inputs:   Stash::New(),
               _Latches:  Stash::New(),
               _Outputs:  Stash::New(),
               _Ands:     Stash::New(),
               _Symbols:  Stash::New(),
               _Comments: Stash::New(), }
    }

    // Add input
    pub fn AddInput(&mut self, name: &str) -> u32
    {
        self._MaxVar += 1;
        let lit = self._MaxVar * 2;
        let idx = self._Inputs.Size();
        self._Inputs.Push(lit);
        if !name.is_empty() {
            self._Symbols
                .Push(AigSymbol::New('i', idx, name.to_string()));
        }
        lit
    }

    // Add latch
    pub fn AddLatch(&mut self, name: &str, nextLit: u32, reset: u32) -> u32
    {
        self._MaxVar += 1;
        let lit = self._MaxVar * 2;
        let idx = self._Latches.Size();
        self._Latches
            .Push(AigLatch::New(lit, nextLit, reset, name.to_string()));
        if !name.is_empty() {
            self._Symbols
                .Push(AigSymbol::New('l', idx, name.to_string()));
        }
        lit
    }

    // Add output
    pub fn AddOutput(&mut self, lit: u32, name: &str)
    {
        let idx = self._Outputs.Size();
        self._Outputs.Push(lit);
        if !name.is_empty() {
            self._Symbols
                .Push(AigSymbol::New('o', idx, name.to_string()));
        }
    }

    // Add and
    pub fn AddAnd(&mut self, lit1: u32, lit2: u32) -> u32
    {
        if lit1 == 0 || lit2 == 0 {
            return 0;
        }
        if lit1 == 1 {
            return lit2;
        }
        if lit2 == 1 {
            return lit1;
        }
        if lit1 == lit2 {
            return lit1;
        }
        if lit1 == (lit2 ^ 1) {
            return 0;
        }
        let (rhs0, rhs1) = if lit1 >= lit2 {
            (lit1, lit2)
        } else {
            (lit2, lit1)
        };
        let mut existing = 0;
        self._Ands.Arr().Traverse(|gate| {
                            if gate.Rhs0() == rhs0 && gate.Rhs1() == rhs1 {
                                existing = gate.Lhs();
                            }
                        });
        if existing != 0 {
            return existing;
        }
        self._MaxVar += 1;
        let lhs = self._MaxVar * 2;
        self._Ands.Push(AigGate::New(lhs, rhs0, rhs1));
        lhs
    }

    // Add not
    #[inline]
    pub fn AddNot(&mut self, lit: u32) -> u32 { lit ^ 1 }

    // Add nand
    #[inline]
    pub fn AddNand(&mut self, lit1: u32, lit2: u32) -> u32
    {
        let a = self.AddAnd(lit1, lit2);
        self.AddNot(a)
    }

    // Add or
    pub fn AddOr(&mut self, lit1: u32, lit2: u32) -> u32
    {
        let not1 = self.AddNot(lit1);
        let not2 = self.AddNot(lit2);
        let nand = self.AddAnd(not1, not2);
        self.AddNot(nand)
    }

    // Add nor
    #[inline]
    pub fn AddNor(&mut self, lit1: u32, lit2: u32) -> u32
    {
        let orLit = self.AddOr(lit1, lit2);
        self.AddNot(orLit)
    }

    // Add xor
    pub fn AddXor(&mut self, lit1: u32, lit2: u32) -> u32
    {
        let orTerm = self.AddOr(lit1, lit2);
        let nandTerm = self.AddNand(lit1, lit2);
        self.AddAnd(orTerm, nandTerm)
    }

    // Add xnor
    #[inline]
    pub fn AddXnor(&mut self, lit1: u32, lit2: u32) -> u32
    {
        let xorLit = self.AddXor(lit1, lit2);
        self.AddNot(xorLit)
    }

    // Add comment
    pub fn AddComment(&mut self, comment: &str) { self._Comments.Push(comment.to_string()); }

    // Build the completed value
    pub fn Build(self) -> Aig
    {
        Aig::New(self._MaxVar,
                 self._Inputs.IntoBuff(),
                 self._Latches.IntoBuff(),
                 self._Outputs.IntoBuff(),
                 self._Ands.IntoBuff(),
                 self._Symbols.IntoBuff(),
                 self._Comments.IntoBuff())
    }
}

//-------------------------------------------------------------------------------------------------

// Encode leb128
fn EncodeLeb128(mut val: u32, out: &mut Stash<u8>)
{
    while (val & !0x7F) != 0 {
        out.Push(((val & 0x7F) | 0x80) as u8);
        val >>= 7;
    }
    out.Push((val & 0x7F) as u8);
}

//-------------------------------------------------------------------------------------------------

// Decode leb128
fn DecodeLeb128(bytes: &[u8], pos: &mut usize) -> Result<u32, String>
{
    let mut result: u32 = 0;
    let mut shift: u32 = 0;
    while *pos < bytes.len() {
        let byte = bytes[*pos];
        *pos += 1;
        result |= ((byte & 0x7F) as u32) << shift;
        if (byte & 0x80) == 0 {
            return Ok(result);
        }
        shift += 7;
        if shift > 35 {
            return Err("LEB128 integer overflow".to_string());
        }
    }
    Err("Unexpected EOF in LEB128 sequence".to_string())
}

//-------------------------------------------------------------------------------------------------

// Parse header
fn ParseHeader(line: &str) -> Result<(u32, u32, u32, u32, u32), String>
{
    let parts: Vec<&str> = line.split_whitespace().collect();
    if parts.len() < 6 || parts[0] != "aag" {
        return Err("Invalid AIGER header (expected 'aag M I L O A')".to_string());
    }
    let m = parts[1].parse().map_err(|e| format!("{}", e))?;
    let i = parts[2].parse().map_err(|e| format!("{}", e))?;
    let l = parts[3].parse().map_err(|e| format!("{}", e))?;
    let o = parts[4].parse().map_err(|e| format!("{}", e))?;
    let a = parts[5].parse().map_err(|e| format!("{}", e))?;
    Ok((m, i, l, o, a))
}

//-------------------------------------------------------------------------------------------------

// Parse latches
fn ParseLatches<'a, I>(lines: &mut I, count: u32) -> Result<Stash<AigLatch>, String>
    where I: Iterator<Item = &'a str>
{
    let mut latches = Stash::New();
    let mut err = None;
    USeg::FromLen(count).Span(|_| {
                            let lineOpt = lines.next();
                            if lineOpt.is_none() {
                                err = Some("Missing latch specification".to_string());
                                return false;
                            }
                            let line = lineOpt.unwrap();
                            let parts: Vec<&str> = line.split_whitespace().collect();
                            if parts.len() < 2 {
                                err = Some("Malformed latch line".to_string());
                                return false;
                            }
                            let litRes = parts[0].parse::<u32>();
                            let nextRes = parts[1].parse::<u32>();
                            if litRes.is_err() || nextRes.is_err() {
                                err = Some("Malformed latch numbers".to_string());
                                return false;
                            }
                            let reset = if parts.len() > 2 {
                                parts[2].parse::<u32>().unwrap_or(0)
                            } else {
                                0
                            };
                            latches.Push(AigLatch::New(litRes.unwrap(),
                                                       nextRes.unwrap(),
                                                       reset,
                                                       String::new()));
                            true
                        });
    if let Some(e) = err {
        return Err(e);
    }
    Ok(latches)
}

//-------------------------------------------------------------------------------------------------

// Parse ands
fn ParseAnds<'a, I>(lines: &mut I, count: u32) -> Result<Stash<AigGate>, String>
    where I: Iterator<Item = &'a str>
{
    let mut ands = Stash::New();
    let mut err = None;
    USeg::FromLen(count).Span(|_| {
                            let lineOpt = lines.next();
                            if lineOpt.is_none() {
                                err = Some("Missing AND gate specification".to_string());
                                return false;
                            }
                            let line = lineOpt.unwrap();
                            let parts: Vec<&str> = line.split_whitespace().collect();
                            if parts.len() < 3 {
                                err = Some("Malformed AND gate line".to_string());
                                return false;
                            }
                            let lhsRes = parts[0].parse::<u32>();
                            let rhs0Res = parts[1].parse::<u32>();
                            let rhs1Res = parts[2].parse::<u32>();
                            if lhsRes.is_err() || rhs0Res.is_err() || rhs1Res.is_err() {
                                err = Some("Malformed AND gate literals".to_string());
                                return false;
                            }
                            ands.Push(AigGate::New(lhsRes.unwrap(),
                                                   rhs0Res.unwrap(),
                                                   rhs1Res.unwrap()));
                            true
                        });
    if let Some(e) = err {
        return Err(e);
    }
    Ok(ands)
}

//-------------------------------------------------------------------------------------------------

// Parse symbols and comments
fn ParseSymbolsAndComments(lineVec: &[&str]) -> (Stash<AigSymbol>, Stash<String>)
{
    let mut symbols = Stash::New();
    let mut comments = Stash::New();
    let mut inComments = false;

    USeg::FromLen(lineVec.len() as u32).Traverse(|i| {
                                           let line = lineVec[i as usize];
                                           let trimmed = line.trim();
                                           if inComments {
                                               comments.Push(trimmed.to_string());
                                               return;
                                           }
                                           if trimmed == "c" {
                                               inComments = true;
                                               return;
                                           }
                                           if let Some(c) = trimmed.chars().next()
                                              && (c == 'i' || c == 'l' || c == 'o')
                                           {
                                               let rest = &trimmed[1..];
                                               if let Some((idxStr, name)) = rest.split_once(' ')
                                                  && let Ok(idx) = idxStr.parse::<u32>()
                                               {
                                                   symbols.Push(AigSymbol::New(c,
                                                                               idx,
                                                                               name.to_string()));
                                               }
                                           }
                                       });
    (symbols, comments)
}

//-------------------------------------------------------------------------------------------------

// Parse line until newline
fn ParseLineUntilNewline(bytes: &[u8], pos: &mut usize) -> Result<String, String>
{
    let start = *pos;
    while *pos < bytes.len() && bytes[*pos] != b'\n' {
        *pos += 1;
    }
    if *pos >= bytes.len() && start == *pos {
        return Err("Unexpected EOF reading line".to_string());
    }
    let s = std::str::from_utf8(&bytes[start..*pos]).map_err(|e| format!("{}", e))?
                                                    .trim_end_matches('\r')
                                                    .to_string();
    if *pos < bytes.len() && bytes[*pos] == b'\n' {
        *pos += 1;
    }
    Ok(s)
}

//-------------------------------------------------------------------------------------------------

impl Aig
{
    /// Serializes the AIG to ASCII `.aag` format.
    pub fn ToAscii(&self) -> String
    {
        let mut out = String::new();
        out.push_str(&format!("aag {} {} {} {} {}\n",
                              self._MaxVar,
                              self.InputCount(),
                              self.LatchCount(),
                              self.OutputCount(),
                              self.AndCount()));
        self._Inputs.Arr().Traverse(|&lit| {
                              out.push_str(&format!("{}\n", lit));
                          });
        self._Latches.Arr().Traverse(|latch| {
                               if latch.Reset() != 0 {
                                   out.push_str(&format!("{} {} {}\n",
                                                         latch.Lit(),
                                                         latch.Next(),
                                                         latch.Reset()));
                               } else {
                                   out.push_str(&format!("{} {}\n", latch.Lit(), latch.Next()));
                               }
                           });
        self._Outputs.Arr().Traverse(|&lit| {
                               out.push_str(&format!("{}\n", lit));
                           });
        self._Ands.Arr().Traverse(|gate| {
                            out.push_str(&format!("{} {} {}\n",
                                                  gate.Lhs(),
                                                  gate.Rhs0(),
                                                  gate.Rhs1()));
                        });
        self._Symbols.Arr().Traverse(|sym| {
                               out.push_str(&format!("{}{} {}\n",
                                                     sym.Kind(),
                                                     sym.Index(),
                                                     sym.Name()));
                           });
        if self._Comments.Size() > 0 {
            out.push_str("c\n");
            self._Comments.Arr().Traverse(|c| {
                                    out.push_str(&format!("{}\n", c));
                                });
        }
        out
    }

    /// Serializes the AIG to binary `.aig` format.
    pub fn ToBinary(&self) -> Buff<u8>
    {
        let mut bytes = Stash::New();
        let header = format!("aig {} {} {} {} {}\n",
                             self._MaxVar,
                             self.InputCount(),
                             self.LatchCount(),
                             self.OutputCount(),
                             self.AndCount());
        let hdrBytes = header.as_bytes();
        USeg::FromLen(hdrBytes.len() as u32).Traverse(|i| bytes.Push(hdrBytes[i as usize]));

        self._Latches.Arr().Traverse(|latch| {
                               let line = if latch.Reset() != 0 {
                                   format!("{} {}\n", latch.Next(), latch.Reset())
                               } else {
                                   format!("{}\n", latch.Next())
                               };
                               let b = line.as_bytes();
                               USeg::FromLen(b.len() as u32).Traverse(|i| {
                                                                bytes.Push(b[i as usize])
                                                            });
                           });
        self._Outputs.Arr().Traverse(|&lit| {
                               let line = format!("{}\n", lit);
                               let b = line.as_bytes();
                               USeg::FromLen(b.len() as u32).Traverse(|i| {
                                                                bytes.Push(b[i as usize])
                                                            });
                           });
        self._Ands.Arr().Traverse(|gate| {
                            let delta0 = gate.Lhs() - gate.Rhs0();
                            let delta1 = gate.Rhs0() - gate.Rhs1();
                            EncodeLeb128(delta0, &mut bytes);
                            EncodeLeb128(delta1, &mut bytes);
                        });
        self._Symbols.Arr().Traverse(|sym| {
                               let line = format!("{}{} {}\n", sym.Kind(), sym.Index(), sym.Name());
                               let b = line.as_bytes();
                               USeg::FromLen(b.len() as u32).Traverse(|i| {
                                                                bytes.Push(b[i as usize])
                                                            });
                           });
        if self._Comments.Size() > 0 {
            bytes.Push(b'c');
            bytes.Push(b'\n');
            self._Comments.Arr().Traverse(|c| {
                                    let line = format!("{}\n", c);
                                    let b = line.as_bytes();
                                    USeg::FromLen(b.len() as u32).Traverse(|i| {
                                                                     bytes.Push(b[i as usize])
                                                                 });
                                });
        }
        bytes.IntoBuff()
    }

    /// Parses an ASCII `.aag` formatted string into an AIG structure.
    pub fn FromAscii(input: &str) -> Result<Self, String>
    {
        let allLines: Vec<&str> = input.lines().filter(|l| !l.trim().is_empty()).collect();
        if allLines.is_empty() {
            return Err("Empty AIGER input".to_string());
        }
        let (maxVar, numInputs, numLatches, numOutputs, numAnds) = ParseHeader(allLines[0])?;

        let mut lineIdx = 1usize;
        let mut inputs = Stash::New();
        let mut err = None;

        USeg::FromLen(numInputs).Span(|_| {
                                    if lineIdx >= allLines.len() {
                                        err = Some("Missing input literal".to_string());
                                        return false;
                                    }
                                    let line = allLines[lineIdx];
                                    lineIdx += 1;
                                    match line.trim().parse::<u32>() {
                                        Ok(lit) => {
                                            inputs.Push(lit);
                                            true
                                        }
                                        Err(e) => {
                                            err = Some(format!("{}", e));
                                            false
                                        }
                                    }
                                });
        if let Some(e) = err {
            return Err(e);
        }

        let mut remIter = allLines[lineIdx..].iter().copied();
        let latches = ParseLatches(&mut remIter, numLatches)?;
        lineIdx += numLatches as usize;

        let mut outputs = Stash::New();
        USeg::FromLen(numOutputs).Span(|_| {
                                     if lineIdx >= allLines.len() {
                                         err = Some("Missing output literal".to_string());
                                         return false;
                                     }
                                     let line = allLines[lineIdx];
                                     lineIdx += 1;
                                     match line.trim().parse::<u32>() {
                                         Ok(lit) => {
                                             outputs.Push(lit);
                                             true
                                         }
                                         Err(e) => {
                                             err = Some(format!("{}", e));
                                             false
                                         }
                                     }
                                 });
        if let Some(e) = err {
            return Err(e);
        }

        let mut remIter2 = allLines[lineIdx..].iter().copied();
        let ands = ParseAnds(&mut remIter2, numAnds)?;
        lineIdx += numAnds as usize;

        let (symbols, comments) = if lineIdx < allLines.len() {
            ParseSymbolsAndComments(&allLines[lineIdx..])
        } else {
            (Stash::New(), Stash::New())
        };

        Ok(Aig::New(maxVar,
                    inputs.IntoBuff(),
                    latches.IntoBuff(),
                    outputs.IntoBuff(),
                    ands.IntoBuff(),
                    symbols.IntoBuff(),
                    comments.IntoBuff()))
    }

    /// Parses a binary `.aig` formatted byte slice into an AIG structure.
    pub fn FromBinary(bytes: &[u8]) -> Result<Self, String>
    {
        let mut pos = 0usize;
        let headerLine = ParseLineUntilNewline(bytes, &mut pos)?;
        let parts: Vec<&str> = headerLine.split_whitespace().collect();
        if parts.len() < 6 || parts[0] != "aig" {
            return Err("Invalid binary AIGER header (expected 'aig M I L O A')".to_string());
        }
        let maxVar: u32 = parts[1].parse().map_err(|e| format!("{}", e))?;
        let numInputs: u32 = parts[2].parse().map_err(|e| format!("{}", e))?;
        let numLatches: u32 = parts[3].parse().map_err(|e| format!("{}", e))?;
        let numOutputs: u32 = parts[4].parse().map_err(|e| format!("{}", e))?;
        let numAnds: u32 = parts[5].parse().map_err(|e| format!("{}", e))?;

        let mut inputs = Stash::New();
        USeg::FromLen(numInputs).Traverse(|idx| {
                                    inputs.Push((idx + 1) * 2);
                                });

        let mut latches = Stash::New();
        let mut err = None;
        USeg::FromLen(numLatches).Span(|idx| {
                                     let lit = 2 * (numInputs + idx + 1);
                                     let lineRes = ParseLineUntilNewline(bytes, &mut pos);
                                     if lineRes.is_err() {
                                         err = Some(lineRes.err().unwrap());
                                         return false;
                                     }
                                     let line = lineRes.unwrap();
                                     let lParts: Vec<&str> = line.split_whitespace().collect();
                                     if lParts.is_empty() {
                                         err = Some("Missing next literal in latch".to_string());
                                         return false;
                                     }
                                     let next = match lParts[0].parse::<u32>() {
                                         Ok(n) => n,
                                         Err(e) => {
                                             err = Some(format!("{}", e));
                                             return false;
                                         }
                                     };
                                     let reset = if lParts.len() > 1 {
                                         lParts[1].parse::<u32>().unwrap_or(0)
                                     } else {
                                         0
                                     };
                                     latches.Push(AigLatch::New(lit, next, reset, String::new()));
                                     true
                                 });
        if let Some(e) = err {
            return Err(e);
        }

        let mut outputs = Stash::New();
        USeg::FromLen(numOutputs).Span(|_| {
                                     let lineRes = ParseLineUntilNewline(bytes, &mut pos);
                                     if lineRes.is_err() {
                                         err = Some(lineRes.err().unwrap());
                                         return false;
                                     }
                                     let line = lineRes.unwrap();
                                     match line.trim().parse::<u32>() {
                                         Ok(lit) => {
                                             outputs.Push(lit);
                                             true
                                         }
                                         Err(e) => {
                                             err = Some(format!("{}", e));
                                             false
                                         }
                                     }
                                 });
        if let Some(e) = err {
            return Err(e);
        }

        let mut ands = Stash::New();
        USeg::FromLen(numAnds).Span(|idx| {
                                  let lhs = 2 * (numInputs + numLatches + 1 + idx);
                                  let delta0 = match DecodeLeb128(bytes, &mut pos) {
                                      Ok(d) => d,
                                      Err(e) => {
                                          err = Some(e);
                                          return false;
                                      }
                                  };
                                  let rhs0 = lhs - delta0;
                                  let delta1 = match DecodeLeb128(bytes, &mut pos) {
                                      Ok(d) => d,
                                      Err(e) => {
                                          err = Some(e);
                                          return false;
                                      }
                                  };
                                  let rhs1 = rhs0 - delta1;
                                  ands.Push(AigGate::New(lhs, rhs0, rhs1));
                                  true
                              });
        if let Some(e) = err {
            return Err(e);
        }

        let (symbols, comments) = if pos < bytes.len() {
            let remaining = std::str::from_utf8(&bytes[pos..]).unwrap_or("");
            let remLines: Vec<&str> = remaining.lines().collect();
            ParseSymbolsAndComments(&remLines)
        } else {
            (Stash::New(), Stash::New())
        };

        Ok(Aig::New(maxVar,
                    inputs.IntoBuff(),
                    latches.IntoBuff(),
                    outputs.IntoBuff(),
                    ands.IntoBuff(),
                    symbols.IntoBuff(),
                    comments.IntoBuff()))
    }

    /// Lowers a digital circuit from a `Layout` module hierarchy into an AIG.
    pub fn FromLayout(layout: &Layout, topMod: ModuleId) -> Result<Self, String>
    {
        let mut builder = AigBuilder::New();
        let topModule = layout.Module(topMod);
        let inCount = topModule.InPorts().Size();
        let mut portLits: Vec<(PortId, u32)> = Vec::new();

        USeg::FromLen(inCount).Traverse(|i| {
                                  let portId = layout.InPort(topMod, i);
                                  let portName = layout.LocalPortName(portId);
                                  let lit = builder.AddInput(portName);
                                  portLits.push((portId, lit));
                              });

        LowerModuleContents(layout, topMod, topMod, &mut builder, &mut portLits)?;

        let outCount = topModule.OutPorts().Size();
        USeg::FromLen(outCount).Span(|i| {
                                   let outPort = layout.OutPort(topMod, i);
                                   let outName = layout.LocalPortName(outPort);
                                   let drv = layout.DriverOf(outPort);
                                   let litRes = if drv.IsValid() {
                                       FindOrResolvePortLit(layout,
                                                            topMod,
                                                            drv,
                                                            &mut builder,
                                                            &mut portLits)
                                   } else {
                                       Ok(0)
                                   };
                                   match litRes {
                                       Ok(lit) => {
                                           builder.AddOutput(lit, outName);
                                           true
                                       }
                                       Err(e) => {
                                           eprintln!("Error resolving port: {}", e);
                                           false
                                       }
                                   }
                               });

        builder.AddComment(&format!("Lowered from Trellis Layout module '{}'",
                                    layout.LocalName(topMod)));
        Ok(builder.Build())
    }
}

//-------------------------------------------------------------------------------------------------

// Find or resolve port literal
fn FindOrResolvePortLit(layout: &Layout, topMod: ModuleId, port: PortId, builder: &mut AigBuilder,
                        portLits: &mut Vec<(PortId, u32)>)
                        -> Result<u32, String>
{
    let mut found = None;
    USeg::FromLen(portLits.len() as u32).Traverse(|i| {
                                            let (p, lit) = portLits[i as usize];
                                            if p == port {
                                                found = Some(lit);
                                            }
                                        });
    if let Some(lit) = found {
        return Ok(lit);
    }

    let owner = layout.Port(port).Owner();
    if owner == topMod {
        let drv = layout.DriverOf(port);
        if drv.IsValid() && drv != port {
            let lit = FindOrResolvePortLit(layout, topMod, drv, builder, portLits)?;
            portLits.push((port, lit));
            return Ok(lit);
        }
        return Ok(0);
    }
    let ownerMod = layout.Module(owner);
    if let KernelKind::Fast(op) = ownerMod.Kernel() {
        let lit = LowerFastKernel(layout, topMod, owner, *op, builder, portLits)?;
        portLits.push((port, lit));
        return Ok(lit);
    }
    let drv = layout.DriverOf(port);
    if drv.IsValid() && drv != port {
        let lit = FindOrResolvePortLit(layout, topMod, drv, builder, portLits)?;
        portLits.push((port, lit));
        return Ok(lit);
    }
    Ok(0)
}

//-------------------------------------------------------------------------------------------------

// Lower fast kernel
fn LowerFastKernel(layout: &Layout, topMod: ModuleId, gateMod: ModuleId, op: KernelOp,
                   builder: &mut AigBuilder, portLits: &mut Vec<(PortId, u32)>)
                   -> Result<u32, String>
{
    let in0Port = layout.InPort(gateMod, 0);
    let drv0 = layout.DriverOf(in0Port);
    let lit0 = if drv0.IsValid() {
        FindOrResolvePortLit(layout, topMod, drv0, builder, portLits)?
    } else {
        0
    };
    let lit1 = if op == KernelOp::Not {
        0
    } else {
        let in1Port = layout.InPort(gateMod, 1);
        let drv1 = layout.DriverOf(in1Port);
        if drv1.IsValid() {
            FindOrResolvePortLit(layout, topMod, drv1, builder, portLits)?
        } else {
            0
        }
    };
    let resultLit = match op {
        KernelOp::And => builder.AddAnd(lit0, lit1),
        KernelOp::Nand => builder.AddNand(lit0, lit1),
        KernelOp::Or => builder.AddOr(lit0, lit1),
        KernelOp::Nor => builder.AddNor(lit0, lit1),
        KernelOp::Xor => builder.AddXor(lit0, lit1),
        KernelOp::Xnor => builder.AddXnor(lit0, lit1),
        KernelOp::Not => builder.AddNot(lit0),
        _ => return Err(format!("Unsupported gate operation {:?} in AIGER lowering", op)),
    };
    Ok(resultLit)
}

//-------------------------------------------------------------------------------------------------

// Lower module contents
fn LowerModuleContents(layout: &Layout, topMod: ModuleId, parentMod: ModuleId,
                       builder: &mut AigBuilder, portLits: &mut Vec<(PortId, u32)>)
                       -> Result<(), String>
{
    let children = layout.Children(parentMod);
    let count = children.Size();
    USeg::FromLen(count).Span(|i| {
                            let childId = children[i];
                            let child = layout.Module(childId);
                            if let KernelKind::Fast(op) = child.Kernel() {
                                let outPort = layout.OutPort(childId, 0);
                                let mut exists = false;
                                USeg::FromLen(portLits.len() as u32).Traverse(|k| {
                                                                        if portLits[k as usize].0
                                                                           == outPort
                                                                        {
                                                                            exists = true;
                                                                        }
                                                                    });
                                if !exists {
                                    match LowerFastKernel(layout, topMod, childId, *op, builder,
                                                          portLits)
                                    {
                                        Ok(lit) => {
                                            portLits.push((outPort, lit));
                                        }
                                        Err(e) => {
                                            eprintln!("Error lowering fast kernel: {}", e);
                                            return false;
                                        }
                                    }
                                }
                            } else {
                                if let Err(e) =
                                    LowerModuleContents(layout, topMod, childId, builder, portLits)
                                {
                                    eprintln!("Error lowering submodule: {}", e);
                                    return false;
                                }
                                let childOutCount = child.OutPorts().Size();
                                USeg::FromLen(childOutCount).Traverse(|o| {
                                                                let outPort =
                                                                    layout.OutPort(childId, o);
                                                                let drv = layout.DriverOf(outPort);
                                                                if drv.IsValid()
                    && let Ok( lit) = FindOrResolvePortLit( layout, topMod, drv, builder, portLits)
                {
                    portLits.push( ( outPort, lit));
                }
                                                            });
                            }
                            true
                        });
    Ok(())
}

//-------------------------------------------------------------------------------------------------

/// Parses an AIGER model from an ASCII or binary string slice.
pub fn ParseAiger(input: &str) -> Result<Aig, String>
{
    if input.starts_with("aig ") {
        Aig::FromBinary(input.as_bytes())
    } else {
        Aig::FromAscii(input)
    }
}

/// Parses an AIGER model from a raw byte slice (supporting both binary and ASCII).
pub fn ParseAigerBinary(bytes: &[u8]) -> Result<Aig, String>
{
    if bytes.starts_with(b"aig ") {
        Aig::FromBinary(bytes)
    } else if bytes.starts_with(b"aag ") {
        let s = std::str::from_utf8(bytes).map_err(|e| format!("{}", e))?;
        Aig::FromAscii(s)
    } else {
        Err("Unrecognized AIGER format header (expected 'aig' or 'aag')".to_string())
    }
}

//-------------------------------------------------------------------------------------------------

// Check request
fn  CheckRequest( limits: &SatLimits< '_>) -> Result< (), String>
{
    if let Some( reason) = limits.CheckInterrupt()
    {
        return Err( format!( "Equivalence request interrupted: {reason:?}"));
    }
    return Ok( ());
}

/// Assign slots by declaration order. Storage depends on definitions, never on a sparse header.
fn  CombinationalAig( source: &Aig, limits: &SatLimits< '_>) -> Result< Aig, String>
{
    CheckRequest( limits)?;
    if source.LatchCount() != 0
    {
        return Err( "AIG latches are outside the combinational SAT contract".into());
    }
    let     inputs = source.InputCount();
    let     count = inputs.checked_add( source.Ands().Size())
        .filter( |&n| n <= u32::MAX >> 1).ok_or( "AIG definition count overflow")?;
    let     mut slots = Buff::FromDispenser( count, |i| {
        let     lit = if i < inputs { source.Inputs()[i] } else { source.Ands()[i - inputs].Lhs() };
        ( lit, i + 1)
    });
    slots.MutArr().QSort( |a, b| a.0 < b.0);
    let     mut i = 0;
    while i < count
    {
        let     lit = slots[i].0;
        if lit == 0 || lit & 1 != 0 || lit >> 1 > source.MaxVar()
            || ( i > 0 && slots[i - 1].0 == lit)
        {
            return Err( format!( "Invalid or duplicate AIG definition {lit}"));
        }
        i += 1;
    }

    let     resolve = |lit: u32, available: u32| -> Result< u32, String> {
        if lit < 2
        {
            return Ok( lit);
        }
        let     key = lit & !1;
        if let Ok( idx) = USeg::FromLen( count).BinarySearch( |k| slots[k].0.cmp( &key))
            && slots[idx].1 <= available
        {
            return Ok( ( slots[idx].1 << 1) | ( lit & 1));
        }
        return Err( format!( "Undefined or forward AIG reference {lit}"));
    };

    let     mut gates = Stash::WithCapacity( source.Ands().Size());
    while gates.Size() < source.Ands().Size()
    {
        CheckRequest( limits)?;
        let     gate = source.Ands()[gates.Size()];
        let     available = inputs + gates.Size();
        gates.Push( AigGate::New( ( available + 1) << 1,
            resolve( gate.Rhs0(), available)?, resolve( gate.Rhs1(), available)?));
    }
    let     mut outputs = Stash::WithCapacity( source.OutputCount());
    while outputs.Size() < source.OutputCount()
    {
        CheckRequest( limits)?;
        outputs.Push( resolve( source.Outputs()[outputs.Size()], count)?);
    }
    return Ok( Aig::New( count, Buff::FromDispenser( inputs, |j| ( j + 1) << 1),
        Buff::New(), outputs.IntoBuff(), gates.IntoBuff(), Buff::New(), Buff::New()));
}

// Append circuit
fn  AppendCircuit( aig: &Aig, builder: &mut AigBuilder, limits: &SatLimits< '_>)
    -> Result< Buff< u32>, String>
{
    let     mut wires = Buff::FromDispenser( aig.MaxVar() + 1, |i| i << 1);
    let     mut i = 0;
    while i < aig.Ands().Size()
    {
        CheckRequest( limits)?;
        let     gate = aig.Ands()[i];
        let     read = |lit: u32| wires[lit >> 1] ^ ( lit & 1);
        wires[gate.Lhs() >> 1] = builder.AddAnd( read( gate.Rhs0()), read( gate.Rhs1()));
        i += 1;
    }
    return Ok( Buff::FromDispenser( aig.OutputCount(), |j| {
        let     lit = aig.Outputs()[j];
        wires[lit >> 1] ^ ( lit & 1)
    }));
}

/// Build a comparison circuit from two validated, independently numbered originals.
fn  BuildMiter( a: &Aig, b: &Aig, names: &Aig, limits: &SatLimits< '_>) -> Result< Aig, String>
{
    if a.InputCount() != b.InputCount() || a.OutputCount() != b.OutputCount()
    {
        return Err( "Miter input or output count mismatch".into());
    }
    let     upper = u64::from( a.MaxVar()) + u64::from( b.Ands().Size()) + 4 * u64::from( a.OutputCount());
    if upper > u64::from( u32::MAX >> 1)
    {
        return Err( "Miter variable count overflow".into());
    }
    let     mut builder = AigBuilder::New();
    let     mut symbols = Buff::FromDispenser( a.InputCount(), |_| u32::MAX);
    USeg::FromLen( names.Symbols().Size()).Traverse( |i| {
        let     symbol = &names.Symbols()[i];
        if symbol.Kind() == 'i' && symbol.Index() < symbols.Size()
        {
            symbols[symbol.Index()] = i;
        }
    });
    USeg::FromLen( a.InputCount()).Traverse( |i| {
        let     idx = symbols[i];
        builder.AddInput( if idx == u32::MAX { "" } else { names.Symbols()[idx].Name() });
    });
    let     left = AppendCircuit( a, &mut builder, limits)?;
    let     right = AppendCircuit( b, &mut builder, limits)?;
    let     mut output = 0;
    let     mut i = 0;
    while i < a.OutputCount()
    {
        CheckRequest( limits)?;
        let     diff = builder.AddXor( left[i], right[i]);
        output = builder.AddOr( output, diff);
        i += 1;
    }
    builder.AddOutput( output, "miter_out");
    builder.AddComment( "Equivalence checking miter");
    return Ok( builder.Build());
}

// Create miter
pub fn  CreateMiter( aig1: &Aig, aig2: &Aig) -> Result< Aig, String>
{
    let     limits = SatLimits::default();
    let     a = CombinationalAig( aig1, &limits)?;
    let     b = CombinationalAig( aig2, &limits)?;
    return BuildMiter( &a, &b, aig1, &limits);
}

//-------------------------------------------------------------------------------------------------

/// Result of Combinational Equivalence Checking (CEC).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CecResult
{
    /// Both circuits compute identical Boolean functions across all inputs.
    Equivalent,
    /// Circuits differ: contains the input vector (one bool per primary input) triggering discrepancy.
    Counterexample(Buff<bool>),
}

//-------------------------------------------------------------------------------------------------

/// Evaluates an AIG model on a specific input assignment.
/// Returns the Boolean values of all primary outputs.
pub fn EvaluateAig(aig: &Aig, inputValues: &[bool]) -> Buff<bool>
{
    let maxVar = aig.MaxVar() as usize;
    let mut values = vec![false; maxVar + 1];
    values[0] = false;

    let inCount = aig.InputCount() as usize;
    let given = inputValues.len().min(inCount);
    let inputs = aig.Inputs();
    USeg::FromLen(given as u32).Traverse(|i| {
                                   let varIdx = (inputs[i] >> 1) as usize;
                                   if varIdx < values.len() {
                                       values[varIdx] = inputValues[i as usize];
                                   }
                               });

    let evalLit = |lit: u32, vals: &[bool]| -> bool {
        let v = (lit / 2) as usize;
        let inv = (lit & 1) != 0;
        let val = if v < vals.len() { vals[v] } else { false };
        if inv { !val } else { val }
    };

    aig.Ands().Traverse(|gate| {
                  let v = (gate.Lhs() / 2) as usize;
                  let b0 = evalLit(gate.Rhs0(), &values);
                  let b1 = evalLit(gate.Rhs1(), &values);
                  if v < values.len() {
                      values[v] = b0 && b1;
                  }
              });

    let mut outBuff = Stash::WithCapacity(aig.OutputCount());
    aig.Outputs().Traverse(|&outLit| {
                     outBuff.Push(evalLit(outLit, &values));
                 });
    outBuff.IntoBuff()
}

//-------------------------------------------------------------------------------------------------

/// Simulates the AIG using 64-bit parallel words for high-throughput random testing.
fn EvaluateAig64(aig: &Aig, inputWords: &[u64]) -> u64
{
    let maxVar = aig.MaxVar() as usize;
    let mut values = vec![0u64; maxVar + 1];
    values[0] = 0;

    let inCount = aig.InputCount() as usize;
    let given = inputWords.len().min(inCount);
    let inputs = aig.Inputs();
    USeg::FromLen(given as u32).Traverse(|i| {
                                   let varIdx = (inputs[i] >> 1) as usize;
                                   if varIdx < values.len() {
                                       values[varIdx] = inputWords[i as usize];
                                   }
                               });

    let evalLit = |lit: u32, vals: &[u64]| -> u64 {
        let v = (lit / 2) as usize;
        let inv = (lit & 1) != 0;
        let w = if v < vals.len() { vals[v] } else { 0 };
        if inv { !w } else { w }
    };

    aig.Ands().Traverse(|gate| {
                  let v = (gate.Lhs() / 2) as usize;
                  let w0 = evalLit(gate.Rhs0(), &values);
                  let w1 = evalLit(gate.Rhs1(), &values);
                  if v < values.len() {
                      values[v] = w0 & w1;
                  }
              });

    if aig.OutputCount() == 0 {
        0
    } else {
        evalLit(aig.Outputs()[0], &values)
    }
}

//-------------------------------------------------------------------------------------------------

/// Fast PRNG for generating random simulation patterns.
fn LcgNext(state: &mut u64) -> u64
{
    *state = state.wrapping_mul(6364136223846793005)
                  .wrapping_add(1442695040888963407);
    *state
}

//-------------------------------------------------------------------------------------------------

/// Prepared combinational AIG SAT instance and declared input variable mapping.
pub struct AigSatProblem
{
    _Problem:   crate::metron::SatProblem,
    _InputVars: Buff<crate::metron::SatVar>,
}

impl AigSatProblem
{
    pub fn Problem(&self) -> &crate::metron::SatProblem { return &self._Problem; }

    // Try to decode inputs
    pub fn  TryDecodeInputs( &self, model: crate::silo::Arr< '_, bool>) -> Result< Buff< bool>, String>
    {
        if model.Size() != self._Problem.VarCount()
        {
            return Err( "AIG model length does not match the prepared problem".into());
        }
        return Ok( Buff::FromDispenser( self._InputVars.Size(), |i| model[self._InputVars[i].Index()]));
    }

    /// For a model returned by this problem. Use TryDecodeInputs for external data.
    pub fn  DecodeInputs( &self, model: crate::silo::Arr< '_, bool>) -> Buff< bool>
    {
        return self.TryDecodeInputs( model).expect( "Mismatched AIG model");
    }
}

/// Maps AIG literals and gates into SAT variables and clauses.
pub struct AigSatAdapter;

impl AigSatAdapter
{
    // Prepare output
    pub fn  PrepareOutput( aig: &Aig, outputIdx: u32) -> Result< AigSatProblem, String>
    {
        let     limits = SatLimits::default();
        let     checked = CombinationalAig( aig, &limits)?;
        return Self::Encode( &checked, outputIdx, &limits);
    }

    // Encode the supplied value
    fn  Encode( aig: &Aig, outputIdx: u32, limits: &SatLimits< '_>) -> Result< AigSatProblem, String>
    {
        if outputIdx >= aig.OutputCount()
        {
            return Err( format!( "Invalid AIG output index {outputIdx}"));
        }
        let     mut problem = SatProblem::WithVars( aig.MaxVar() + 1).map_err( |e| e.to_string())?;
        let     literal = |p: &SatProblem, wire: u32| {
            p.Var( wire >> 1).map( |v| Lit::FromVar( v, wire & 1 != 0)).map_err( |e| e.to_string())
        };
        problem.Assert( literal( &problem, 1)?).map_err( |e| e.to_string())?;
        let     mut i = 0;
        while i < aig.Ands().Size()
        {
            CheckRequest( limits)?;
            let     gate = aig.Ands()[i];
            let     z = literal( &problem, gate.Lhs())?;
            let     a = literal( &problem, gate.Rhs0())?;
            let     b = literal( &problem, gate.Rhs1())?;
            problem.EncodeAnd( z, a, b).map_err( |e| format!( "AIG gate {i}: {e}"))?;
            i += 1;
        }
        let     output = literal( &problem, aig.Outputs()[outputIdx])?;
        problem.Assert( output).map_err( |e| e.to_string())?;
        let     inputs = Buff::FromDispenser( aig.InputCount(), |j| {
            problem.Var( aig.Inputs()[j] >> 1).expect( "Validated input")
        });
        return Ok( AigSatProblem { _Problem: problem, _InputVars: inputs });
    }
}

//-------------------------------------------------------------------------------------------------

/// Checks whether two combinational AIG models are functionally equivalent.
///
/// Uses high-throughput 64-bit random simulation filtering for instant counterexample rejection,
/// followed by Metron SAT resolution for complete formal verification.
pub fn CheckEquivalence(aig1: &Aig, aig2: &Aig) -> Result<CecResult, String>
{
    return CheckEquivalenceWithLimits(aig1, aig2, &crate::metron::SatLimits::default());
}

/// Bounded combinational equivalence check using explicit `SatLimits` for formal search.
pub fn CheckEquivalenceWithLimits(aig1: &Aig, aig2: &Aig, limits: &crate::metron::SatLimits<'_>)
                                  -> Result<CecResult, String>
{
    return CheckPair( aig1, aig2, limits, &SatLimits::default());
}

/// Apply cancellation and deadline to preparation, simulation, search and witness replay.
pub fn  CheckEquivalenceRequest( a: &Aig, b: &Aig, limits: &SatLimits< '_>) -> Result< CecResult, String>
{
    return CheckPair( a, b, limits, limits);
}

// Check pair
fn  CheckPair( aig1: &Aig, aig2: &Aig, search: &SatLimits< '_>, request: &SatLimits< '_>)
    -> Result< CecResult, String>
{
    let     a = CombinationalAig( aig1, request)?;
    let     b = CombinationalAig( aig2, request)?;
    let     miter = BuildMiter( &a, &b, aig1, request)?;
    let     count = miter.InputCount();
    let     witness = |bits: Buff< bool>| -> Result< CecResult, String> {
        CheckRequest( request)?;
        let     left = EvaluateAig( &a, bits.Arr().into());
        let     right = EvaluateAig( &b, bits.Arr().into());
        CheckRequest( request)?;
        if bits.Size() != count || left == right
        {
            return Err( "Counterexample failed replay on the original circuits".into());
        }
        return Ok( CecResult::Counterexample( bits));
    };

    CheckRequest( request)?;
    if miter.Outputs()[0] == 0
    {
        return Ok( CecResult::Equivalent);
    }
    if miter.Outputs()[0] == 1
    {
        return witness( Buff::FromDispenser( count, |_| false));
    }

    let     mut rng = 0x123456789ABCDEF0u64;
    let     mut words = Buff::FromDispenser( count, |_| 0u64);
    let     mut wave = 0;
    while wave < 16
    {
        CheckRequest( request)?;
        USeg::FromLen( count).Traverse( |i| words[i] = LcgNext( &mut rng));
        let     out = EvaluateAig64( &miter, words.Arr().into());
        if out != 0
        {
            let     bit = out.trailing_zeros();
            return witness( Buff::FromDispenser( count, |i| ( words[i] >> bit) & 1 != 0));
        }
        wave += 1;
    }

    if count <= 16
    {
        let     mut pattern = 0u32;
        let     mut bits = Buff::FromDispenser( count, |_| false);
        while pattern < 1 << count
        {
            CheckRequest( request)?;
            USeg::FromLen( count).Traverse( |i| bits[i] = ( pattern >> i) & 1 != 0);
            if EvaluateAig( &miter, bits.Arr().into())[0]
            {
                return witness( bits);
            }
            pattern += 1;
        }
        CheckRequest( request)?;
        return Ok( CecResult::Equivalent);
    }

    // Step 3: Formal Tseitin CNF encoding + Metron SAT solver for general circuits
    let satProb = AigSatAdapter::Encode( &miter, 0, request)?;
    let mut ws = crate::metron::SatWorkspace::New();
    match ws.Solve( satProb.Problem(), search) {
        crate::metron::SatResult::Sat(model) => {
            return witness( satProb.TryDecodeInputs( model.Arr())?);
        }
        crate::metron::SatResult::Unsat => {
            return Ok(CecResult::Equivalent);
        }
        crate::metron::SatResult::Unknown { _Reason, .. } => {
            return Err(format!("Equivalence formal search interrupted: {:?}", _Reason));
        }
    }
}

//-------------------------------------------------------------------------------------------------
