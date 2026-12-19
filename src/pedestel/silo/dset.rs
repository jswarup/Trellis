// dset.rs ---------------------------------------------------------------------------------------------------------
use crate::silo::stash::Stash;
use crate::silo::useg::USeg;

// Union-find storage with path compression and rank-based merging of disjoint groups.

//-------------------------------------------------------------------------------------------------
/// Owns contiguous parent and rank arrays for a growable union-find structure.
/// Uses path compression and union-by-rank to track disjoint groups.
/// Modeled directly from Trellis silo/dset.h and Kosh silo/disjoint_set.rs.
pub struct DisjointSet
{
    _Parent: Stash< u32>,
    _Rank: Stash< u8>,
}
impl DisjointSet
{

    //---------------------------------------------------------------------------------------------
    // Constructors & Factories
    pub const fn    New() -> Self
    {
        Self {
            _Parent: Stash::New(),
            _Rank: Stash::New(),
        }
    }

    // Construct with capacity
    pub fn  WithCapacity( capacity: u32) -> Self
    {
        let     mut dset = Self {
            _Parent: Stash::WithCapacity( capacity),
            _Rank: Stash::WithCapacity( capacity),
        };
        USeg::FromLen( capacity).Traverse( |i| {
            dset._Parent.Push( i);
            dset._Rank.Push( 0);
        });
        dset
    }

    //---------------------------------------------------------------------------------------------
    // Accessors & Queries
    #[inline]
    pub fn  Size( &self) -> u32
    {
        self._Parent.Size()
    }

    // Follow parent links to the set representative using shared access
    pub fn  FindConst( &self, elem: u32) -> u32
    {
        assert!( elem < self.Size(), "DisjointSet element out of bounds");
        let     mut curr = elem;
        while self._Parent[curr] != curr {
            curr = self._Parent[curr];
        }
        curr
    }

    // Find the entry matching the requested identifier
    pub fn  Find( &mut self, elem: u32) -> u32
    {
        assert!( elem < self.Size(), "DisjointSet element out of bounds");
        let     mut curr = elem;
        while self._Parent[curr] != curr {
            curr = self._Parent[curr];
        }
        let     root = curr;
        // Path compression
        let     mut node = elem;
        while self._Parent[node] != node {
            let     next = self._Parent[node];
            self._Parent[node] = root;
            node = next;
        }
        root
    }

    // Compute the union of the bounds or character classes
    pub fn  Union( &mut self, a: u32, b: u32) -> u32
    {
        let     root_a = self.Find( a);
        let     root_b = self.Find( b);
        if root_a == root_b {
            return root_a;
        }
        let     rank_a = self._Rank[root_a];
        let     rank_b = self._Rank[root_b];
        if rank_a < rank_b {
            self._Parent[root_a] = root_b;
            root_b
        } else if rank_a > rank_b {
            self._Parent[root_b] = root_a;
            root_a
        } else {
            self._Parent[root_b] = root_a;
            self._Rank[root_a] += 1;
            root_a
        }
    }

    // Check whether two elements share a disjoint-set representative
    pub fn  Same( &mut self, a: u32, b: u32) -> bool
    {
        self.Find( a) == self.Find( b)
    }

    // Grow the connectivity storage
    pub fn  Grow( &mut self, count: u32)
    {
        let     start = self.Size();
        self._Parent.Reserve( start + count);
        self._Rank.Reserve( start + count);
        USeg::WithLen( start, count).Traverse( |idx| {
            self._Parent.Push( idx);
            self._Rank.Push( 0);
        });
    }
}
impl Default for DisjointSet {
    // Construct the default DisjointSet
    fn  default() -> Self
    {
        Self::New()
    }
}

//-------------------------------------------------------------------------------------------------
