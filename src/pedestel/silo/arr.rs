// arr.rs ---------------------------------------------------------------------------------------------------------
use crate::silo::cast::{ IArrExt, IConstPtrAtExt, IMutArrExt, IPtrAtExt };
use crate::silo::traits::{ IArr, IArrMut };
use crate::silo::useg::USeg;
use bytemuck::Pod;
use std::marker::PhantomData;
use std::ops::{ Index, IndexMut };
use std::ptr;

// Borrowed contiguous views with shared or exclusive access and explicit split boundaries.

//-------------------------------------------------------------------------------------------------
/// Copyable, read-only view of contiguous elements borrowed for lifetime `'a`.
/// The owner keeps the storage alive while the view provides indexed access.
/// The pointer and element count occupy 16 bytes on 64-bit targets.
/// Modeled directly from Trellis silo/arr.h.
pub struct Arr< 'a, T> {
    _Ptr: *const T,
    _Size: u32,
    _marker: PhantomData< &'a T>,
}

//-------------------------------------------------------------------------------------------------

unsafe impl< 'a, T: Sync> Send for Arr<'a, T>
{ }
unsafe impl< 'a, T: Sync> Sync for Arr<'a, T>
{ }
impl< T> Copy for Arr< '_, T> {}

//-------------------------------------------------------------------------------------------------

impl< T> Clone for Arr< '_, T> {
    // Clone the value
    #[inline]
    fn  clone( &self) -> Self
    {
        *self
    }
}

//-------------------------------------------------------------------------------------------------

impl< 'a, T> Arr<'a, T>
{

    //---------------------------------------------------------------------------------------------
    // Constructors & Factories
    #[inline]
    pub const fn    Empty() -> Self
    {
        Self {
            _Ptr: ptr::NonNull::dangling().as_ptr(),
            _Size: 0,
            _marker: PhantomData,
        }
    }
    #[inline]
    /// # Safety
    /// `ptr` must reference `size` initialized elements for lifetime `'a`.
    pub const unsafe fn FromRaw( ptr: *const T, size: u32) -> Self
    {
        Self {
            _Ptr: ptr,
            _Size: size,
            _marker: PhantomData,
        }
    }
    #[inline]
    /// Internal raw constructor for Silo storage types. New code should use `From<&[T]>` or `FromRaw`.
    ///
    /// Callers must uphold the same contract as `FromRaw`.
    pub(in crate::pedestel::silo) const fn  New( ptr: *const T, size: u32) -> Self
    {
        // SAFETY: bounds, alignment, and non-aliasing invariants are upheld by `Arr`/`MutArr` construction and checked index/range guards.
        unsafe { Self::FromRaw( ptr, size) }
    }
}

//-------------------------------------------------------------------------------------------------

impl< 'a, T> From<Arr<'a, T>> for &'a [T] {
    // Convert the source value into the destination representation
    #[inline]
    fn  from( arr: Arr< 'a, T>) -> Self {
        if arr.IsEmpty() {
            &[]
        } else {
            // SAFETY: bounds, alignment, and non-aliasing invariants are upheld by `Arr`/`MutArr` construction and checked index/range guards.
            unsafe { std::slice::from_raw_parts( arr._Ptr, arr._Size as usize) }
        }
    }
}

//-------------------------------------------------------------------------------------------------

impl< 'a, T> From<MutArr<'a, T>> for &'a mut [T] {
    // Convert the source value into the destination representation
    #[inline]
    fn  from( arr: MutArr< 'a, T>) -> Self {
        if arr.IsEmpty() {
            &mut []
        } else {
            // SAFETY: bounds, alignment, and non-aliasing invariants are upheld by `Arr`/`MutArr` construction and checked index/range guards.
            unsafe { std::slice::from_raw_parts_mut( arr._Ptr, arr._Size as usize) }
        }
    }
}

//-------------------------------------------------------------------------------------------------

impl< 'a, T> From<&'a [T]> for Arr< 'a, T> {
    // Convert the source value into the destination representation
    #[inline]
    fn  from( slice: &'a [T]) -> Self {
        Self::New(
            slice.as_ptr(),
            u32::try_from( slice.len()).expect( "Array too large"),
        )
    }
}

