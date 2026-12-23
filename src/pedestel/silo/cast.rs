// cast.rs ---------------------------------------------------------------------------------------------------------------------

#![allow(clippy::not_unsafe_ptr_arg_deref)] // These traits are the raw-pointer safety boundary.
use crate::silo::arr::{Arr, MutArr};
use bytemuck::Pod;

// Low-level value, pointer, and POD byte conversions at Silo's raw-memory boundary.

//-----------------------------------------------------------------------------------------------------------------------------

/// Low-level bitwise value conversion requiring compatible layouts and valid destination bits.
pub trait ICastExt: Sized {
    /// Casts a value to another type, asserting size equivalence at runtime in debug mode.
    /// Acts as a postfix wrapper around std::mem::transmute.
    fn Cast<U>(self) -> U;
}

//-----------------------------------------------------------------------------------------------------------------------------

impl<T: Sized> ICastExt for T {
    // Reinterpret the value through the low-level cast boundary
    #[inline(always)]
    fn Cast<U>(self) -> U {
        debug_assert_eq!(
            std::mem::size_of::<T>(),
            std::mem::size_of::<U>(),
            "Cast size mismatch"
        );
        // SAFETY: `size_of::<T>() == size_of::<U>()` asserted above and `self` is forgotten below.
        let res = unsafe { std::mem::transmute_copy(&self) };
        std::mem::forget(self);
        res
    }
}

//-------------------------------------------------------------------------------------------------

/// Raw const-pointer conversion contract requiring the caller to ensure exclusive access.
pub trait IConstPtrMutRefExt<T: ?Sized> {
    // Mutable ref
    fn MutRef<'a>(self) -> &'a mut T;
}

//-----------------------------------------------------------------------------------------------------------------------------

impl<T: ?Sized> IConstPtrMutRefExt<T> for *const T {
    // Mutable ref
    #[inline(always)]
    #[allow(invalid_reference_casting)]
    fn MutRef<'a>(self) -> &'a mut T {
        // SAFETY: caller guarantees `self` is non-null, aligned, and uniquely borrowed for `'a`.
        unsafe { &mut *(self as *mut T) }
    }
}

//-------------------------------------------------------------------------------------------------
/// Converts a mutable raw pointer into a mutable reference.
pub trait IPtrRefExt<T: ?Sized> {
    // Mutable ref
    fn MutRef<'a>(self) -> &'a mut T;
}

//-----------------------------------------------------------------------------------------------------------------------------

impl<T: ?Sized> IPtrRefExt<T> for *mut T {
    // Mutable ref
    #[inline(always)]
    fn MutRef<'a>(self) -> &'a mut T {
        // SAFETY: caller guarantees `self` is non-null, aligned, and uniquely borrowed for `'a`.
        unsafe { &mut *self }
    }
}

//-----------------------------------------------------------------------------------------------------------------------------
/// Converts a raw const pointer into a shared reference.
pub trait IConstPtrRefExt<T: ?Sized> {
    // Borrow the value behind the raw pointer
    fn Ref<'a>(self) -> &'a T;
}

//-----------------------------------------------------------------------------------------------------------------------------

impl<T: ?Sized> IConstPtrRefExt<T> for *const T {
    // Borrow the value behind the raw pointer
    #[inline(always)]
    fn Ref<'a>(self) -> &'a T {
        // SAFETY: caller guarantees `self` is non-null, aligned, and valid for `'a`.
        unsafe { &*self }
    }
}

//-----------------------------------------------------------------------------------------------------------------------------

/// Accesses elements through a mutable raw pointer.
pub trait IPtrAtExt<T> {
    // Borrow the raw-pointer element at the requested index
    fn RefAt<'a>(self, index: usize) -> &'a T;

    // Borrow the raw-pointer element exclusively at the requested index
    fn MutRefAt<'a>(self, index: usize) -> &'a mut T;
}

//-----------------------------------------------------------------------------------------------------------------------------

impl<T> IPtrAtExt<T> for *mut T {
    // Borrow the raw-pointer element at the requested index
    #[inline(always)]
    fn RefAt<'a>(self, index: usize) -> &'a T {
        // SAFETY: caller guarantees `self.add(index)` is in-bounds and valid for `'a`.
        unsafe { &*self.add(index) }
    }

