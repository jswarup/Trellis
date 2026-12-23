// buff.rs ---------------------------------------------------------------------------------------------------------
use crate::silo::arr::{ Arr, MutArr };
use crate::silo::cast::IPtrAtExt;
use crate::silo::useg::USeg;
use std::alloc::{ Layout, alloc, dealloc };
use std::marker::PhantomData;
use std::ops::{ Index, IndexMut };
use std::ptr;

// Fixed-size owning storage, raw allocation, and cleanup of partially initialized elements.

//-------------------------------------------------------------------------------------------------
/// Owns raw heap storage with a fixed capacity for potentially uninitialized elements.
/// The caller tracks initialized elements and is responsible for dropping them.
/// The pointer and capacity occupy 16 bytes on 64-bit targets.
pub(crate) struct RawBuff< T>
{
    pub(crate) _Ptr: *mut T,
    pub(crate) _Cap: u32,
    _marker: PhantomData< T>,
}
unsafe impl< T: Send> Send for RawBuff< T> {}
unsafe impl< T: Sync> Sync for RawBuff< T> {}

impl< T> RawBuff< T>
{
    // Construct RawBuff
    #[inline]
    pub const fn    New() -> Self
    {
        Self {
            _Ptr: ptr::NonNull::dangling().as_ptr(),
            _Cap: 0,
            _marker: PhantomData,
        }
    }

    // Construct with capacity
    pub fn  WithCapacity( capacity: u32) -> Self
    {
        if capacity == 0 {
            return Self::New();
        }
        let     layout = Layout::array::< T>( capacity as usize).expect( "Capacity overflow");
        assert!(
            layout.size() > 0,
            "Zero-sized types unsupported in raw Buff"
        );
        // SAFETY: pointer, capacity, and initialized-element count are owned exclusively by `Buff`/`RawBuff` and checked before access or deallocation.
        let     ptr = unsafe { alloc( layout) as *mut T };
        if ptr.is_null() {
            std::alloc::handle_alloc_error( layout);
        }
        Self {
            _Ptr: ptr,
            _Cap: capacity,
            _marker: PhantomData,
        }
    }

    // Construct from raw parts
    #[inline]
    pub const unsafe fn FromRawParts( ptr: *mut T, cap: u32) -> Self
    {
        Self {
            _Ptr: ptr,
            _Cap: cap,
            _marker: PhantomData,
        }
    }
    #[inline]
    pub const fn    Cap( &self) -> u32
    {
        self._Cap
    }
    #[inline]
    pub const fn    Ptr( &self) -> *mut T
    {
        self._Ptr
    }

    // Transfer the selected entry to the caller
    #[inline]
    pub fn  Take( &mut self) -> Self
    {
        let     ptr = self._Ptr;
        let     cap = self._Cap;
        self._Ptr = ptr::NonNull::dangling().as_ptr();
        self._Cap = 0;
        Self {
            _Ptr: ptr,
            _Cap: cap,
            _marker: PhantomData,
        }
    }

    // Transfer into raw parts
    #[inline]
    pub fn  IntoRawParts( mut self) -> ( *mut T, u32)
    {
        let     ptr = self._Ptr;
        let     cap = self._Cap;
        self._Ptr = ptr::NonNull::dangling().as_ptr();
        self._Cap = 0;
        ( ptr, cap)
    }

    // Release the raw allocation
    pub fn  Dealloc( &mut self)
    {
        if self._Cap > 0 && !self._Ptr.is_null() {
            let     layout = Layout::array::< T>( self._Cap as usize).unwrap();
            // SAFETY: pointer, capacity, and initialized-element count are owned exclusively by `Buff`/`RawBuff` and checked before access or deallocation.
            unsafe {
                dealloc( self._Ptr as *mut u8, layout);
            }
            self._Ptr = ptr::NonNull::dangling().as_ptr();
            self._Cap = 0;
        }
    }
}

impl< T> Drop for RawBuff< T> {
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self)
    {
        self.Dealloc();
    }
}