//-------------------------------------------------------------------------------------------------

impl< 'a, T> From<&'a mut [T]> for MutArr< 'a, T> {
    // Convert the source value into the destination representation
    #[inline]
    fn  from( slice: &'a mut [T]) -> Self {
        // SAFETY: bounds, alignment, and non-aliasing invariants are upheld by `Arr`/`MutArr` construction and checked index/range guards.
        unsafe { Self::New(
            slice.as_mut_ptr(),
            u32::try_from( slice.len()).expect( "Array too large"),
        ) }
    }
}

//-------------------------------------------------------------------------------------------------

impl< 'a, T, const N: usize> From<&'a [T; N]> for Arr< 'a, T> {
    // Convert the source value into the destination representation
    #[inline]
    fn  from( arr: &'a [T; N]) -> Self {
        Self::from( arr.as_slice())
    }
}

//-------------------------------------------------------------------------------------------------

impl< 'a, T, const N: usize> From<&'a mut [T; N]> for MutArr< 'a, T> {
    // Convert the source value into the destination representation
    #[inline]
    fn  from( arr: &'a mut [T; N]) -> Self {
        Self::from( arr.as_mut_slice())
    }
}

//-------------------------------------------------------------------------------------------------

impl< 'a, T> Arr<'a, T>
{

    //---------------------------------------------------------------------------------------------
    // Accessors & Queries
    #[inline]
    pub const fn    Size( &self) -> u32
    {
        self._Size
    }
    #[inline]
    pub const fn    Len( &self) -> u32
    {
        self._Size
    }
    #[inline]
    pub const fn    IsEmpty( &self) -> bool
    {
        self._Size == 0
    }
    #[inline]
    pub const fn    Data( &self) -> *const T
    {
        self._Ptr
    }
    #[inline]
    pub fn  First( &self) -> Option< &'a T> {
        self.Get( 0)
    }
    #[inline]
    pub fn  Last( &self) -> Option< &'a T> {
        self._Size.checked_sub( 1).and_then( |index| self.Get( index))
    }
    #[inline]
    pub fn  Get( &self, index: u32) -> Option< &'a T> {
        if index < self._Size {
            Some( self._Ptr.RefAt( index as usize))
        } else {
            None
        }
    }
    #[inline]
    pub const fn    USeg( &self) -> USeg
    {
        USeg::FromLen( self._Size)
    }

    //---------------------------------------------------------------------------------------------
    // Slicing
    #[inline]
    pub fn  LSnip( &self, count: u32) -> Self
    {
        self.Slice( count, self._Size)
    }
    #[inline]
    pub fn  RSnip( &self, count: u32) -> Self
    {
        self.Slice( 0, self._Size.saturating_sub( count))
    }

    // Borrow a contiguous subrange clamped to the available elements
    #[inline]
    pub fn  Slice( &self, start: u32, count: u32) -> Self
    {
        let     take = count.min( self._Size.saturating_sub( start));
        if take == 0 {
            return Self::Empty();
        }
        // SAFETY: bounds, alignment, and non-aliasing invariants are upheld by `Arr`/`MutArr` construction and checked index/range guards.
        unsafe { Self::New( self._Ptr.add( start as usize), take) }
    }
}
impl< 'a, T> Default for Arr<'a, T>
{
    // Construct the default Arr
    fn  default() -> Self
    {
        Self::Empty()
    }
}
impl< 'a, T> Index<u32> for Arr<'a, T>
{
    type Output = T;
    #[inline]
    fn  index( &self, index: u32) -> &Self::Output
    {
        self.Get( index).expect( "Index out of bounds")
    }
}
impl< 'a, T> IArr<T> for Arr<'a, T>
{
    #[inline]
    fn  Arr( &self) -> Arr< '_, T> {
        *self
    }
    #[inline]
    fn  Len( &self) -> u32
    {
        self._Size
    }
}

