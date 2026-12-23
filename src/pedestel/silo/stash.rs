// stash.rs ------------------------------------------------------------------------------------
use crate::silo::arr::{ Arr, MutArr };
use crate::silo::buff::{ Buff, RawBuff };
use crate::silo::stk::Stk;
use crate::silo::useg::USeg;
use std::ops::{ Index, IndexMut };
use std::ptr;
use std::sync::atomic::{ AtomicU32, Ordering };

// Growable owning storage and transfer of initialized elements into a fixed-size Buff.

//-------------------------------------------------------------------------------------------------
/// Owns growable contiguous storage and tracks how much of its capacity is initialized.
/// When construction is complete, extraction transfers the initialized elements into a Buff.
/// The raw buffer and size counter occupy 24 bytes on 64-bit targets.
/// Modeled directly from Trellis silo/stash.h and Kosh silo/stash.rs.
pub struct Stash< T>
{
    _Buff: RawBuff< T>,
    _Sz: AtomicU32,
}
unsafe impl< T: Send> Send for Stash< T> {}
unsafe impl< T: Sync> Sync for Stash< T> {}
impl< T> Stash< T>
{

    //---------------------------------------------------------------------------------------------
    // Constructors & Factories
    #[inline]
    pub const fn    New() -> Self
    {
        Self {
            _Buff: RawBuff::New(),
            _Sz: AtomicU32::new( 0),
        }
    }

    // Construct with capacity
    pub fn  WithCapacity( capacity: u32) -> Self
    {
        Self {
            _Buff: RawBuff::WithCapacity( capacity),
            _Sz: AtomicU32::new( 0),
        }
    }

    // Construct from dispenser
    pub fn  FromDispenser< F: FnMut( u32) -> T>(
        capacity: u32, initial_size: u32, mut dispenser: F,
    ) -> Self
    {
        let     cap = capacity.max( initial_size);
        let     raw: RawBuff< T> = RawBuff::WithCapacity( cap);
        /// Tracks successfully initialized stash elements during fallible construction.
        struct DispenserGuard< T> {
            raw: RawBuff< T>,
            init: u32,
        }
        impl< T> Drop for DispenserGuard< T> {
            // Release owned resources and finish scoped cleanup
            fn  drop( &mut self) {
                for i in 0..self.init {
                    // SAFETY: `_Buff` owns the backing allocation and initialized prefix `0.._Size` is maintained across push/pop/resize.
                    unsafe {
                        ptr::drop_in_place( self.raw._Ptr.add( i as usize));
                    }
                }
            }
        }
        let     mut guard = DispenserGuard {
            raw,
            init: 0,
        };
        for i in 0..initial_size {
            // SAFETY: `_Buff` owns the backing allocation and initialized prefix `0.._Size` is maintained across push/pop/resize.
            unsafe {
                ptr::write( guard.raw.Ptr().add( i as usize), dispenser( i));
            }
            guard.init += 1;
        }
        let     ( ptr, c) = guard.raw.Take().IntoRawParts();
        std::mem::forget( guard);
        Self {
            // SAFETY: `_Buff` owns the backing allocation and initialized prefix `0.._Size` is maintained across push/pop/resize.
            _Buff: unsafe { RawBuff::FromRawParts( ptr, c) },
            _Sz: AtomicU32::new( initial_size),
        }
    }

    //---------------------------------------------------------------------------------------------
    // Capacity & Growth
    fn  ReplaceBuffer( &mut self, new_cap: u32)
    {
        let     cur_sz = self.Size();
        assert!(
            new_cap >= cur_sz,
            "New capacity cannot discard initialized elements"
        );
        let     mut new_raw = RawBuff::WithCapacity( new_cap);
        if cur_sz > 0 {
            // SAFETY: `_Buff` owns the backing allocation and initialized prefix `0.._Size` is maintained across push/pop/resize.
            unsafe {
                ptr::copy_nonoverlapping( self._Buff.Ptr(), new_raw.Ptr(), cur_sz as usize);
            }
        }
        self._Buff.Dealloc();
        self._Buff = new_raw.Take();
    }

    // Grow the stash allocation geometrically
    fn  grow( &mut self)
    {
        let     cur_cap = self._Buff.Cap();
        let     new_cap = if cur_cap == 0 {
            4
        } else {
            cur_cap.checked_mul( 2).expect( "Capacity overflow")
        };
        self.ReplaceBuffer( new_cap);
    }

    // Reserve capacity for additional elements
    pub fn  Reserve( &mut self, new_cap: u32)
    {
        if new_cap > self._Buff.Cap() {
            self.ReplaceBuffer( new_cap);
        }
    }

    //---------------------------------------------------------------------------------------------
    // Dynamic Insertion & Extraction
    pub fn  Push( &mut self, val: T)
    {
        self.PushBack( val);
    }