//-------------------------------------------------------------------------------------------------
/// Owns a fixed-size contiguous allocation of initialized elements and drops them on release.
/// Lends shared and exclusive views into that allocation. A growable Stash can transfer
/// its completed elements into a Buff. The pointer and capacity occupy 16 bytes on 64-bit targets.
/// Modeled directly from Trellis silo/buff.h and Kosh silo/buff.rs.
pub struct Buff< T>
{
    _Ptr: *mut T,
    _Cap: u32,
    _marker: PhantomData< T>,
}
unsafe impl< T: Send> Send for Buff< T> {}
unsafe impl< T: Sync> Sync for Buff< T> {}

//-------------------------------------------------------------------------------------------------

impl< T: Clone> Clone for Buff< T> {
    // Clone the value
    fn  clone( &self) -> Self
    {
        Buff::FromArr( self.Arr())
    }
}

//-------------------------------------------------------------------------------------------------

impl< T: std::fmt::Debug> std::fmt::Debug for Buff< T> {
    // Format the owned buffer's initialized elements as a debug list
    fn  fmt( &self, f: &mut std::fmt::Formatter< '_>) -> std::fmt::Result {
        let     slice = if self._Cap == 0 {
            &[]
        } else {
            // SAFETY: pointer, capacity, and initialized-element count are owned exclusively by `Buff`/`RawBuff` and checked before access or deallocation.
            unsafe { std::slice::from_raw_parts( self._Ptr, self._Cap as usize) }
        };
        f.debug_list().entries( slice).finish()
    }
}

//-------------------------------------------------------------------------------------------------

impl< T: PartialEq> PartialEq for Buff< T> {
    // Compare buffer lengths and initialized elements for equality
    fn  eq( &self, other: &Self) -> bool
    {
        if self._Cap != other._Cap {
            return false;
        }
        if self._Cap == 0 {
            return true;
        }
        let     sArr = self.Arr();
        let     oArr = other.Arr();
        let     mut same = true;
        sArr.USeg().Traverse( |i| {
            if sArr[i] != oArr[i] {
                same = false;
            }
        });
        same
    }
}

//-------------------------------------------------------------------------------------------------

impl< T: Eq> Eq for Buff< T> {}

//-------------------------------------------------------------------------------------------------

impl< T> Buff< T>
{

    //---------------------------------------------------------------------------------------------
    // Constructors & Destructor
    #[inline]
    pub const fn    New() -> Self
    {
        Self {
            _Ptr: ptr::NonNull::dangling().as_ptr(),
            _Cap: 0,
            _marker: PhantomData,
        }
    }
    /// Creates a `Buff` directly from a raw pointer and capacity.
    /// # Safety
    /// `ptr` must point to an allocated block of `cap` elements allocated with standard layout,
    /// and all `cap` elements must be initialized or safe to drop.
    #[inline]
    pub const unsafe fn FromRawParts( ptr: *mut T, cap: u32) -> Self
    {
        Self {
            _Ptr: ptr,
            _Cap: cap,
            _marker: PhantomData,
        }
    }

    // Construct with capacity
    #[deprecated( note = "Buff always represents initialized values; use Buff::New(), Buff::FromDispenser, or Stash::WithCapacity")]
    pub fn  WithCapacity( capacity: u32) -> Self
    {
        assert_eq!( capacity, 0, "Buff always represents initialized values; use Buff::New(), Buff::FromDispenser, or Stash::WithCapacity");
        Self::New()
    }

