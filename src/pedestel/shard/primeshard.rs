//-- primeshard.rs -----------------------------------------------------------------------------------------------------------------
use crate::shard::IGrammar;

// Primitive grammar matches, whitespace handling, and parse-result building blocks.

/// Primitive grammar operation used as a leaf in composed parser trees.
pub struct PrimeShard
{ }

//---------------------------------------------------------------------------------------------------------------------------------

/// Whitespace grammar leaf used between structured tokens.
pub struct WSpc;
impl< Ctx> IGrammar< Ctx> for WSpc {
    // Match the grammar against the current input position
    fn  Match( &self, parser: &mut crate::shard::Parser, ctx: &mut Ctx) -> bool
    {
        crate::ShardTree!( +[ " \t\n\r\x0B\x0C" ] ).Match( parser, ctx)
    }
}

//---------------------------------------------------------------------------------------------------------------------------------
