//-- trigger.rs ----------------------------------------------------------------------------------------------
//------------------------------------------------------------------------------------------------------------------

use crate::silo::{ Arr, Buff, MutArr, USeg };

// Compact trigger-state storage and scheduled signal-change propagation.

//------------------------------------------------------------------------------------------------------------------

pub type TriggerId = u32;
pub const PAST_X: u8 = 1 << 0;
pub const PAST_I: u8 = 1 << 1;
pub const PAST_MASK: u8 = 0b0000_0011;
pub const CURR_X: u8 = 1 << 2;
pub const CURR_I: u8 = 1 << 3;
pub const CURR_MASK: u8 = 0b0000_1100;
pub const FUTR_X: u8 = 1 << 4;
pub const FUTR_I: u8 = 1 << 5;
pub const FUTR_MASK: u8 = 0b0011_0000;

//------------------------------------------------------------------------------------------------------------------
/// Hot temporal state cell for triggers in Structure-of-Arrays (SoA) layout.
/// Modeled directly from Trellis `trigger.h`.
#[derive( Clone, Debug, PartialEq, Eq)]
pub struct TriggerWad< T = u64>
{
    _PastVals: Buff< T>,
    _CurrentVals: Buff< T>,
    _FutureVals: Buff< T>,
    _Flags: Buff< u8>,
    _SubscriberSpans: Buff< USeg>,
    _Subscribers: Buff< u32>,
}
impl< T: Copy + Default + 'static> Default for TriggerWad<T> {
    // Construct the default TriggerWad
    fn  default() -> Self
    {
        Self {
            _PastVals: Buff::New(),
            _CurrentVals: Buff::New(),
            _FutureVals: Buff::New(),
            _Flags: Buff::New(),
            _SubscriberSpans: Buff::New(),
            _Subscribers: Buff::New(),
        }
    }
}
impl< T: Copy + Default + PartialEq + 'static> TriggerWad<T> {
    // Construct TriggerWad
    pub fn  New(
        pastVals: Buff< T>, currentVals: Buff< T>, futureVals: Buff< T>, flags: Buff< u8>,
        subscriberSpans: Buff< USeg>, subscribers: Buff< u32>,
    ) -> Self
    {
        Self {
            _PastVals: pastVals,
            _CurrentVals: currentVals,
            _FutureVals: futureVals,
            _Flags: flags,
            _SubscriberSpans: subscriberSpans,
            _Subscribers: subscribers,
        }
    }
    #[inline]
    pub fn  Size( &self) -> u32
    {
        self._PastVals.Size()
    }
    #[inline]
    pub fn  PastVals( &self) -> Arr< '_, T>
    {
        self._PastVals.Arr()
    }
    #[inline]
    pub fn  CurrentVals( &self) -> Arr< '_, T>
    {
        self._CurrentVals.Arr()
    }
    #[inline]
    pub fn  FutureVals( &self) -> Arr< '_, T>
    {
        self._FutureVals.Arr()
    }
    #[inline]
    pub fn  FlagsArr( &self) -> Arr< '_, u8>
    {
        self._Flags.Arr()
    }
    #[inline]
    pub fn  PastBuff( &self) -> &Buff< T>
    {
        &self._PastVals
    }
    #[inline]
    pub fn  CurrentBuff( &self) -> &Buff< T>
    {
        &self._CurrentVals
    }
    #[inline]
    pub fn  FutureBuff( &self) -> &Buff< T>
    {
        &self._FutureVals
    }
    #[inline]
    pub fn  FlagsBuff( &self) -> &Buff< u8>
    {
        &self._Flags
    }

    // Parallel borrow
    #[inline]
    pub(crate) fn   ParallelBorrow<'a>(
        &'a mut self,
    ) -> ( Arr< 'a, T>, MutArr< 'a, T>, MutArr< 'a, u8>)
    {
        (
            self._CurrentVals.Arr(),
            self._FutureVals.MutArr(),
            self._Flags.MutArr(),
        )
    }
    #[inline]
    pub fn  SubscriberSpans( &self) -> Arr< '_, USeg>
    {
        self._SubscriberSpans.Arr()
    }
    #[inline]
    pub fn  Subscribers( &self) -> Arr< '_, u32>
    {
        self._Subscribers.Arr()
    }
    #[inline]
    pub fn  PastVal( &self, idx: TriggerId) -> T
    {
        self._PastVals[idx]
    }
    #[inline]
    pub fn  CurrentVal( &self, idx: TriggerId) -> T
    {
        self._CurrentVals[idx]
    }
    #[inline]
    pub fn  FutureVal( &self, idx: TriggerId) -> T
    {
        self._FutureVals[idx]
    }

    // Set future value
    #[inline]
    pub fn  SetFutureVal( &mut self, idx: TriggerId, val: T)
    {
        self._FutureVals[idx] = val;
        self._Flags[idx] &= !FUTR_MASK;
    }

    // Set immediate value
    #[inline]
    pub fn  SetImmediateVal( &mut self, idx: TriggerId, val: T)
    {
        self._CurrentVals[idx] = val;
        self._FutureVals[idx] = val;
        self._Flags[idx] &= !( CURR_MASK | FUTR_MASK);
    }

    // Write future
    #[inline]
    pub fn  WriteFuture( &mut self, idx: TriggerId, val: T, flags: u8)
    {
        self._FutureVals[idx] = val;
        self._Flags[idx] = ( self._Flags[idx] & !FUTR_MASK) | flags;
    }
    #[inline]
    pub fn  Flags( &self, idx: TriggerId) -> u8
    {
        self._Flags[idx]
    }

    // Advance the current execution state
    #[inline]
    pub fn  Advance( &mut self, idx: TriggerId) -> ( T, T)
    {
        let     past = self._PastVals[idx];
        let     current = self._CurrentVals[idx];
        self._PastVals[idx] = current;
        self._CurrentVals[idx] = self._FutureVals[idx];
        let     f = self._Flags[idx];
        self._Flags[idx] = ( ( f >> 2) & 0b0000_1111) | ( f & 0b0011_0000);
        ( past, current)
    }

    // Advance all
    pub fn  AdvanceAll( &mut self)
    {
        let     sz = self.Size();
        if sz > 0 {
            self._PastVals.MutArr().CopyFrom( self._CurrentVals.Arr());
            self._CurrentVals.MutArr().CopyFrom( self._FutureVals.Arr());
            AdvanceFlagsSwar( self._Flags.MutArr());
        }
    }
    /// Checks whether any trigger experienced an edge transition (value or 4-state flag change)
    /// between the pre-advance state (held in `_PastVals`) and post-advance state (held in `_CurrentVals`).
    #[inline]
    pub fn  HasAnyEdge( &self) -> bool
    {
        let     sz = self.Size();
        let     mut t = 0u32;
        while t < sz {
            if self.IsEdge( t) {
                return true;
            }
            t += 1;
        }
        false
    }

    // Detect a change in trigger value or validity flags between past and current slots
    #[inline]
    pub fn  IsEdge( &self, idx: TriggerId) -> bool
    {
        let     pastVal = self._PastVals[idx];
        let     currVal = self._CurrentVals[idx];
        let     f = self._Flags[idx];
        let     pastFlags = f & PAST_MASK;
        let     currFlags = ( f >> 2) & PAST_MASK;
        ( pastVal != currVal) || ( pastFlags != currFlags)
    }
    #[inline]
    pub fn  Past( &self, idx: TriggerId) -> T
    {
        self._PastVals[idx]
    }
    #[inline]
    pub fn  Current( &self, idx: TriggerId) -> T
    {
        self._CurrentVals[idx]
    }
    #[inline]
    pub fn  Future( &self, idx: TriggerId) -> T
    {
        self._FutureVals[idx]
    }
    #[inline]
    pub fn  IsCurrX( &self, idx: TriggerId) -> bool
    {
        ( self._Flags[idx] & CURR_X) != 0
    }
    #[inline]
    pub fn  IsCurrI( &self, idx: TriggerId) -> bool
    {
        ( self._Flags[idx] & CURR_I) != 0
    }
    #[inline]
    pub fn  IsCurrZ( &self, idx: TriggerId) -> bool
    {
        self.IsCurrI( idx)
    }
    #[inline]
    pub fn  IsCurrValid( &self, idx: TriggerId) -> bool
    {
        ( self._Flags[idx] & ( CURR_X | CURR_I)) == 0
    }
    #[inline]
    pub fn  IsPastX( &self, idx: TriggerId) -> bool
    {
        ( self._Flags[idx] & PAST_X) != 0
    }
    #[inline]
    pub fn  IsPastI( &self, idx: TriggerId) -> bool
    {
        ( self._Flags[idx] & PAST_I) != 0
    }
    #[inline]
    pub fn  IsPastValid( &self, idx: TriggerId) -> bool
    {
        ( self._Flags[idx] & ( PAST_X | PAST_I)) == 0
    }
    #[inline]
    pub fn  IsFutrX( &self, idx: TriggerId) -> bool
    {
        ( self._Flags[idx] & FUTR_X) != 0
    }
    #[inline]
    pub fn  IsFutrI( &self, idx: TriggerId) -> bool
    {
        ( self._Flags[idx] & FUTR_I) != 0
    }
    #[inline]
    pub fn  IsFutrValid( &self, idx: TriggerId) -> bool
    {
        ( self._Flags[idx] & ( FUTR_X | FUTR_I)) == 0
    }
    #[inline]
    pub fn  IsX( &self, idx: TriggerId) -> bool
    {
        self.IsCurrX( idx)
    }
    #[inline]
    pub fn  IsI( &self, idx: TriggerId) -> bool
    {
        self.IsCurrI( idx)
    }
    #[inline]
    pub fn  IsZ( &self, idx: TriggerId) -> bool
    {
        self.IsCurrI( idx)
    }
    #[inline]
    pub fn  IsValid( &self, idx: TriggerId) -> bool
    {
        self.IsCurrValid( idx)
    }
}
impl TriggerWad< u64>
{
    // Initialize the stored trigger values
    #[inline]
    pub fn  Init( &mut self, idx: TriggerId, val: u64, isX: bool, isI: bool)
    {
        self._PastVals[idx] = val;
        self._CurrentVals[idx] = val;
        self._FutureVals[idx] = val;
        let     mut f = 0u8;
        if isX {
            f |= PAST_X | CURR_X | FUTR_X;
        }
        if isI {
            f |= PAST_I | CURR_I | FUTR_I;
        }
        self._Flags[idx] = f;
    }