    // Construct from dispenser
    pub fn  FromDispenser< F: FnMut( u32) -> T>( capacity: u32, mut dispenser: F) -> Self
    {
        if capacity == 0 {
            return Self::New();
        }
        let     layout = Layout::array::< T>( capacity as usize).expect( "Capacity overflow");
        assert!(
            layout.size() > 0,
            "Zero-sized types unsupported in raw Buff"
        );
        // SAFETY: pointer, capacity, and initialized-element count are owned exclusively by `Buff`/`RawBuff` and checked before access or deallocation.
        let     ptr = unsafe { alloc( layout) as *mut T };
        if ptr.is_null() {
            std::alloc::handle_alloc_error( layout);
        }

        /// Tracks initialized buffer elements so unwinding drops only completed values.
        struct Guard< T>
        {
            ptr: *mut T,
            cap: u32,
            init: u32,
        }
        impl< T> Drop for Guard< T> {
            // Release owned resources and finish scoped cleanup
            fn  drop( &mut self)
            {
                for i in 0..self.init {
                    // SAFETY: pointer, capacity, and initialized-element count are owned exclusively by `Buff`/`RawBuff` and checked before access or deallocation.
                    unsafe {
                        ptr::drop_in_place( self.ptr.add( i as usize));
                    }
                }
                let     layout = Layout::array::< T>( self.cap as usize).unwrap();
                // SAFETY: pointer, capacity, and initialized-element count are owned exclusively by `Buff`/`RawBuff` and checked before access or deallocation.
                unsafe {
                    dealloc( self.ptr as *mut u8, layout);
                }
            }
        }
        let     mut guard = Guard {
            ptr,
            cap: capacity,
            init: 0,
        };
        for i in 0..capacity {
            // SAFETY: pointer, capacity, and initialized-element count are owned exclusively by `Buff`/`RawBuff` and checked before access or deallocation.
            unsafe {
                ptr::write( guard.ptr.add( i as usize), dispenser( i));
            }
            guard.init += 1;
        }
        // SAFETY: pointer, capacity, and initialized-element count are owned exclusively by `Buff`/`RawBuff` and checked before access or deallocation.
        let     buff = unsafe { Self::FromRawParts( guard.ptr, guard.cap) };
        std::mem::forget( guard);
        buff
    }