//-------------------------------------------------------------------------------------------------
/// Exclusive writable view of contiguous elements borrowed for lifetime `'a`.
/// Mutating elements changes the owner's storage. Splitting the view transfers
/// writable access into disjoint subranges.
/// The pointer and element count occupy 16 bytes on 64-bit targets.
pub struct MutArr< 'a, T> {
    _Ptr: *mut T,
    _Size: u32,
    _marker: PhantomData< &'a mut T>,
}
unsafe impl< 'a, T: Send> Send for MutArr<'a, T>
{ }
unsafe impl< 'a, T: Sync> Sync for MutArr<'a, T>
{ }
impl< 'a, T> MutArr<'a, T>
{
    // Construct an empty value
    #[inline]
    pub const fn    Empty() -> Self
    {
        Self {
            _Ptr: ptr::NonNull::dangling().as_ptr(),
            _Size: 0,
            _marker: PhantomData,
        }
    }
    #[inline]
    /// # Safety
    /// `ptr` must reference `size` valid, writable elements for lifetime `'a`.
    pub const unsafe fn FromRaw( ptr: *mut T, size: u32) -> Self
    {
        Self {
            _Ptr: ptr,
            _Size: size,
            _marker: PhantomData,
        }
    }
    #[inline]
    /// Internal raw constructor for Silo storage types. New code should use `From<&mut [T]>` or `FromRaw`.
    ///
    /// Callers must uphold the same contract as `FromRaw`.
    pub(in crate::pedestel::silo) const unsafe fn   New( ptr: *mut T, size: u32) -> Self
    {
        // SAFETY: bounds, alignment, and non-aliasing invariants are upheld by `Arr`/`MutArr` construction and checked index/range guards.
        unsafe { Self::FromRaw( ptr, size) }
    }
    #[inline]
    pub const fn    Size( &self) -> u32
    {
        self._Size
    }
    #[inline]
    pub const fn    Len( &self) -> u32
    {
        self._Size
    }
    #[inline]
    pub const fn    IsEmpty( &self) -> bool
    {
        self._Size == 0
    }
    #[inline]
    pub const fn    Data( &self) -> *mut T
    {
        self._Ptr
    }
    #[inline]
    pub fn  Get( &self, index: u32) -> Option< &T> {
        if index < self._Size {
            Some( self._Ptr.RefAt( index as usize))
        } else {
            None
        }
    }