    // Set future
    #[inline]
    pub fn  SetFuture( &mut self, idx: TriggerId, val: u64, isX: bool, isI: bool)
    {
        self._FutureVals[idx] = val;
        let     mut f = self._Flags[idx] & !FUTR_MASK;
        if isX {
            f |= FUTR_X;
        }
        if isI {
            f |= FUTR_I;
        }
        self._Flags[idx] = f;
    }

    // Set immediate
    #[inline]
    pub fn  SetImmediate( &mut self, idx: TriggerId, val: u64, isX: bool, isI: bool)
    {
        self._CurrentVals[idx] = val;
        self._FutureVals[idx] = val;
        let     mut f = self._Flags[idx] & !( CURR_MASK | FUTR_MASK);
        if isX {
            f |= CURR_X | FUTR_X;
        }
        if isI {
            f |= CURR_I | FUTR_I;
        }
        self._Flags[idx] = f;
    }

    // Detect a valid low-to-high transition between past and current values
    #[inline]
    pub fn  IsPosedge( &self, idx: TriggerId) -> bool
    {
        let     f = self._Flags[idx];
        if ( f & ( PAST_MASK | CURR_MASK)) != 0 {
            return false;
        }
        ( ( self._PastVals[idx] & 1) == 0) && ( ( self._CurrentVals[idx] & 1) != 0)
    }