    // Enqueue an item at the back
    pub fn  PushBack( &mut self, val: T)
    {
        let     cur_sz = self.Size();
        if cur_sz >= self._Buff.Cap() {
            self.grow();
        }
        // SAFETY: `_Buff` owns the backing allocation and initialized prefix `0.._Size` is maintained across push/pop/resize.
        unsafe {
            ptr::write( self._Buff.Ptr().add( cur_sz as usize), val);
        }
        self._Sz.store( cur_sz + 1, Ordering::Release);
    }

    // Remove the last stored item
    pub fn  Pop( &mut self) -> Option< T>
    {
        let     cur_sz = self.Size();
        if cur_sz == 0 {
            None
        } else {
            let     new_sz = cur_sz - 1;
            self._Sz.store( new_sz, Ordering::Release);
            // SAFETY: `_Buff` owns the backing allocation and initialized prefix `0.._Size` is maintained across push/pop/resize.
            unsafe { Some( ptr::read( self._Buff.Ptr().add( new_sz as usize))) }
        }
    }

    // Top mutable
    pub fn  TopMut( &mut self) -> Option< &mut T>
    {
        let     cur_sz = self.Size();
        if cur_sz == 0 {
            None
        } else {
            // SAFETY: `_Buff` owns the backing allocation and initialized prefix `0.._Size` is maintained across push/pop/resize.
            unsafe { Some( &mut *self._Buff.Ptr().add( ( cur_sz - 1) as usize)) }
        }
    }
    #[inline]
    pub fn  Top( &self) -> Option< T>
    where
        T: Copy,
    {
        let     cur_sz = self.Size();
        if cur_sz == 0 {
            None
        } else {
            // SAFETY: `_Buff` owns the backing allocation and initialized prefix `0.._Size` is maintained across push/pop/resize.
            unsafe { Some( *self._Buff.Ptr().add( ( cur_sz - 1) as usize)) }
        }
    }

    // Push x
    pub fn  PushX( &self, val: &mut T) -> bool
    where
        T: Default,
    {
        self.Stk().PushX( val)
    }

    // Clear the stored contents
    pub fn  Clear( &mut self)
    {
        while self.Pop().is_some() {}
    }

    // Change the initialized element count
    pub fn  Resize< F: FnMut( u32) -> T>( &mut self, new_size: u32, mut dispenser: F)
    {
        let     cur_sz = self.Size();
        if new_size < cur_sz {
            for _ in new_size..cur_sz {
                self.Pop();
            }
        } else if new_size > cur_sz {
            self.Reserve( new_size);
            for i in cur_sz..new_size {
                self.Push( dispenser( i));
            }
        }
    }

    // Extract buffer
    pub fn  ExtractBuff( mut self) -> Buff< T>
    {
        let     cur_sz = self.Size();
        let     cur_cap = self._Buff.Cap();
        if cur_sz == cur_cap {
            self._Sz.store( 0, Ordering::Release);
            let     ( ptr, cap) = self._Buff.Take().IntoRawParts();
            // SAFETY: `_Buff` owns the backing allocation and initialized prefix `0.._Size` is maintained across push/pop/resize.
            return unsafe { Buff::FromRawParts( ptr, cap) };
        }
        if cur_sz == 0 {
            self._Sz.store( 0, Ordering::Release);
            return Buff::New();
        }
        self.ReplaceBuffer( cur_sz);
        self._Sz.store( 0, Ordering::Release);
        let     ( ptr, cap) = self._Buff.Take().IntoRawParts();
        // SAFETY: `_Buff` owns the backing allocation and initialized prefix `0.._Size` is maintained across push/pop/resize.
        unsafe { Buff::FromRawParts( ptr, cap) }
    }

    // Transfer into buffer
    #[inline]
    pub fn  IntoBuff( self) -> Buff< T>
    {
        self.ExtractBuff()
    }
    /// Extracts accumulated elements into a compact `Buff<T>` and leaves this `Stash`
    /// in an empty, valid, and reusable state without cloning elements.
    #[inline]
    pub fn  TakeBuff( &mut self) -> Buff< T>
    {
        if self.Size() == 0 {
            return Buff::New();
        }
        let     old = std::mem::take( self);
        old.ExtractBuff()
    }

    // Convert to buffer
    #[inline]
    pub fn  ToBuff( &self) -> Buff< T>
    where
        T: Clone,
    {
        Buff::FromArr( self.Arr())
    }