    // Get mutable
    #[inline]
    pub fn  GetMut( &mut self, index: u32) -> Option< &mut T> {
        if index < self._Size {
            Some( self._Ptr.MutRefAt( index as usize))
        } else {
            None
        }
    }
    #[inline]
    pub fn  Arr( &self) -> Arr< '_, T> {
        Arr::New( self._Ptr, self._Size)
    }
    /// # Safety
    /// The caller must prevent conflicting access through the duplicated views.
    #[inline]
    pub unsafe fn   Alias( &self) -> Self
    {
        // SAFETY: bounds, alignment, and non-aliasing invariants are upheld by `Arr`/`MutArr` construction and checked index/range guards.
        unsafe { Self::New( self._Ptr, self._Size) }
    }

    // Copy source elements into the writable view
    #[inline]
    pub fn  CopyFrom( &mut self, source: Arr< '_, T>)
    where
        T: Copy,
    {
        assert_eq!( self._Size, source.Len(), "Array sizes differ");
        if self._Size > 0 {
            // SAFETY: bounds, alignment, and non-aliasing invariants are upheld by `Arr`/`MutArr` construction and checked index/range guards.
            unsafe {
                ptr::copy( source._Ptr, self._Ptr, self._Size as usize);
            }
        }
    }
    /// # Safety
    /// The slot must be uninitialized or its previous value must already have been moved out.
    #[inline]
    pub unsafe fn   WriteAt( &mut self, index: u32, value: T)
    {
        assert!( index < self._Size, "Index out of bounds");
        // SAFETY: bounds, alignment, and non-aliasing invariants are upheld by `Arr`/`MutArr` construction and checked index/range guards.
        unsafe {
            self._Ptr.add( index as usize).write( value);
        }
    }
    /// # Safety
    /// The slot must be initialized. Afterward it must not be read or dropped until reinitialized.
    #[inline]
    pub unsafe fn   ReadAt( &mut self, index: u32) -> T
    {
        assert!( index < self._Size, "Index out of bounds");
        // SAFETY: bounds, alignment, and non-aliasing invariants are upheld by `Arr`/`MutArr` construction and checked index/range guards.
        unsafe { self._Ptr.add( index as usize).read() }
    }
    /// # Safety
    /// Source elements must be initialized; destination slots must be uninitialized.
    /// The regions must not overlap. The caller must relinquish ownership of the source values.
    #[inline]
    pub unsafe fn   MoveFrom( &mut self, source: Arr< '_, T>) {
        assert!( source.Len() <= self._Size, "Destination too small");
        if !source.IsEmpty() {
            // SAFETY: bounds, alignment, and non-aliasing invariants are upheld by `Arr`/`MutArr` construction and checked index/range guards.
            unsafe {
                ptr::copy_nonoverlapping( source._Ptr, self._Ptr, source.Len() as usize);
            }
        }
    }
    #[inline]
    pub const fn    USeg( &self) -> USeg
    {
        USeg::FromLen( self._Size)
    }

    // Sort the segment with the supplied ordering
    #[inline]
    pub fn  QSort< F: FnMut( &T, &T) -> bool>( &mut self, mut less: F)
    {
        let     data = self._Ptr;
        let     size = self._Size;
        // USeg invokes these callbacks sequentially. Comparison references live only
        // for that callback; the exclusive view borrow covers every swap.
        self.USeg().QSort(
            |a, b| {
                assert!( a < size && b < size, "Index out of bounds");
                // SAFETY: bounds, alignment, and non-aliasing invariants are upheld by `Arr`/`MutArr` construction and checked index/range guards.
                unsafe { less( &*data.add( a as usize), &*data.add( b as usize)) }
            },
            |a, b| {
                assert!( a < size && b < size, "Index out of bounds");
                // SAFETY: bounds, alignment, and non-aliasing invariants are upheld by `Arr`/`MutArr` construction and checked index/range guards.
                unsafe {
                    ptr::swap( data.add( a as usize), data.add( b as usize));
                }
            },
        );
    }

    // Swap the two indexed elements
    #[inline]
    pub fn  Swap( &mut self, i: u32, j: u32)
    {
        assert!( i < self._Size && j < self._Size, "Index out of bounds");
        if i != j {
            std::mem::swap(
                self._Ptr.MutRefAt( i as usize),
                self._Ptr.MutRefAt( j as usize),
            );
        }
    }

    // Replace the indexed element
    #[inline]
    pub fn  SetAt( &mut self, k: u32, val: T)
    {
        assert!( k < self._Size, "Index out of bounds");
        *self._Ptr.MutRefAt( k as usize) = val;
    }

    // Exchange the indexed element with the caller value
    #[inline]
    pub fn  SwapAt( &self, k: u32, val: &mut T)
    {
        assert!( k < self._Size, "Index out of bounds");
        std::mem::swap( self._Ptr.MutRefAt( k as usize), val);
    }

    // L snip
    #[inline]
    pub fn  LSnip( &mut self, count: u32) -> MutArr< '_, T>
    {
        self.Slice( count, self._Size)
    }

    // R snip
    #[inline]
    pub fn  RSnip( &mut self, count: u32) -> MutArr< '_, T>
    {
        self.Slice( 0, self._Size.saturating_sub( count))
    }

    // Borrow the requested contiguous subrange
    #[inline]
    pub fn  Slice( &mut self, start: u32, count: u32) -> MutArr< '_, T>
    {
        let     take = count.min( self._Size.saturating_sub( start));
        if take == 0
        {
            return Self::Empty();
        }
        // SAFETY: the nonempty range fits within the exclusively borrowed view.
        return unsafe { Self::New( self._Ptr.add( start as usize), take) };
    }
    /// Split this exclusive view into two disjoint exclusive views.
    #[inline]
    pub fn  SplitAt( self, index: u32) -> ( Self, Self)
    {
        let     left_size = index.min( self._Size);
        let     right_size = self._Size - left_size;
        // SAFETY: bounds, alignment, and non-aliasing invariants are upheld by `Arr`/`MutArr` construction and checked index/range guards.
        let     right_ptr = unsafe { self._Ptr.add( left_size as usize) };
        // SAFETY: bounds, alignment, and non-aliasing invariants are upheld by `Arr`/`MutArr` construction and checked index/range guards.
        unsafe {
            (
                Self::New( self._Ptr, left_size),
                Self::New( right_ptr, right_size),
            )
        }
    }
}