    // Borrow the raw-pointer element exclusively at the requested index
    #[inline(always)]
    fn MutRefAt<'a>(self, index: usize) -> &'a mut T {
        // SAFETY: caller guarantees `self.add(index)` is in-bounds and exclusively borrowed for `'a`.
        unsafe { &mut *self.add(index) }
    }
}

//-----------------------------------------------------------------------------------------------------------------------------

/// Accesses elements through a const raw pointer.
pub trait IConstPtrAtExt<T> {
    // Borrow the raw-pointer element at the requested index
    fn RefAt<'a>(self, index: usize) -> &'a T;
}

//-----------------------------------------------------------------------------------------------------------------------------

impl<T> IConstPtrAtExt<T> for *const T {
    // Borrow the raw-pointer element at the requested index
    #[inline(always)]
    fn RefAt<'a>(self, index: usize) -> &'a T {
        // SAFETY: caller guarantees `self.add(index)` is in-bounds and valid for `'a`.
        unsafe { &*self.add(index) }
    }
}

//-----------------------------------------------------------------------------------------------------------------------------

/// Converts raw pointers into slice views without raw unsafe blocks.
pub trait IAllocRawExt {
    // Allocate raw
    fn AllocRaw(self) -> *mut Self;
}

//-----------------------------------------------------------------------------------------------------------------------------

impl<T> IAllocRawExt for T {
    // Allocate raw
    #[inline(always)]
    fn AllocRaw(self) -> *mut Self {
        Box::into_raw(Box::new(self))
    }
}

//-----------------------------------------------------------------------------------------------------------------------------

/// Raw contiguous-memory conversion into shared Arr views with caller-managed validity.
pub trait IArrExt {
    // Borrow the representation as a contiguous byte view
    fn CastArr(&self) -> Arr<'_, u8>;

    // Borrow the representation as a view of POD elements of the requested type
    fn CastArrFrom<U: Pod>(&self) -> Arr<'_, U>;
}

//-----------------------------------------------------------------------------------------------------------------------------

/// Raw contiguous-memory conversion into exclusive MutArr views with caller-managed validity.
pub trait IMutArrExt {
    // Reinterpret POD elements as a checked writable view
    fn CastMutArr<U: Pod>(&mut self) -> MutArr<'_, U>;
}

//-------------------------------------------------------------------------------------------------
/// A generic fat pointer wrapper that erases lifetimes and mutability rules.
/// Use with extreme caution for work-stealing/parallel contexts where disjoint access is guaranteed.
#[derive(Copy, Clone)]
pub struct MutAliasPtr<T: ?Sized> {
    _Ptr: *const T,
}
impl<T: ?Sized> MutAliasPtr<T> {
    // Construct MutAliasPtr
    #[inline(always)]
    pub fn New(ptr: &T) -> Self {
        Self {
            // SAFETY: reinterprets `&T` as `*const T` with caller ensuring lifetime outlives `MutAliasPtr`.
            _Ptr: unsafe { std::mem::transmute_copy(&ptr) },
        }
    }

    // Construct mutable
    #[inline(always)]
    pub fn NewMut(ptr: &mut T) -> Self {
        Self {
            // SAFETY: reinterprets `&mut T` as `*const T` for scoped disjoint aliasing.
            _Ptr: unsafe { std::mem::transmute_copy(&ptr) },
        }
    }
    #[inline(always)]
    #[allow(invalid_reference_casting)]
    pub fn MutRef<'a>(&self) -> &'a mut T {
        // SAFETY: caller guarantees disjoint/exclusive access to `_Ptr` for `'a`.
        unsafe { &mut *(self._Ptr as *mut T) }
    }
    #[inline(always)]
    pub fn Ref<'a>(&self) -> &'a T {
        // SAFETY: caller guarantees `_Ptr` remains valid and initialized for `'a`.
        unsafe { &*self._Ptr }
    }
    #[inline(always)]
    pub fn AsPtr(&self) -> *const T {
        self._Ptr
    }
}
unsafe impl<T: ?Sized> Send for MutAliasPtr<T> {}
unsafe impl<T: ?Sized> Sync for MutAliasPtr<T> {}

//-----------------------------------------------------------------------------------------------------------------------------
