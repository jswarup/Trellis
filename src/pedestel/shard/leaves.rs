//-- leaves.rs -------------------------------------------------------------------------------------------------------------------------
use crate::shard::{ Charset, IGrammar, Parser };
use crate::silo::{ Arr, IArr };

// Leaf grammar matches for literal strings and primitive input patterns.

//---------------------------------------------------------------------------------------------------------------------------------
//---------------------------------------------------------------------------------------------------------------------------------
//---------------------------------------------------------------------------------------------------------------------------------

impl< Ctx> IGrammar< Ctx> for &str {
    // Match the grammar against the current input position
    fn  Match( &self, parser: &mut Parser, ctx: &mut Ctx) -> bool
    {
        ( **self).Match( parser, ctx)
    }
}
impl< Ctx> IGrammar< Ctx> for &char {
    // Match the grammar against the current input position
    fn  Match( &self, parser: &mut Parser, ctx: &mut Ctx) -> bool
    {
        ( **self).Match( parser, ctx)
    }
}
impl< Ctx> IGrammar< Ctx> for &Charset {
    // Match the grammar against the current input position
    fn  Match( &self, parser: &mut Parser, ctx: &mut Ctx) -> bool
    {
        ( **self).Match( parser, ctx)
    }
}

//---------------------------------------------------------------------------------------------------------------------------------

impl< Ctx, F> IGrammar< Ctx> for F
where
    F: Fn( &mut Parser) -> bool,
{
    // Match the grammar against the current input position
    fn  Match( &self, parser: &mut Parser, _ctx: &mut Ctx) -> bool
    {
        self( parser)
    }
}

//---------------------------------------------------------------------------------------------------------------------------------

impl< Ctx> IGrammar< Ctx> for Charset {
    // Match the grammar against the current input position
    fn  Match( &self, parser: &mut Parser, _ctx: &mut Ctx) -> bool
    {
        let     mark = parser.CurrMark();
        if mark >= parser.InStream().Size() {
            return false;
        }
        let     curr = parser.GetAt( mark);
        if self.Get( curr) {
            parser.SetCurrMark( mark + 1);
            true
        } else {
            false
        }
    }
}

//---------------------------------------------------------------------------------------------------------------------------------

impl< Ctx> IGrammar< Ctx> for char {
    // Match the grammar against the current input position
    fn  Match( &self, parser: &mut Parser, _ctx: &mut Ctx) -> bool
    {
        let     mark = parser.CurrMark();
        if mark >= parser.InStream().Size() {
            return false;
        }
        let     curr = parser.GetAt( mark);
        if curr == ( *self as u8) {
            parser.SetCurrMark( mark + 1);
            true
        } else {
            false
        }
    }
}

//---------------------------------------------------------------------------------------------------------------------------------

impl< Ctx> IGrammar< Ctx> for str {
    // Match the grammar against the current input position
    fn  Match( &self, parser: &mut Parser, _ctx: &mut Ctx) -> bool
    {
        let     mark = parser.CurrMark();
        let     key = Arr::from( self.as_bytes());
        let     mut currentMark = mark;
        let     matched = key.Span( |&b| {
            let     stream = parser.InStream();
            let     curr = stream.At( currentMark);
            if curr != b {
                return false;
            }
            if let      Some( next) = parser.Incr( currentMark) {
                currentMark = next;
                true
            } else {
                false
            }
        });
        if !matched {
            return false;
        }
        parser.SetCurrMark( currentMark);
        true
    }
}

//---------------------------------------------------------------------------------------------------------------------------------

/// Grammar leaf matching a quoted string and its escape sequences.
pub struct Str
{ }
#[allow( non_upper_case_globals)]
pub const Str: Str = Str {};
impl< Ctx> IGrammar< Ctx> for Str {
    // Match the grammar against the current input position
    fn  Match( &self, parser: &mut Parser, _ctx: &mut Ctx) -> bool
    {
        let     mark = parser.CurrMark();
        let     mut m = mark;
        let     curr = parser.GetAt( m);
        if curr != b'"' {
            return false;
        }
        if let      Some( next) = parser.Incr( m) {
            m = next;
            let     mut escape = false;
            loop {
                let     c = parser.GetAt( m);
                if c == 0 && m >= parser.InStream().Size() {
                    return false;
                }
                if escape {
                    escape = false;
                } else if c == b'\\' {
                    escape = true;
                } else if c == b'"' {
                    if let      Some( nxt) = parser.Incr( m) {
                        parser.SetCurrMark( nxt);
                        return true;
                    } else {
                        return false;
                    }
                }
                if let      Some( nxt) = parser.Incr( m) {
                    m = nxt;
                } else {
                    return false;
                }
            }
        }
        false
    }
}

//-------------------------------------------------------------------------------------------------