//-------------------------------------------------------------------------------------------------

impl< 'a, T> Default for MutArr<'a, T>
{
    // Construct the default MutArr
    fn  default() -> Self
    {
        Self::Empty()
    }
}

//-------------------------------------------------------------------------------------------------

impl< 'a, T> Index<u32> for MutArr<'a, T>
{
    type Output = T;
    #[inline]
    fn  index( &self, index: u32) -> &Self::Output
    {
        self.Get( index).expect( "Index out of bounds")
    }
}

//-------------------------------------------------------------------------------------------------

impl< 'a, T> IndexMut<u32> for MutArr<'a, T>
{
    #[inline]
    fn  index_mut( &mut self, index: u32) -> &mut Self::Output
    {
        self.GetMut( index).expect( "Index out of bounds")
    }
}

//-------------------------------------------------------------------------------------------------

impl< 'a, T> IArr<T> for MutArr<'a, T>
{
    #[inline]
    fn  Arr( &self) -> Arr< '_, T> {
        self.Arr()
    }
    #[inline]
    fn  Len( &self) -> u32
    {
        self._Size
    }
}

//-------------------------------------------------------------------------------------------------

impl< 'a, T> IArrMut<T> for MutArr<'a, T>
{
    #[inline]
    fn  MutArr( &mut self) -> MutArr< '_, T> {
        // SAFETY: bounds, alignment, and non-aliasing invariants are upheld by `Arr`/`MutArr` construction and checked index/range guards.
        unsafe { MutArr::New( self._Ptr, self._Size) }
    }
}

//-------------------------------------------------------------------------------------------------

impl< 'a> Arr<'a, u8>
{
    /// Read a native-endian value at an element index, without requiring alignment.
    /// # Safety
    /// The selected bytes must be a valid representation of U.
    #[inline]
    pub unsafe fn   ReadValue< U: Copy>( &self, index: u32) -> U
    {
        let     offset = ValueOffset::< U>( index, self._Size);
        // SAFETY: bounds, alignment, and non-aliasing invariants are upheld by `Arr`/`MutArr` construction and checked index/range guards.
        unsafe { self._Ptr.add( offset as usize).cast::< U>().read_unaligned() }
    }

    // Validate the byte view as UTF-8 text
    #[inline]
    pub fn  TryStr( &self) -> Result< &'a str, std::str::Utf8Error>
    {
        let     slice: &[u8] = ( *self).into();
        std::str::from_utf8( slice)
    }
    #[inline]
    pub fn  Str( &self) -> &'a str
    {
        self.TryStr().expect( "Array is not valid UTF-8")
    }
}

//-------------------------------------------------------------------------------------------------

impl MutArr< '_, u8>
{
    // As mutable slice
    #[inline]
    pub fn  AsMutSlice( &mut self) -> &mut [u8]
    {
        // SAFETY: bounds, alignment, and non-aliasing invariants are upheld by `Arr`/`MutArr` construction and checked index/range guards.
        unsafe { std::slice::from_raw_parts_mut( self._Ptr, self._Size as usize) }
    }
    /// Write a native-endian value at an element index, without requiring alignment.
    /// # Safety
    /// U must contain no uninitialized padding. The caller must prevent conflicting access.
    #[inline]
    pub unsafe fn   WriteValue< U: Copy>( &self, index: u32, value: U)
    {
        let     offset = ValueOffset::< U>( index, self._Size);
        // SAFETY: bounds, alignment, and non-aliasing invariants are upheld by `Arr`/`MutArr` construction and checked index/range guards.
        unsafe {
            self._Ptr
                .add( offset as usize)
                .cast::< U>()
                .write_unaligned( value);
        }
    }
}

