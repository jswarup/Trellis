// traits.rs -------------------------------------------------------------------------------------------------------
use crate::silo::arr::{ Arr, MutArr };
use crate::silo::stash::Stash;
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

    // Stop at the first match, including on borrowed subranges
    #[inline]
    fn  Any< F: FnMut( &T) -> bool>( &self, mut matches: F) -> bool
    {
        !self.Span( |item| !matches( item))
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
/// A small registry of unique keys in ascending order. Start with an empty Stash
/// and use InsertKey and RemoveKey for all structural changes. Borrowed values
/// cannot change keys. The caller owns any displaced value and its cleanup.
pub trait ISortedPairs< K: Ord, V>
{
    fn  FindKey( &self, key: &K) -> Result< u32, u32>;
    fn  Value( &self, key: &K) -> Option< &V>;
    fn  ValueMut( &mut self, key: &K) -> Option< &mut V>;
    fn  InsertKey( &mut self, key: K, value: V) -> Option< V>;
    fn  RemoveKey( &mut self, key: &K) -> Option< V>;
}

//-------------------------------------------------------------------------------------------------
impl< K: Ord, V> ISortedPairs< K, V> for Stash< ( K, V)>
{
    // Return the matching index or the insertion position
    fn  FindKey( &self, key: &K) -> Result< u32, u32>
    {
        self.USeg().BinarySearch( |i| self[i].0.cmp( key))
    }

    // Borrow a registered value
    fn  Value( &self, key: &K) -> Option< &V>
    {
        Some( &self[self.FindKey( key).ok()?].1)
    }

    // Borrow the value exclusively while keeping its key fixed
    fn  ValueMut( &mut self, key: &K) -> Option< &mut V>
    {
        let     index = self.FindKey( key).ok()?;
        Some( &mut self[index].1)
    }

    // Shift only the suffix after a new key
    fn  InsertKey( &mut self, key: K, value: V) -> Option< V>
    {
        let     index = match self.FindKey( &key) {
            Ok( at) => return Some( std::mem::replace( &mut self[at].1, value)),
            Err( at) => at,
        };
        let     count = self.Size();
        self.Push( ( key, value));
        let mut entries = self.MutArr();
        USeg::WithLen( index, count - index).TraverseRev( |at| entries.Swap( at, at + 1));
        None
    }

    // Close the gap in place and hand the removed value to the caller
    fn  RemoveKey( &mut self, key: &K) -> Option< V>
    {
        let     index = self.FindKey( key).ok()?;
        let     tail = USeg::WithLen( index, self.Size() - index - 1);
        let mut entries = self.MutArr();
        tail.Traverse( |at| entries.Swap( at, at + 1));
        self.Pop().map( |( _, value)| value)
    }
}

//-------------------------------------------------------------------------------------------------