    // Construct from array
    pub fn  FromArr( arr: Arr< '_, T>) -> Self
    where
        T: Clone,
    {
        let     len = arr.Len();
        if len == 0 {
            return Self::New();
        }
        let     layout = Layout::array::< T>( len as usize).expect( "Capacity overflow");
        assert!(
            layout.size() > 0,
            "Zero-sized types unsupported in raw Buff"
        );
        // SAFETY: pointer, capacity, and initialized-element count are owned exclusively by `Buff`/`RawBuff` and checked before access or deallocation.
        let     ptr = unsafe { alloc( layout) as *mut T };
        if ptr.is_null() {
            std::alloc::handle_alloc_error( layout);
        }

        /// Tracks initialized buffer elements so unwinding drops only completed values.
        struct Guard< T>
        {
            ptr: *mut T,
            cap: u32,
            init: u32,
        }
        impl< T> Drop for Guard< T> {
            // Release owned resources and finish scoped cleanup
            fn  drop( &mut self)
            {
                for i in 0..self.init {
                    // SAFETY: pointer, capacity, and initialized-element count are owned exclusively by `Buff`/`RawBuff` and checked before access or deallocation.
                    unsafe {
                        ptr::drop_in_place( self.ptr.add( i as usize));
                    }
                }
                let     layout = Layout::array::< T>( self.cap as usize).unwrap();
                // SAFETY: pointer, capacity, and initialized-element count are owned exclusively by `Buff`/`RawBuff` and checked before access or deallocation.
                unsafe {
                    dealloc( self.ptr as *mut u8, layout);
                }
            }
        }
        let     mut guard = Guard {
            ptr,
            cap: len,
            init: 0,
        };
        for i in 0..len {
            // SAFETY: pointer, capacity, and initialized-element count are owned exclusively by `Buff`/`RawBuff` and checked before access or deallocation.
            unsafe {
                ptr::write( guard.ptr.add( i as usize), arr[i].clone());
            }
            guard.init += 1;
        }
        // SAFETY: pointer, capacity, and initialized-element count are owned exclusively by `Buff`/`RawBuff` and checked before access or deallocation.
        let     buff = unsafe { Self::FromRawParts( guard.ptr, guard.cap) };
        std::mem::forget( guard);
        buff
    }

    //---------------------------------------------------------------------------------------------
    // Accessors & Queries
    #[inline]
    pub const fn    Cap( &self) -> u32
    {
        self._Cap
    }
    #[inline]
    pub const fn    Size( &self) -> u32
    {
        self._Cap
    }
    #[inline]
    pub const fn    Len( &self) -> u32
    {
        self._Cap
    }
    #[inline]
    pub const fn    IsEmpty( &self) -> bool
    {
        self._Cap == 0
    }
    #[inline]
    pub fn  Arr( &self) -> Arr< '_, T> {
        Arr::New( self._Ptr, self._Cap)
    }
    #[inline]
    pub fn  MutArr( &mut self) -> MutArr< '_, T> {
        // SAFETY: pointer, capacity, and initialized-element count are owned exclusively by `Buff`/`RawBuff` and checked before access or deallocation.
        unsafe { MutArr::New( self._Ptr, self._Cap) }
    }

    // Borrow the buffer's initialized elements as bytes
    #[inline]
    pub fn  CastArr( &self) -> Arr< '_, u8>
    where
        T: bytemuck::Pod,
    {
        self.Arr().CastArr()
    }

    // Reinterpret the initialized elements through a borrowed POD view
    #[inline]
    pub fn  CastArrFrom< U: bytemuck::Pod>( &self) -> Arr< '_, U>
    where
        T: bytemuck::Pod,
    {
        self.Arr().CastArrFrom()
    }
    #[inline]
    pub const fn    USeg( &self) -> USeg
    {
        USeg::FromLen( self._Cap)
    }

    // Visit elements in forward order
    #[inline]
    pub fn  Traverse< F: FnMut( &T)>( &self, mut f: F)
    {
        self.USeg().Traverse( |i| f( &self[i]));
    }

    // Visit elements with exclusive access
    #[inline]
    pub fn  TraverseMut< F: FnMut( &mut T)>( &mut self, mut f: F)
    {
        let     useg = self.USeg();
        useg.Traverse( |i| f( &mut self[i]));
    }

    // Visit elements until the callback stops traversal
    #[inline]
    pub fn  Span< F: FnMut( &T) -> bool>( &self, mut f: F) -> bool
    {
        self.USeg().Span( |i| f( &self[i]))
    }

    // Transfer the selected entry to the caller
    #[inline]
    pub fn  Take( &mut self) -> Self
    {
        let     ptr = self._Ptr;
        let     cap = self._Cap;
        self._Ptr = ptr::NonNull::dangling().as_ptr();
        self._Cap = 0;
        // SAFETY: pointer, capacity, and initialized-element count are owned exclusively by `Buff`/`RawBuff` and checked before access or deallocation.
        unsafe { Self::FromRawParts( ptr, cap) }
    }

    // Transfer into raw parts
    #[inline]
    pub fn  IntoRawParts( mut self) -> ( *mut T, u32)
    {
        let     ptr = self._Ptr;
        let     cap = self._Cap;
        self._Ptr = ptr::NonNull::dangling().as_ptr();
        self._Cap = 0;
        ( ptr, cap)
    }

    // Drop initialized elements and release their storage
    pub fn  Destroy( &mut self, initialized_size: u32)
    {
        assert!(
            initialized_size <= self._Cap,
            "Cannot destroy more elements than capacity"
        );
        if self._Cap > 0 && !self._Ptr.is_null() {
            /// Retains raw allocation ownership until element destruction finishes.
            struct DeallocGuard< T> {
                ptr: *mut T,
                cap: u32,
            }
            impl< T> Drop for DeallocGuard< T> {
                // Release owned resources and finish scoped cleanup
                fn  drop( &mut self) {
                    let     layout = Layout::array::< T>( self.cap as usize).unwrap();
                    // SAFETY: pointer, capacity, and initialized-element count are owned exclusively by `Buff`/`RawBuff` and checked before access or deallocation.
                    unsafe {
                        dealloc( self.ptr as *mut u8, layout);
                    }
                }
            }
            let     _guard = DeallocGuard { ptr: self._Ptr, cap: self._Cap };
            let     ptr = self._Ptr;
            self._Ptr = ptr::NonNull::dangling().as_ptr();
            self._Cap = 0;
            if initialized_size > 0 {
                // SAFETY: pointer, capacity, and initialized-element count are owned exclusively by `Buff`/`RawBuff` and checked before access or deallocation.
                USeg::FromLen( initialized_size).Traverse( |i| unsafe {
                    ptr::drop_in_place( ptr.add( i as usize));
                });
            }
        }
    }

    // Transfer into stash
    #[inline]
    pub fn  IntoStash( self) -> crate::silo::Stash< T>
    {
        let     ( ptr, cap) = self.IntoRawParts();
        let     mut stash = crate::silo::Stash::WithCapacity( cap);
        // SAFETY: pointer, capacity, and initialized-element count are owned exclusively by `Buff`/`RawBuff` and checked before access or deallocation.
        USeg::FromLen( cap).Traverse( |i| unsafe {
            stash.Push( ptr::read( ptr.add( i as usize)));
        });
        if cap > 0 && !ptr.is_null() {
            let     layout = Layout::array::< T>( cap as usize).unwrap();
            // SAFETY: pointer, capacity, and initialized-element count are owned exclusively by `Buff`/`RawBuff` and checked before access or deallocation.
            unsafe {
                dealloc( ptr as *mut u8, layout);
            }
        }
        stash
    }

    // Move the indexed element out of owned storage
    #[inline]
    pub fn  ExtractAt( self, index: u32) -> T
    {
        assert!( index < self._Cap, "Index out of bounds");
        let     ( ptr, cap) = self.IntoRawParts();
        // SAFETY: pointer, capacity, and initialized-element count are owned exclusively by `Buff`/`RawBuff` and checked before access or deallocation.
        let     target = unsafe { ptr::read( ptr.add( index as usize)) };
        USeg::FromLen( cap).Traverse( |i| {
            if i != index {
                // SAFETY: pointer, capacity, and initialized-element count are owned exclusively by `Buff`/`RawBuff` and checked before access or deallocation.
                unsafe {
                    ptr::drop_in_place( ptr.add( i as usize));
                }
            }
        });
        if cap > 0 && !ptr.is_null() {
            let     layout = Layout::array::< T>( cap as usize).unwrap();
            // SAFETY: pointer, capacity, and initialized-element count are owned exclusively by `Buff`/`RawBuff` and checked before access or deallocation.
            unsafe {
                dealloc( ptr as *mut u8, layout);
            }
        }
        target
    }
}

