//-- repeatshard.rs -----------------------------------------------------------------------------------------------------------------
use crate::shard::Parser;
use crate::{ shard::IGrammar, silo::USeg, stalks::UniNode };
use std::fmt;

// Repeated and optional grammar matches with explicit progress and failure handling.

//---------------------------------------------------------------------------------------------------------------------------------

pub type RepeatShard< C> = UniNode< C, USeg>;

//---------------------------------------------------------------------------------------------------------------------------------

impl< Ctx, C> IGrammar< Ctx> for UniNode< C, USeg>
where
    C: IGrammar< Ctx>,
{
    // Match the grammar against the current input position
    fn  Match( &self, parser: &mut Parser, ctx: &mut Ctx) -> bool
    {
        let     mut count = 0u32;
        let     first = self._Op.First();
        let     last = if self._Op.IsEmpty() {
            u32::MAX
        } else {
            self._Op.Last()
        };
        let     mut m = parser.CurrMark();
        while count < last {
            let     res = parser.ParseGrammar( &self._Child, ctx, m);
            if let      Some( newM) = res {
                if newM == m {
                    break;
                }
                m = newM;
                count += 1;
            } else {
                break;
            }
        }
        if count >= first {
            parser.SetCurrMark( m);
            true
        } else {
            false
        }
    }
}

//---------------------------------------------------------------------------------------------------------------------------------

impl< C> fmt::Display for UniNode< C, USeg> {
    // Format the repetition grammar's operation
    fn  fmt( &self, f: &mut fmt::Formatter< '_>) -> fmt::Result {
        write!( f, "Repeat( {:?})", self._Op)
    }
}

//---------------------------------------------------------------------------------------------------------------------------------

impl< C> fmt::Debug for UniNode< C, USeg> {
    // Reuse the repetition grammar display format for debugging
    fn  fmt( &self, f: &mut fmt::Formatter< '_>) -> fmt::Result {
        fmt::Display::fmt( self, f)
    }
}

//---------------------------------------------------------------------------------------------------------------------------------
