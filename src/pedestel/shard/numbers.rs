//-- numbers.rs -----------------------------------------------------------------------------------------------------------------------
use crate::shard::{ IGrammar, Parser };
use std::fmt;

// Numeric grammar definitions and conversion of matched text into numeric values.

//---------------------------------------------------------------------------------------------------------------------------------

macro_rules! ImplNumberShard {
    ( $shard:ident, $cnst:ident, $label:literal ) => {
        pub struct $shard;
        #[allow( non_upper_case_globals)]
        pub const $cnst: $shard = $shard;
        impl fmt::Display for $shard {
            // Format the grammar's numeric matcher label
            fn  fmt( &self, f: &mut fmt::Formatter< '_>) -> fmt::Result {
                write!( f, "{ }", $label)
            }
        }
        impl fmt::Debug for $shard {
            // Format the numeric matcher label for debugging
            fn  fmt( &self, f: &mut fmt::Formatter< '_>) -> fmt::Result {
                write!( f, "{ }", $label)
            }
        }
    };
}

//---------------------------------------------------------------------------------------------------------------------------------

// Match sign
fn  MatchSign( parser: &mut Parser, m: u32) -> u32
{
    let     curr = parser.GetAt( m);
    if curr == b'-' || curr == b'+' {
        parser.Incr( m).unwrap_or( m)
    } else {
        m
    }
}

//---------------------------------------------------------------------------------------------------------------------------------

// Match dec digits
fn  MatchDecDigits( parser: &mut Parser, mut m: u32) -> ( u32, bool)
{
    let     mut matched = false;
    loop {
        let     curr = parser.GetAt( m);
        if curr.is_ascii_digit() {
            matched = true;
            if let      Some( nextM) = parser.Incr( m) {
                m = nextM;
            } else {
                break;
            }
        } else {
            break;
        }
    }
    ( m, matched)
}

//---------------------------------------------------------------------------------------------------------------------------------

// Match hex digits
fn  MatchHexDigits( parser: &mut Parser, mut m: u32) -> ( u32, bool)
{
    let     mut matched = false;
    loop {
        let     curr = parser.GetAt( m);
        if curr.is_ascii_digit()
            || ( b'a'..=b'f').contains( &curr)
            || ( b'A'..=b'F').contains( &curr)
        {
            matched = true;
            if let      Some( nextM) = parser.Incr( m) {
                m = nextM;
            } else {
                break;
            }
        } else {
            break;
        }
    }
    ( m, matched)
}

//---------------------------------------------------------------------------------------------------------------------------------

// Match hex prefix
fn  MatchHexPrefix( parser: &mut Parser, m: u32) -> Option< u32>
{
    if parser.GetAt( m) != b'0' {
        return None;
    }
    let     m = parser.Incr( m)?;
    let     curr = parser.GetAt( m);
    if curr != b'x' && curr != b'X' {
        return None;
    }
    parser.Incr( m)
}

//---------------------------------------------------------------------------------------------------------------------------------

ImplNumberShard!( UIntShard, UInt, "UInt");

//---------------------------------------------------------------------------------------------------------------------------------

impl< Ctx> IGrammar< Ctx> for UIntShard {
    // Match the grammar against the current input position
    fn  Match( &self, parser: &mut Parser, _ctx: &mut Ctx) -> bool
    {
        let     origMark = parser.CurrMark();
        let     ( m, matched) = MatchDecDigits( parser, origMark);
        if !matched {
            return false;
        }
        let     _bytes = parser.InStream().BytesAt( origMark, m - origMark);
        parser.SetCurrMark( m);
        true
    }
}

//---------------------------------------------------------------------------------------------------------------------------------

ImplNumberShard!( IntShard, Int, "Int");

//---------------------------------------------------------------------------------------------------------------------------------

impl< Ctx> IGrammar< Ctx> for IntShard {
    // Match the grammar against the current input position
    fn  Match( &self, parser: &mut Parser, _ctx: &mut Ctx) -> bool
    {
        let     origMark = parser.CurrMark();
        let     mSign = MatchSign( parser, origMark);
        let     ( m, matched) = MatchDecDigits( parser, mSign);
        if !matched {
            return false;
        }
        parser.SetCurrMark( m);
        true
    }
}

//---------------------------------------------------------------------------------------------------------------------------------

ImplNumberShard!( HexShard, Hex, "Hex");

//---------------------------------------------------------------------------------------------------------------------------------

impl< Ctx> IGrammar< Ctx> for HexShard {
    // Match the grammar against the current input position
    fn  Match( &self, parser: &mut Parser, _ctx: &mut Ctx) -> bool
    {
        let     origMark = parser.CurrMark();
        let     m = MatchSign( parser, origMark);
        // Advance past optional 0x/0X prefix
        let     mDigits = MatchHexPrefix( parser, m).unwrap_or( m);
        let     ( m, matched) = MatchHexDigits( parser, mDigits);
        if !matched {
            return false;
        }
        parser.SetCurrMark( m);
        true
    }
}

//---------------------------------------------------------------------------------------------------------------------------------

ImplNumberShard!( RealShard, Real, "Real");

//---------------------------------------------------------------------------------------------------------------------------------

impl< Ctx> IGrammar< Ctx> for RealShard {
    // Match the grammar against the current input position
    fn  Match( &self, parser: &mut Parser, _ctx: &mut Ctx) -> bool
    {
        let     origMark = parser.CurrMark();
        let     mut m = MatchSign( parser, origMark);
        let     mut matchedDigits = false;
        let     ( nextM, d) = MatchDecDigits( parser, m);
        if d {
            m = nextM;
            matchedDigits = true;
        }
        if parser.GetAt( m) == b'.'
            && let      Some( nextM) = parser.Incr( m)
            {
                m = nextM;
                let     ( nextM, d) = MatchDecDigits( parser, m);
                if d {
                    m = nextM;
                    matchedDigits = true;
                }
            }
        if !matchedDigits {
            return false;
        }
        // Optional exponent
        let     curr = parser.GetAt( m);
        if ( curr == b'e' || curr == b'E')
            && let      Some( nextM) = parser.Incr( m)
            {
                m = nextM;
                let     curr = parser.GetAt( m);
                if ( curr == b'-' || curr == b'+')
                    && let      Some( nextM) = parser.Incr( m)
                    {
                        m = nextM;
                    }
                let     ( nextM, matched) = MatchDecDigits( parser, m);
                if !matched {
                    return false;
                }
                m = nextM;
            }
        parser.SetCurrMark( m);
        true
    }
}

//---------------------------------------------------------------------------------------------------------------------------------