    //---------------------------------------------------------------------------------------------
    // Accessors & Queries
    #[inline]
    pub fn  Size( &self) -> u32
    {
        self._Sz.load( Ordering::Acquire)
    }
    #[inline]
    pub fn  Len( &self) -> u32
    {
        self.Size()
    }
    #[inline]
    pub fn  Capacity( &self) -> u32
    {
        self._Buff.Cap()
    }
    #[inline]
    pub fn  IsEmpty( &self) -> bool
    {
        self.Size() == 0
    }
    #[inline]
    pub fn  Arr( &self) -> Arr< '_, T> {
        let     sz = self.Size();
        if sz == 0 {
            Arr::Empty()
        } else {
            Arr::New( self._Buff.Ptr(), sz)
        }
    }

    // Mutable array
    #[inline]
    pub fn  MutArr( &mut self) -> MutArr< '_, T> {
        let     sz = self.Size();
        if sz == 0 {
            MutArr::Empty()
        } else {
            // SAFETY: `_Buff` owns the backing allocation and initialized prefix `0.._Size` is maintained across push/pop/resize.
            unsafe { MutArr::New( self._Buff.Ptr(), sz) }
        }
    }

    // Borrow the work storage as a stack
    #[inline]
    pub fn  Stk< 'a>(&'a self) -> Stk< 'a, T> {
        Stk::Create(
            &self._Sz,
            // SAFETY: `_Buff` owns the backing allocation and initialized prefix `0.._Size` is maintained across push/pop/resize.
            unsafe { MutArr::New( self._Buff.Ptr(), self._Buff.Cap()) },
        )
    }
    #[inline]
    pub fn  USeg( &self) -> USeg
    {
        USeg::FromLen( self.Size())
    }
}
impl< T> Default for Stash< T> {
    // Construct the default Stash
    fn  default() -> Self
    {
        Self::New()
    }
}
impl< T: Clone> Clone for Stash< T> {
    // Clone the value
    fn  clone( &self) -> Self
    {
        let     sz = self.Size();
        let     mut new_stash = Self::WithCapacity( sz);
        let     arr = self.Arr();
        for i in 0..sz {
            new_stash.Push( arr.Get( i).unwrap().clone());
        }
        new_stash
    }
}
impl< T> Index< u32> for Stash< T> {
    type Output = T;
    #[inline]
    fn  index( &self, index: u32) -> &Self::Output
    {
        assert!( index < self.Size(), "Index out of bounds");
        // SAFETY: `_Buff` owns the backing allocation and initialized prefix `0.._Size` is maintained across push/pop/resize.
        unsafe { &*self._Buff.Ptr().add( index as usize) }
    }
}
impl< T> IndexMut< u32> for Stash< T> {
    #[inline]
    fn  index_mut( &mut self, index: u32) -> &mut Self::Output
    {
        assert!( index < self.Size(), "Index out of bounds");
        // SAFETY: `_Buff` owns the backing allocation and initialized prefix `0.._Size` is maintained across push/pop/resize.
        unsafe { &mut *self._Buff.Ptr().add( index as usize) }
    }
}

//-------------------------------------------------------------------------------------------------

#[macro_export]
macro_rules! Stash {
    ( @__ $acc:ident, $exp:expr; for $item:pat in $iter:expr; if $cond:expr) => (
        for $item in $iter {
            if $cond {
                $acc.Push($exp);
            }
        }
    );
    ( @__ $acc:ident, $exp:expr; for $item:pat in $iter:expr) => (
        for $item in $iter {
            $acc.Push($exp);
        }
    );
    ( @__ $acc:ident, $exp:expr; for $item:pat in $iter:expr; if $cond:expr; $($tail:tt)+) => (
        for $item in $iter {
            if $cond {
                $crate::Stash![@__ $acc, $exp; $($tail)+];
            }
        }
    );
    ( @__ $acc:ident, $exp:expr; for $item:pat in $iter:expr; $($tail:tt)+) => (
        for $item in $iter {
            $crate::Stash![@__ $acc, $exp; $($tail)+];
        }
    );
    ($exp:expr; $($tail:tt)+) => ( {
        let     mut ret = $crate::silo::stash::Stash::New();
        $crate::Stash![@__ ret, $exp; $($tail)+];
        ret
    });
    () => {
        $crate::silo::stash::Stash::New()
    };
    ( $( $x:expr ),* ) => {
        {
            let     mut temp = $crate::silo::stash::Stash::New();
            $(
                temp.Push($x);
            )*
            temp
        }
    };
    ( $( $x:expr ),+ , ) => {
        $crate::Stash![ $( $x ),* ]
    };
}
impl< T> Drop for Stash< T> {
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self)
    {
        /// Ensures remaining initialized stash elements are released during unwinding.
        struct StashDropGuard< T> {
            ptr: *mut T,
            remaining: u32,
        }
        impl< T> Drop for StashDropGuard< T> {
            // Release owned resources and finish scoped cleanup
            fn  drop( &mut self) {
                while self.remaining > 0 {
                    self.remaining -= 1;
                    // SAFETY: `_Buff` owns the backing allocation and initialized prefix `0.._Size` is maintained across push/pop/resize.
                    unsafe {
                        ptr::drop_in_place( self.ptr.add( self.remaining as usize));
                    }
                }
            }
        }
        let     mut guard = StashDropGuard {
            ptr: self._Buff.Ptr(),
            remaining: self.Size(),
        };
        while guard.remaining > 0 {
            guard.remaining -= 1;
            // SAFETY: `_Buff` owns the backing allocation and initialized prefix `0.._Size` is maintained across push/pop/resize.
            unsafe {
                ptr::drop_in_place( guard.ptr.add( guard.remaining as usize));
            }
        }
    }
}

//-------------------------------------------------------------------------------------------------
