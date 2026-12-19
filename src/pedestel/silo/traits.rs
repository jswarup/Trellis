// traits.rs -------------------------------------------------------------------------------------------------------
use crate::silo::arr::{ Arr, MutArr };
use crate::silo::useg::USeg;

// Shared array access and exclusive mutable traversal contracts for Silo containers.

//-------------------------------------------------------------------------------------------------
/// Shared contiguous-array contract exposing a borrowed view and its element count.
/// Implementations provide the view and count for the default traversal operations.
/// Renamed from IContiguous, modeled directly from Trellis silo/arr.h and traits.h.
pub trait IArr< T> {
    fn  Arr( &self) -> Arr< '_, T>;
    fn  Len( &self) -> u32;
    #[inline]
    fn  Size( &self) -> u32
    {
        self.Len()
    }
    #[inline]
    fn  IsEmpty( &self) -> bool
    {
        self.Len() == 0
    }
    #[inline]
    fn  USeg( &self) -> USeg
    {
        USeg::FromLen( self.Len())
    }

    // Visit elements in forward order
    #[inline]
    fn  Traverse< F: FnMut( &T)>( &self, mut f: F)
    {
        let     arr = self.Arr();
        self.USeg().Traverse( |i| f( &arr[i]));
    }

    // Visit elements until the callback stops traversal
    #[inline]
    fn  Span< F: FnMut( &T) -> bool>( &self, mut f: F) -> bool
    {
        let     arr = self.Arr();
        self.USeg().Span( |i| f( &arr[i]))
    }

    // Visit elements in reverse order
    #[inline]
    fn  TraverseRev< F: FnMut( &T)>( &self, mut f: F)
    {
        let     arr = self.Arr();
        self.USeg().TraverseRev( |i| f( &arr[i]));
    }
}

//-------------------------------------------------------------------------------------------------
/// Extends shared array access with an exclusive borrow of the underlying elements.
/// Mutable traversal uses that borrow to visit the same contiguous storage in place.
pub trait IArrMut< T>: IArr< T> {
    fn  MutArr( &mut self) -> MutArr< '_, T>;

    // Visit elements with exclusive access
    #[inline]
    fn  TraverseMut< F: FnMut( &mut T)>( &mut self, mut f: F)
    {
        let     useg = self.USeg();
        let     mut arr = self.MutArr();
        useg.Traverse( |i| f( &mut arr[i]));
    }
}

//-------------------------------------------------------------------------------------------------