    // Detect a valid high-to-low transition between past and current values
    #[inline]
    pub fn  IsNegedge( &self, idx: TriggerId) -> bool
    {
        let     f = self._Flags[idx];
        if ( f & ( PAST_MASK | CURR_MASK)) != 0 {
            return false;
        }
        ( ( self._PastVals[idx] & 1) != 0) && ( ( self._CurrentVals[idx] & 1) == 0)
    }
}

//-------------------------------------------------------------------------------------------------
/// Advances trigger flags using 64-bit SWAR across 8-byte chunks, with a scalar tail
/// for remainder elements.
///
/// In each flag byte:
/// - Bits 0..1 (PAST) are updated from bits 2..3 (CURR)
/// - Bits 2..3 (CURR) are updated from bits 4..5 (FUTR)
/// - Bits 4..5 (FUTR) are preserved
/// - Bits 6..7 remain zero
pub fn AdvanceFlagsSwar(mut flags: MutArr<'_, u8>)
{
    let len = flags.Len();
    let chunks = len / 8;
    let ptr = flags.Data();

    USeg::FromLen(chunks).Traverse(|chunk| {
        let offset = (chunk * 8) as usize;
        // SAFETY: `chunk * 8 + 8 <= chunks * 8 <= len`, and unaligned read/write handles arbitrary byte alignment.
        unsafe {
            let u64_ptr = ptr.add(offset).cast::<[u8; 8]>();
            let bytes = u64_ptr.read_unaligned();
            let val = u64::from_le_bytes(bytes);
            let advanced = ((val >> 2) & 0x0F0F_0F0F_0F0F_0F0Fu64) | (val & 0x3030_3030_3030_3030u64);
            u64_ptr.write_unaligned(advanced.to_le_bytes());
        }
    });

    let tail_start = chunks * 8;
    let tail_len = len - tail_start;
    USeg::FromLen(tail_len).Traverse(|i| {
        let idx = tail_start + i;
        let f = flags[idx];
        flags[idx] = ((f >> 2) & 0b0000_1111) | (f & 0b0011_0000);
    });
}

//-------------------------------------------------------------------------------------------------