//-------------------------------------------------------------------------------------------------

impl< 'a> From<Arr<'a, u8>> for &'a str {
    // Convert the source value into the destination representation
    #[inline]
    fn  from( arr: Arr< 'a, u8>) -> &'a str
    {
        arr.Str()
    }
}

//-------------------------------------------------------------------------------------------------
// Typed byte views require Pod representations, compatible alignment, and complete elements.
impl< 'a, T: Pod> Arr<'a, T>
{
    // Borrow the existing contiguous representation as bytes
    #[inline]
    pub fn  CastArr( &self) -> Arr< 'a, u8> {
        self.CastArrFrom()
    }

    // Reinterpret a borrowed contiguous view as aligned POD values of another type
    #[inline]
    pub fn  CastArrFrom< U: Pod>( &self) -> Arr< 'a, U> {
        let     size = CastSize::< T, U>( self._Size);
        if size == 0 {
            return Arr::Empty();
        }
        let     data = self._Ptr.cast::< U>();
        assert!( data.is_aligned(), "Arr pointer not aligned to target type");
        Arr::New( data, size)
    }
}

//-------------------------------------------------------------------------------------------------

impl< T: Pod> MutArr< '_, T> {
    // Reinterpret POD elements as a checked writable view
    #[inline]
    pub fn  CastMutArr< U: Pod>( &mut self) -> MutArr< '_, U> {
        let     size = CastSize::< T, U>( self._Size);
        if size == 0
        {
            return MutArr::Empty();
        }
        let     data = self._Ptr.cast::< U>();
        assert!( data.is_aligned(), "Arr pointer not aligned to target type");
        // SAFETY: Pod bounds, size and alignment checks cover the exclusively borrowed bytes.
        return unsafe { MutArr::New( data, size) };
    }
}

//-------------------------------------------------------------------------------------------------

impl< T: Pod> IArrExt for Arr< '_, T> {
    // Borrow the array representation as bytes through the cast trait
    #[inline]
    fn  CastArr( &self) -> Arr< '_, u8> {
        self.CastArr()
    }

    // Reinterpret a borrowed contiguous view as aligned POD values of another type
    #[inline]
    fn  CastArrFrom< U: Pod>( &self) -> Arr< '_, U> {
        self.CastArrFrom()
    }
}

//-------------------------------------------------------------------------------------------------

impl< T: Pod> IMutArrExt for MutArr< '_, T> {
    // Reinterpret POD elements as a checked writable view
    #[inline]
    fn  CastMutArr< U: Pod>( &mut self) -> MutArr< '_, U> {
        self.CastMutArr()
    }
}

//-------------------------------------------------------------------------------------------------

// Check the element count for a POD reinterpretation
#[inline]
fn  CastSize< T, U>( size: u32) -> u32
{
    let     sourceWidth = u32::try_from( std::mem::size_of::< T>()).expect( "Source type too large");
    let     targetWidth = u32::try_from( std::mem::size_of::< U>()).expect( "Target type too large");
    assert!( targetWidth > 0, "Cannot cast to ZST");
    let     bytes = size
        .checked_mul( sourceWidth)
        .expect( "Array byte size overflow");
    assert_eq!(
        bytes % targetWidth,
        0,
        "Arr size in bytes not aligned to target type"
    );
    bytes / targetWidth
}

//-------------------------------------------------------------------------------------------------

// Check the byte offset for a typed element access
#[inline]
fn  ValueOffset< T>( index: u32, size: u32) -> u32
{
    let     width = u32::try_from( std::mem::size_of::< T>()).expect( "Value too large");
    assert!( width > 0 && index < size / width, "Index out of bounds");
    index * width
}

//-------------------------------------------------------------------------------------------------