//-------------------------------------------------------------------------------------------------

impl< T> Default for Buff< T> {
    // Construct the default Buff
    fn  default() -> Self
    {
        Self::New()
    }
}

//-------------------------------------------------------------------------------------------------

impl< T> Index< u32> for Buff< T> {
    type Output = T;
    #[inline]
    fn  index( &self, index: u32) -> &Self::Output
    {
        assert!( index < self._Cap, "Index out of bounds");
        self._Ptr.RefAt( index as usize)
    }
}

//-------------------------------------------------------------------------------------------------

impl< T> IndexMut< u32> for Buff< T> {
    #[inline]
    fn  index_mut( &mut self, index: u32) -> &mut Self::Output
    {
        assert!( index < self._Cap, "Index out of bounds");
        self._Ptr.MutRefAt( index as usize)
    }
}

//-------------------------------------------------------------------------------------------------

impl< T> Drop for Buff< T> {
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self)
    {
        self.Destroy( self._Cap);
    }
}

//-------------------------------------------------------------------------------------------------

#[macro_export]
macro_rules! Buff {
    () => {
        $crate::silo::buff::Buff::New()
    };
    ( $( $x:expr ),* ) => {
        {
            let     temp = core::mem::ManuallyDrop::new( [ $( $x ),* ]);
            // SAFETY: pointer, capacity, and initialized-element count are owned exclusively by `Buff`/`RawBuff` and checked before access or deallocation.
            $crate::silo::buff::Buff::FromDispenser( temp.len() as u32, |i| unsafe { core::ptr::read( &temp[i as usize]) })
        }
    };
    ( $( $x:expr ),+ , ) => {
        $crate::Buff![ $( $x ),* ]
    };
    ( $elem:expr ; $n:expr ) => {
        {
            let     count: u32 = ($n).try_into().expect( "Count must fit in u32");
            $crate::silo::buff::Buff::FromDispenser( count, |_| $elem.clone())
        }
    };
}

//-------------------------------------------------------------------------------------------------
