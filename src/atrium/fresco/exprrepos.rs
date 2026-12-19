// exprrepos.rs -----------------------------------------------------------------------------------
use crate::flux::{
    FieldExp, FieldImp, FluxError, IFluxExportSource, IFluxImportSource, IObjectImport,
};
use crate::fresco::{
    CondExpr, ExprReadError, ExprShard, ExprView, FuncExpr, ITermNode, K_MAX_TENSOR_RANK, LogicExpr, LogicOp, PolyExpr,
    PolyView, PowExpr, ProdExpr, RealExpr, ShapeError, SumExpr, TensorShape, Term, VarAttrib, VarExpr,
    VarKind,
};
use crate::silo::{Arr, Buff, Stash};
use crate::stalks::BinOp;
use core::any::Any;

// Own expression nodes and variable attributes, reuse equivalent nodes through interning,
// and stage repository changes for rollback and Flux import.

//-------------------------------------------------------------------------------------------------

/// Shared expression-node contract for cloning, type inspection, borrowed views, and Flux export.
pub trait BaseExpr: Any + IFluxExportSource + Send + Sync
{
    // Clone the value behind its boxed interface
    fn  CloneBox( &self) -> Box< dyn BaseExpr>;

    fn  Any( &self) -> &dyn Any;

    /// Extensions may expose an existing semantic kind; unknown extensions remain unsupported.
    fn View(&self) -> Option<ExprView<'_>>
    {
        return None;
    }
}

//-------------------------------------------------------------------------------------------------

impl Clone for Box< dyn BaseExpr>
{
    // Clone the value
    fn  clone( &self) -> Self
    { self.CloneBox() }
}

//-------------------------------------------------------------------------------------------------

#[derive( Default)]
pub enum ExprEntry
{
    #[default]
    Empty,
    Expr( Box< dyn BaseExpr>),
}

//-------------------------------------------------------------------------------------------------

impl Clone for ExprEntry
{
    // Clone the value
    fn  clone( &self) -> Self
    {
        match self
        {
            Self::Empty => Self::Empty,
            Self::Expr( expression) => Self::Expr( expression.clone()),
        }
    }
}

//-------------------------------------------------------------------------------------------------

impl IFluxExportSource for ExprEntry
{
    // Expose fields to the Flux export sink
    fn  FetchFieldExp< 'a>( &'a self, field: &mut FieldExp< 'a>)
    {
        match self
        {
            Self::Empty => *field = FieldExp::Null,
            Self::Expr( expression) => expression.FetchFieldExp( field),
        }
    }
}

//-------------------------------------------------------------------------------------------------

/// Stages imported node fields before constructing a concrete expression entry.
#[derive( Default)]
struct ExprNodeBuilder
{
    _Type:     String,
    _Value:    f64,
    _VarIndex: u32,
    _Poly:     PolyExpr,
    _Op:       LogicOp,
    _Left:     u32,
    _Right:    u32,
    _Cond:     u32,
    _IfTrue:   u32,
    _IfFalse:  u32,
    _Name:     String,
    _Arg:      u32,
}

// Construct an expression from the imported node fields
fn construct_expr_from_builder(b: ExprNodeBuilder) -> Option<ExprEntry>
{
    match b._Type.as_str()
    {
        "RealExpr" => Some( ExprEntry::Expr( Box::new( RealExpr::New( b._Value)))),
        "VarExpr" => Some( ExprEntry::Expr( Box::new( VarExpr::New( b._VarIndex)))),
        "SumExpr" =>
        {
            let     coSize = b._Poly.CommonSize();
            Some( ExprEntry::Expr( Box::new( SumExpr::New( b._Poly.IntoChildren(), coSize))))
        }
        "ProdExpr" =>
        {
            let     coSize = b._Poly.CommonSize();
            Some( ExprEntry::Expr( Box::new( ProdExpr::New( b._Poly.IntoChildren(), coSize))))
        }
        "PowExpr" =>
        {
            let     coSize = b._Poly.CommonSize();
            Some( ExprEntry::Expr( Box::new( PowExpr::New( b._Poly.IntoChildren(), coSize))))
        }
        "LogicExpr" =>
        {
            let isUnary = b._Right == u32::MAX;
            if ( b._Op == LogicOp::Not) != isUnary
            {
                return None;
            }
            Some( ExprEntry::Expr( Box::new( LogicExpr::New( b._Op, b._Left, b._Right))))
        }
        "CondExpr" => Some( ExprEntry::Expr( Box::new( CondExpr::New( b._Cond, b._IfTrue, b._IfFalse)))),
        "FuncExpr" => Some( ExprEntry::Expr( Box::new( FuncExpr::New( b._Name, b._Arg)))),
        _ => None,
    }
}

//-------------------------------------------------------------------------------------------------

/// Borrows an expression entry and publishes a validated node after its fields are imported.
struct ExprEntryImport<'a>
{
    _Target:  &'a mut ExprEntry,
    _Builder: ExprNodeBuilder,
}

impl IObjectImport for ExprEntryImport<'_>
{
    // Resolve an import destination for the named field
    fn Field(&mut self, key: &str) -> Result<FieldImp<'_>, FluxError>
    {
        let b = &mut self._Builder;
        return Ok(match key {
            "Type" => FieldImp::FluxSource(&mut b._Type),
            "_Value" => FieldImp::FluxSource(&mut b._Value),
            "_VarIndex" => FieldImp::FluxSource(&mut b._VarIndex),
            "_Poly" => FieldImp::FluxSource(&mut b._Poly),
            "_Op" => FieldImp::FluxSource(&mut b._Op),
            "_Left" => FieldImp::FluxSource(&mut b._Left),
            "_Right" => FieldImp::FluxSource(&mut b._Right),
            "_Cond" => FieldImp::FluxSource(&mut b._Cond),
            "_IfTrue" => FieldImp::FluxSource(&mut b._IfTrue),
            "_IfFalse" => FieldImp::FluxSource(&mut b._IfFalse),
            "_Name" => FieldImp::FluxSource(&mut b._Name),
            "_Arg" => FieldImp::FluxSource(&mut b._Arg),
            _ => return Err(FluxError::TypeMismatch),
        });
    }

    // Commit the staged state
    fn Commit(self: Box<Self>) -> Result<(), FluxError>
    {
        let Self { _Target: target,
                   _Builder: builder, } = *self;
        let entry = construct_expr_from_builder(builder).ok_or(FluxError::TypeMismatch)?;
        *target = entry;
        return Ok(());
    }
}

impl IFluxImportSource for ExprEntry
{
    // Expose writable fields to the Flux importer
    fn FetchFieldImp<'a>(&'a mut self, field: &mut FieldImp<'a>)
    {
        *field = FieldImp::Obj(Box::new(ExprEntryImport { _Target:  self,
                                                          _Builder: ExprNodeBuilder::default(), }));
    }
}

//-------------------------------------------------------------------------------------------------
/// Compact hash-to-expression-ID entry used to find an existing equivalent node.
#[derive( Clone, Copy, Debug, PartialEq, Eq)]
struct InternEntry
{
    _Hash: u64,
    _Id:   u32,
}

/// Snapshot of repository lengths used to roll back newly appended expression state.
#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExprCheckpoint
{
    _ExprCount:        u32,
    _VarCount:         u32,
    _SymbolIndexCount: u32,
    _InternCount:      u32,
}

impl ExprCheckpoint
{
    pub fn ExprCount( &self) -> u32
    {
        self._ExprCount
    }

    pub fn VarCount( &self) -> u32
    {
        self._VarCount
    }

    pub fn SymbolIndexCount( &self) -> u32
    {
        self._SymbolIndexCount
    }
}

//-------------------------------------------------------------------------------------------------

/// Scoped repository transaction that rolls back appended expressions, variables, and symbol
/// lookup state unless explicitly committed.
pub struct ExprTransaction< 'a>
{
    _Repos:      &'a mut ExprRepos,
    _Checkpoint: ExprCheckpoint,
    _Committed:  bool,
}

impl< 'a> ExprTransaction< 'a>
{
    #[inline]
    pub fn  Repos( &mut self) -> &mut ExprRepos
    {
        return self._Repos;
    }

    // Commit the staged state
    #[inline]
    pub fn  Commit( mut self)
    {
        self._Committed = true;
    }

    // Restore the repository to its checkpoint
    #[inline]
    pub fn  Rollback( mut self)
    {
        self._Committed = true;
        self._Repos.Rollback( self._Checkpoint);
    }
}

impl Drop for ExprTransaction< '_>
{
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self)
    {
        if !self._Committed
        {
            self._Repos.Rollback( self._Checkpoint);
        }
    }
}

//-------------------------------------------------------------------------------------------------

/// Owns expression nodes, variables, and lookup indexes behind stable repository IDs.
#[derive( Clone)]
pub struct ExprRepos
{
    _Exprs:       Stash< ExprEntry>,
    _VarAttribs:  Stash< VarAttrib>,
    _SymbolIndex: Stash< u32>,
    _InternIndex: Stash< InternEntry>,
}

//-------------------------------------------------------------------------------------------------

impl ExprRepos
{
    pub const K_MAX_TREE_DEPTH: u32 = 128;

    // Construct ExprRepos
    pub fn  New() -> Self
    {
        Self {
            _Exprs:       Stash::New(),
            _VarAttribs:  Stash::New(),
            _SymbolIndex: Stash::New(),
            _InternIndex: Stash::New(),
        }
    }

    // Capture repository and symbol-index sizes for later rollback
    pub fn  Checkpoint( &self) -> ExprCheckpoint
    {
        ExprCheckpoint {
            _ExprCount:        self._Exprs.Size(),
            _VarCount:         self._VarAttribs.Size(),
            _SymbolIndexCount: self._SymbolIndex.Size(),
            _InternCount:      self._InternIndex.Size(),
        }
    }

    // Restore the repository to its checkpoint
    pub fn  Rollback( &mut self, cp: ExprCheckpoint)
    {
        let     symbolChanged = self._VarAttribs.Size() != cp._VarCount
            || self._SymbolIndex.Size() != cp._SymbolIndexCount;
        let     internChanged = self._InternIndex.Size() != cp._InternCount
            || self._Exprs.Size() != cp._ExprCount;
        self._Exprs.Resize( cp._ExprCount, |_| ExprEntry::Empty);
        self._VarAttribs.Resize( cp._VarCount, |_| VarAttrib::New( String::new()));
        if symbolChanged
        {
            self.RebuildSymbolIndex();
        }
        if internChanged
        {
            self.FilterInternIndex( cp._ExprCount);
        }
    }

    // Begin transaction
    pub fn  BeginTransaction( &mut self) -> ExprTransaction< '_>
    {
        let     cp = self.Checkpoint();
        return ExprTransaction {
            _Repos:      self,
            _Checkpoint: cp,
            _Committed:  false,
        };
    }

    // Construct with transaction
    pub fn  WithTransaction< T, E, F>( &mut self, f: F) -> Result< T, E>
    where
        F: FnOnce( &mut Self) -> Result< T, E>,
    {
        let     mut tx = self.BeginTransaction();
        let     res = f( tx.Repos());
        if res.is_ok()
        {
            tx.Commit();
        }
        return res;
    }

    // Rebuild symbol index
    pub fn RebuildSymbolIndex( &mut self)
    {
        self._SymbolIndex.Clear();
        let varCount = self._VarAttribs.Size();
        let mut v = 0u32;
        while v < varCount
        {
            let name = self._VarAttribs[v].Name();
            let (slot, _) = Self::FindSymbolSlot( &self._VarAttribs, &self._SymbolIndex, name);
            Self::InsertSymbolAt( &mut self._SymbolIndex, slot, v);
            v += 1;
        }
    }

    pub fn  Size( &self) -> u32
    { self._Exprs.Size() }

    // Clone extension box
    pub(crate) fn CloneExtensionBox(&self, id: u32) -> Option<Box<dyn BaseExpr>>
    {
        if id >= self._Exprs.Size()
        {
            return None;
        }
        return match &self._Exprs[id]
        {
            ExprEntry::Empty => None,
            ExprEntry::Expr(expr) => Some(expr.CloneBox()),
        };
    }

    // Store an expression and return its repository ID
    pub fn  Store( &mut self, expression: Box< dyn BaseExpr>) -> u32
    {
        let     index = self.Size();
        self._Exprs.Push( ExprEntry::Expr( expression));
        index
    }

    // Create a variable expression
    pub fn VarCreate( &mut self, name: String, reuse: bool) -> u32
    {
        let (slot, found) = Self::FindSymbolSlot( &self._VarAttribs, &self._SymbolIndex, &name);
        let varIndex = if reuse && found
        {
            self._SymbolIndex[slot]
        }
        else
        {
            let newId = self._VarAttribs.Size();
            self._VarAttribs.Push( VarAttrib::New( name));
            if !found
            {
                Self::InsertSymbolAt( &mut self._SymbolIndex, slot, newId);
            }
            newId
        };
        self.Store( Box::new( VarExpr::New( varIndex)))
    }

    // Copy symbol index
    pub(crate) fn CopySymbolIndex( &self) -> Buff<u32>
    {
        return Buff::FromArr( self._SymbolIndex.Arr());
    }

    // Search the sorted symbol index for the exact variable name
    pub fn FindVarExact( &self, name: &str) -> u32
    {
        let (slot, found) = Self::FindSymbolSlot( &self._VarAttribs, &self._SymbolIndex, name);
        if found
        {
            return self._SymbolIndex[slot];
        }
        u32::MAX
    }

    // Resolve a variable name using the repository's name lookup rules
    pub fn  FindVar( &self, name: &str) -> u32
    {
        return Self::ResolveVarName( name, |key| self.FindVarExact( key));
    }

    // Resolve variable name
    pub(super) fn ResolveVarName( name: &str, lookup: impl Fn(&str) -> u32) -> u32
    {
        let     exact = lookup( name);
        if exact != u32::MAX
        {
            return exact;
        }
        if name.contains( "][")
        {
            let     normalized = name.replace( "][", ",");
            return lookup( &normalized);
        }
        u32::MAX
    }

    // Find symbol slot
    fn FindSymbolSlot(
        varAttribs: &Stash< VarAttrib>,
        symbolIndex: &Stash< u32>,
        name: &str,
    ) -> (u32, bool)
    {
        let mut low = 0u32;
        let mut high = symbolIndex.Size();
        while low < high
        {
            let mid = low + ( high - low) / 2;
            let candVarId = symbolIndex[mid];
            let candName = varAttribs[candVarId].Name();
            match candName.cmp( name)
            {
                core::cmp::Ordering::Equal => return (mid, true),
                core::cmp::Ordering::Less => low = mid + 1,
                core::cmp::Ordering::Greater => high = mid,
            }
        }
        (low, false)
    }

    // Insert the symbol at its sorted index position
    fn InsertSymbolAt( symbolIndex: &mut Stash< u32>, pos: u32, varId: u32)
    {
        symbolIndex.Push( varId);
        let mut i = symbolIndex.Size() - 1;
        while i > pos
        {
            symbolIndex[i] = symbolIndex[i - 1];
            i -= 1;
        }
        symbolIndex[pos] = varId;
    }

    // Insert symbol index
    fn InsertSymbolIndex( &mut self, varId: u32, name: &str)
    {
        let (slot, _) = Self::FindSymbolSlot( &self._VarAttribs, &self._SymbolIndex, name);
        Self::InsertSymbolAt( &mut self._SymbolIndex, slot, varId);
    }

    // Decode level coords
    fn  DecodeLevelCoords(
        shape: &TensorShape,
        level: usize,
        p: u32,
    ) -> [u32; K_MAX_TENSOR_RANK]
    {
        let     dims = shape.DimsArray();
        let     mut strides = [1u32; K_MAX_TENSOR_RANK];
        if level > 1
        {
            let     mut j = level - 1;
            while j > 0
            {
                strides[j - 1] = strides[j] * dims[j];
                j -= 1;
            }
        }
        let     mut coords = [0u32; K_MAX_TENSOR_RANK];
        let     mut rem = p;
        let     mut i = 0usize;
        while i < level
        {
            coords[i] = rem / strides[i];
            rem %= strides[i];
            i += 1;
        }
        coords
    }

    // Format sub variable name
    fn  FormatSubVarName(
        name: &str,
        shape: &TensorShape,
        level: usize,
        p: u32,
    ) -> String
    {
        let     coords = Self::DecodeLevelCoords( shape, level, p);
        if level == 1
        {
            return format!( "{}[{}]", name, coords[0]);
        }
        let     mut s = format!( "{}[{}", name, coords[0]);
        let     mut i = 1usize;
        while i < level
        {
            s.push_str( &format!( ",{}", coords[i]));
            i += 1;
        }
        s.push( ']');
        s
    }

    // Compute sub variable offset
    fn  ComputeSubVarOffset(
        shape: &TensorShape,
        level: usize,
        p: u32,
    ) -> u32
    {
        let     coords = Self::DecodeLevelCoords( shape, level, p);
        let     rootStrides = shape.Strides();
        let     mut offset = 0u32;
        let     mut i = 0usize;
        while i < level
        {
            offset += coords[i] * rootStrides[i];
            i += 1;
        }
        offset
    }

    // Locate the first scalar descendant of an aggregate variable
    fn  LeafSubVarStart( &self, aggrVarId: u32) -> u32
    {
        let     attr = self.VarAttrAt( aggrVarId);
        let     rank = attr.Shape().Rank();
        if rank <= 1
        {
            return aggrVarId + 1;
        }
        let     dims = attr.Shape().DimsArray();
        let     mut intermediateCount = 0u32;
        let     mut levelCount = 1u32;
        let     mut l = 0usize;
        while l < ( rank - 1) as usize
        {
            levelCount = levelCount.saturating_mul( dims[l]);
            intermediateCount = intermediateCount.saturating_add( levelCount);
            l += 1;
        }
        aggrVarId + 1 + intermediateCount
    }

    // Create a scalar variable expression
    pub fn ScalarVarCreate( &mut self, name: &str) -> Result< u32, ShapeError>
    {
        let (slot, found) = Self::FindSymbolSlot( &self._VarAttribs, &self._SymbolIndex, name);
        if found
        {
            return Err( ShapeError::DuplicateSymbol( name.to_string()));
        }
        let varId = self._VarAttribs.Size();
        self._VarAttribs.Push( VarAttrib::New( name.to_string()));
        Self::InsertSymbolAt( &mut self._SymbolIndex, slot, varId);
        Ok( varId)
    }

    // Create a vector variable expression
    pub fn  VectorVarCreate( &mut self, name: &str, len: u32) -> Result< u32, ShapeError>
    {
        let     shape = TensorShape::Vector( len)?;
        self.TensorVarCreate( name, shape)
    }

    // Create a matrix variable expression
    pub fn  MatrixVarCreate( &mut self, name: &str, rows: u32, cols: u32) -> Result< u32, ShapeError>
    {
        let     shape = TensorShape::Matrix( rows, cols)?;
        self.TensorVarCreate( name, shape)
    }

    // Validate tensor variable names
    fn  ValidateTensorVarNames(
        &self,
        name: &str,
        shape: &TensorShape,
        levelCounts: &[u32; K_MAX_TENSOR_RANK + 1],
    ) -> Result< (), ShapeError>
    {
        if self.FindVar( name) != u32::MAX
        {
            return Err( ShapeError::DuplicateSymbol( name.to_string()));
        }
        let     rank = shape.Rank() as usize;
        let     mut lev = 1usize;
        while lev <= rank
        {
            let     numAtLev = levelCounts[lev];
            let     mut p = 0u32;
            while p < numAtLev
            {
                let     subName = Self::FormatSubVarName( name, shape, lev, p);
                if self.FindVar( &subName) != u32::MAX
                {
                    return Err( ShapeError::DuplicateSymbol( subName));
                }
                p += 1;
            }
            lev += 1;
        }
        Ok( ())
    }

    // Create the indexed variable levels for a tensor
    fn  MaterializeTensorLevels(
        &mut self,
        name: &str,
        shape: &TensorShape,
        parentVarId: u32,
        levelCounts: &[u32; K_MAX_TENSOR_RANK + 1],
    ) -> Result< (), ShapeError>
    {
        let     rank = shape.Rank() as usize;
        let     dims = shape.DimsArray();
        let     mut levelStarts = [0u32; K_MAX_TENSOR_RANK + 1];
        levelStarts[0] = parentVarId;
        levelStarts[1] = parentVarId + 1;
        let     mut s = 1usize;
        while s < rank
        {
            levelStarts[s + 1] = levelStarts[s] + levelCounts[s];
            s += 1;
        }

        let     mut currLev = 1usize;
        while currLev <= rank
        {
            let     numAtLev = levelCounts[currLev];
            let     levShape = shape.SliceShape( currLev)?;
            let     isLeaf = currLev == rank;
            let     nextLevStart = if isLeaf { u32::MAX } else { levelStarts[currLev + 1] };
            let     dCurr = if isLeaf { 0 } else { dims[currLev] };

            let     mut p = 0u32;
            while p < numAtLev
            {
                let     subName = Self::FormatSubVarName( name, shape, currLev, p);
                let     subVarId = self._VarAttribs.Size();
                let     subOffset = Self::ComputeSubVarOffset( shape, currLev, p);
                let     childStart = if isLeaf { u32::MAX } else { nextLevStart + p * dCurr };

                let     mut subAttr = if isLeaf
                {
                    VarAttrib::SubVar( subName.clone(), parentVarId, subOffset)
                }
                else
                {
                    VarAttrib::SubTensorVar( subName.clone(), parentVarId, subOffset, levShape)
                };
                subAttr.SetSubVarStart( childStart);
                self._VarAttribs.Push( subAttr);
                self.InsertSymbolIndex( subVarId, &subName);
                p += 1;
            }
            currLev += 1;
        }
        Ok( ())
    }

    // Create a tensor variable expression
    pub fn  TensorVarCreate(
        &mut self,
        name: &str,
        shape: TensorShape,
    ) -> Result< u32, ShapeError>
    {
        let     rank = shape.Rank();
        if rank == 0
        {
            return Err( ShapeError::RankMismatch { expected: 1, actual: 0 });
        }
        let     dims = shape.DimsArray();
        let     mut levelCounts = [0u32; K_MAX_TENSOR_RANK + 1];
        levelCounts[0] = 1;
        let     mut l = 0usize;
        while l < rank as usize
        {
            levelCounts[l + 1] = levelCounts[l].checked_mul( dims[l]).ok_or( ShapeError::Overflow)?;
            l += 1;
        }

        self.ValidateTensorVarNames( name, &shape, &levelCounts)?;

        let     parentVarId = self._VarAttribs.Size();
        let     mut parentAttr = VarAttrib::WithShape( name.to_string(), shape);
        let     level1Start = parentVarId + 1;
        parentAttr.SetSubVarStart( level1Start);
        self._VarAttribs.Push( parentAttr);
        self.InsertSymbolIndex( parentVarId, name);

        self.MaterializeTensorLevels( name, &shape, parentVarId, &levelCounts)?;
        Ok( parentVarId)
    }

    // Resolve an indexed aggregate variable to its corresponding subvariable ID
    pub fn  SubVar( &self, parentVarId: u32, indices: Arr< '_, u32>) -> Result< u32, ShapeError>
    {
        if !self.IsValidVarId( parentVarId)
        {
            return Err( ShapeError::RankMismatch { expected: 1, actual: 0 });
        }
        let     attr = self.VarAttrAt( parentVarId);
        let     rank = attr.Shape().Rank() as usize;
        let     idxLen = indices.Size() as usize;
        if idxLen == 0
        {
            return Ok( parentVarId);
        }
        if idxLen > rank
        {
            return Err( ShapeError::RankMismatch {
                expected: rank as u32,
                actual:   idxLen as u32,
            });
        }

        let     idx0 = indices[0];
        let     dim0 = attr.Shape().Dim( 0);
        if idx0 >= dim0
        {
            return Err( ShapeError::IndexOutOfBounds {
                axis:  0,
                index: idx0,
                dim:   dim0,
            });
        }
        let     start = attr.SubVarStart();
        if start == u32::MAX
        {
            return Err( ShapeError::RankMismatch { expected: 1, actual: 0 });
        }
        let     childSubVar = start + idx0;

        if idxLen == 1
        {
            return Ok( childSubVar);
        }

        self.SubVar( childSubVar, indices.LSnip( 1))
    }

    // Resolve a flat index within an aggregate to its corresponding subvariable ID
    pub fn  SubVarLinear( &self, parentVarId: u32, flatIndex: u32) -> Result< u32, ShapeError>
    {
        if !self.IsValidVarId( parentVarId)
        {
            return Err( ShapeError::RankMismatch { expected: 1, actual: 0 });
        }
        let     attr = self.VarAttrAt( parentVarId);
        let     total = attr.Shape().TotalElements();
        if flatIndex >= total
        {
            return Err( ShapeError::LinearIndexOutOfBounds { index: flatIndex, total });
        }
        if attr.Shape().IsScalar() && flatIndex == 0
        {
            return Ok( parentVarId);
        }
        let     rootId = if attr.IsSubVar() { attr.AggrIndex() } else { parentVarId };
        let     leafStart = self.LeafSubVarStart( rootId);
        Ok( leafStart + attr.SubVarOffset() + flatIndex)
    }

    // Resolve the expression for a tensor subvariable
    pub fn  SubVarExpr( &mut self, parentVarId: u32, indices: Arr< '_, u32>) -> Result< u32, ShapeError>
    {
        let     subVarId = self.SubVar( parentVarId, indices)?;
        let     subAttr = self.VarAttrAt( subVarId);
        if !subAttr.Shape().IsScalar()
        {
            return Err( ShapeError::RankMismatch {
                expected: 0,
                actual:   subAttr.Shape().Rank(),
            });
        }
        Ok( self.Store( Box::new( VarExpr::New( subVarId))))
    }

    // Resolve a tensor subvariable expression by linear index
    pub fn  SubVarLinearExpr( &mut self, parentVarId: u32, flatIndex: u32) -> Result< u32, ShapeError>
    {
        let     subVarId = self.SubVarLinear( parentVarId, flatIndex)?;
        return Ok( self.Store( Box::new( VarExpr::New( subVarId))));
    }

    pub fn  SubVarShape( &self, varId: u32) -> &TensorShape
    {
        self.VarAttrAt( varId).Shape()
    }

    pub fn  IsSubVar( &self, varId: u32) -> bool
    {
        self.VarAttrAt( varId).IsSubVar()
    }

    pub fn  SubVarOffset( &self, varId: u32) -> u32
    {
        self.VarAttrAt( varId).SubVarOffset()
    }

    // Set variable dep expression
    pub fn  SetVarDepExpr( &mut self, varId: u32, depExpr: u32) -> Result< (), ShapeError>
    {
        if !self.IsValidVarId( varId)
        {
            return Err( ShapeError::IndexOutOfBounds {
                axis:  0,
                index: varId,
                dim:   self._VarAttribs.Size(),
            });
        }
        self._VarAttribs[varId].SetDepExpr( depExpr);
        return Ok( ());
    }

    /// Creates a named aggregate variable (`Vector(len)`) whose elements are named
    /// sub-variables (`SubVar`) laid out contiguously after `aggrVarId`.
    pub fn  AggregateVarCreate( &mut self, name: &str, memberNames: Arr< '_, String>) -> Result< u32, ShapeError>
    {
        let     len = memberNames.Size();
        let     shape = TensorShape::Vector( len)?;
        if self.FindVarExact( name) != u32::MAX
        {
            return Err( ShapeError::DuplicateSymbol( name.to_string()));
        }
        let     mut idx = 0u32;
        while idx < len
        {
            let     memberName = &memberNames[idx];
            if self.FindVarExact( memberName) != u32::MAX
            {
                return Err( ShapeError::DuplicateSymbol( memberName.clone()));
            }
            idx += 1;
        }

        let     aggrVarId = self._VarAttribs.Size();
        let     mut aggrAttr = VarAttrib::WithShape( name.to_string(), shape);
        aggrAttr.SetSubVarStart( aggrVarId + 1);
        self._VarAttribs.Push( aggrAttr);
        self.InsertSymbolIndex( aggrVarId, name);

        crate::silo::USeg::FromLen( len).Traverse( |i| {
            let     memberName = memberNames[i].clone();
            let     subVarId = self._VarAttribs.Size();
            let     subAttr = VarAttrib::SubVar( memberName.clone(), aggrVarId, i);
            self._VarAttribs.Push( subAttr);
            self.InsertSymbolIndex( subVarId, &memberName);
        });
        return Ok( aggrVarId);
    }

    // Create a real expression
    pub fn  RealCreate( &mut self, value: f64) -> u32
    {
        self.Store( Box::new( RealExpr::New( value)))
    }

    // Create a sum expression
    pub fn  SumCreate( &mut self, adds: Arr< '_, u32>, subs: Arr< '_, u32>) -> u32
    {
        self.Store( Box::new( SumExpr::New( Self::Join( adds, subs), adds.Size())))
    }

    // Create a add expression
    pub fn  AddCreate( &mut self, first: impl Into< u32>, second: impl Into< u32>) -> u32
    {
        let     children = [first.into(), second.into()];
        self.SumCreate( Arr::from( &children), Arr::Empty())
    }

    // Create a diff expression
    pub fn  DiffCreate( &mut self, first: impl Into< u32>, second: impl Into< u32>) -> u32
    {
        let     adds = [first.into()];
        let     subs = [second.into()];
        self.SumCreate( Arr::from( &adds), Arr::from( &subs))
    }

    // Create a prod expression
    pub fn  ProdCreate( &mut self, numers: Arr< '_, u32>, denoms: Arr< '_, u32>) -> u32
    {
        self.Store( Box::new( ProdExpr::New( Self::Join( numers, denoms), numers.Size())))
    }

    // Create a mult expression
    pub fn  MultCreate( &mut self, first: impl Into< u32>, second: impl Into< u32>) -> u32
    {
        let     children = [first.into(), second.into()];
        self.ProdCreate( Arr::from( &children), Arr::Empty())
    }

    // Create a div expression
    pub fn  DivCreate( &mut self, first: impl Into< u32>, second: impl Into< u32>) -> u32
    {
        let     numers = [first.into()];
        let     denoms = [second.into()];
        self.ProdCreate( Arr::from( &numers), Arr::from( &denoms))
    }

    // Create a power expression
    pub fn  PowCreate( &mut self, bases: Arr< '_, u32>, exps: Arr< '_, u32>) -> u32
    {
        self.Store( Box::new( PowExpr::New( Self::Join( bases, exps), bases.Size())))
    }

    // Create a power expression
    pub fn  PowerCreate( &mut self, base: impl Into< u32>, exp: impl Into< u32>) -> u32
    {
        let     bases = [base.into()];
        let     exps = [exp.into()];
        self.PowCreate( Arr::from( &bases), Arr::from( &exps))
    }

    // Create a logic expression
    pub fn  LogicCreate( &mut self, op: LogicOp, left: impl Into< u32>, right: impl Into< u32>) -> u32
    {
        self.Store( Box::new( LogicExpr::New( op, left, right)))
    }

    // Create a logic unary expression
    pub fn  LogicUnaryCreate( &mut self, op: LogicOp, operand: impl Into< u32>) -> u32
    {
        self.Store( Box::new( LogicExpr::Unary( op, operand)))
    }

    // Create a cond expression
    pub fn  CondCreate( &mut self, cond: impl Into< u32>, ifTrue: impl Into< u32>, ifFalse: impl Into< u32>) -> u32
    {
        self.Store( Box::new( CondExpr::New( cond, ifTrue, ifFalse)))
    }

    // Create a func expression
    pub fn  FuncCreate( &mut self, name: String, arg: impl Into< u32>) -> u32
    {
        self.Store( Box::new( FuncExpr::New( name, arg)))
    }

    // Intern index size
    pub fn InternIndexSize(&self) -> u32
    {
        return self._InternIndex.Size();
    }

    // Filter intern index
    fn FilterInternIndex(&mut self, maxId: u32)
    {
        let len = self._InternIndex.Size();
        let mut write = 0u32;
        let mut read = 0u32;
        while read < len
        {
            let entry = self._InternIndex[read];
            if entry._Id < maxId
            {
                self._InternIndex[write] = entry;
                write += 1;
            }
            read += 1;
        }
        self._InternIndex.Resize(write, |_| InternEntry { _Hash: 0, _Id: u32::MAX });
    }

    // Find intern range start
    fn FindInternRangeStart(&self, hash: u64) -> u32
    {
        let mut low = 0u32;
        let mut high = self._InternIndex.Size();
        while low < high
        {
            let mid = low + (high - low) / 2;
            if self._InternIndex[mid]._Hash < hash
            {
                low = mid + 1;
            }
            else
            {
                high = mid;
            }
        }
        return low;
    }

    // Insert the intern entry at its sorted index position
    fn InsertInternAt(&mut self, slot: u32, entry: InternEntry)
    {
        let len = self._InternIndex.Size();
        self._InternIndex.Push(entry);
        let mut i = len;
        while i > slot
        {
            self._InternIndex[i] = self._InternIndex[i - 1];
            i -= 1;
        }
        self._InternIndex[slot] = entry;
    }

    // Search the matching hash range for an equivalent interned expression
    fn LookupInternWithHash(&self, hash: u64, target: &ExprView<'_>) -> (u32, u32)
    {
        let start = self.FindInternRangeStart(hash);
        let len = self._InternIndex.Size();
        let mut i = start;
        while i < len && self._InternIndex[i]._Hash == hash
        {
            let candId = self._InternIndex[i]._Id;
            if let Ok(candView) = self.Inspect(candId)
                && ExprViewsStructurallyEqual(&candView, target)
            {
                return (i, candId);
            }
            i += 1;
        }
        return (i, u32::MAX);
    }

    // Intern or store with hash
    pub(crate) fn InternOrStoreWithHash<F>(
        &mut self,
        hash: u64,
        target: &ExprView<'_>,
        build: F,
    ) -> u32
    where
        F: FnOnce(&mut Self) -> u32,
    {
        let (insertSlot, existing) = self.LookupInternWithHash(hash, target);
        if existing != u32::MAX
        {
            return existing;
        }
        let newId = build(self);
        self.InsertInternAt(insertSlot, InternEntry { _Hash: hash, _Id: newId });
        return newId;
    }

    // Validate children
    fn ValidateChildren(&self, children: Arr<'_, u32>) -> Result<(), &'static str>
    {
        let mut i = 0u32;
        while i < children.Size()
        {
            if !self.IsValidExprId(children[i])
            {
                return Err("Child expression ID out of bounds");
            }
            i += 1;
        }
        return Ok(());
    }

    // Create an interned real expression
    pub fn InternRealCreate(&mut self, value: f64) -> u32
    {
        let view = ExprView::Real(value);
        let hash = HashExprView(&view);
        return self.InternOrStoreWithHash(hash, &view, |r| r.RealCreate(value));
    }

    // Create an interned variable ref expression
    pub fn InternVarRefCreate(&mut self, varIndex: u32) -> Result<u32, &'static str>
    {
        if !self.IsValidVarId(varIndex)
        {
            return Err("Variable index out of bounds");
        }
        let view = ExprView::Var(varIndex);
        let hash = HashExprView(&view);
        return Ok(self.InternOrStoreWithHash(hash, &view, |r| {
            r.Store(Box::new(VarExpr::New(varIndex)))
        }));
    }

    // Create an interned sum expression
    pub fn InternSumCreate(
        &mut self,
        adds: Arr<'_, u32>,
        subs: Arr<'_, u32>,
    ) -> Result<u32, &'static str>
    {
        self.ValidateChildren(adds)?;
        self.ValidateChildren(subs)?;
        let joined = Self::Join(adds, subs);
        let coSize = adds.Size();
        let polyView = PolyView::FromParts(joined.Arr(), coSize);
        let view = ExprView::Sum(polyView);
        let hash = HashExprView(&view);
        let (insertSlot, existing) = self.LookupInternWithHash(hash, &view);
        if existing != u32::MAX
        {
            return Ok( existing);
        }
        let newId = self.Store(Box::new(SumExpr::New(joined, coSize)));
        self.InsertInternAt(insertSlot, InternEntry { _Hash: hash, _Id: newId });
        return Ok(newId);
    }

    // Create an interned add expression
    pub fn InternAddCreate(
        &mut self,
        first: impl Into<u32>,
        second: impl Into<u32>,
    ) -> Result<u32, &'static str>
    {
        let children = [first.into(), second.into()];
        return self.InternSumCreate(Arr::from(&children), Arr::Empty());
    }

    // Create an interned diff expression
    pub fn InternDiffCreate(
        &mut self,
        first: impl Into<u32>,
        second: impl Into<u32>,
    ) -> Result<u32, &'static str>
    {
        let adds = [first.into()];
        let subs = [second.into()];
        return self.InternSumCreate(Arr::from(&adds), Arr::from(&subs));
    }

    // Create an interned prod expression
    pub fn InternProdCreate(
        &mut self,
        numers: Arr<'_, u32>,
        denoms: Arr<'_, u32>,
    ) -> Result<u32, &'static str>
    {
        self.ValidateChildren(numers)?;
        self.ValidateChildren(denoms)?;
        let joined = Self::Join(numers, denoms);
        let coSize = numers.Size();
        let polyView = PolyView::FromParts(joined.Arr(), coSize);
        let view = ExprView::Prod(polyView);
        let hash = HashExprView(&view);
        let (insertSlot, existing) = self.LookupInternWithHash(hash, &view);
        if existing != u32::MAX
        {
            return Ok( existing);
        }
        let newId = self.Store(Box::new(ProdExpr::New(joined, coSize)));
        self.InsertInternAt(insertSlot, InternEntry { _Hash: hash, _Id: newId });
        return Ok(newId);
    }

    // Create an interned mult expression
    pub fn InternMultCreate(
        &mut self,
        first: impl Into<u32>,
        second: impl Into<u32>,
    ) -> Result<u32, &'static str>
    {
        let children = [first.into(), second.into()];
        return self.InternProdCreate(Arr::from(&children), Arr::Empty());
    }

    // Create an interned div expression
    pub fn InternDivCreate(
        &mut self,
        first: impl Into<u32>,
        second: impl Into<u32>,
    ) -> Result<u32, &'static str>
    {
        let numers = [first.into()];
        let denoms = [second.into()];
        return self.InternProdCreate(Arr::from(&numers), Arr::from(&denoms));
    }

    // Create an interned power expression
    pub fn InternPowCreate(
        &mut self,
        bases: Arr<'_, u32>,
        exps: Arr<'_, u32>,
    ) -> Result<u32, &'static str>
    {
        self.ValidateChildren(bases)?;
        self.ValidateChildren(exps)?;
        let joined = Self::Join(bases, exps);
        let coSize = bases.Size();
        let polyView = PolyView::FromParts(joined.Arr(), coSize);
        let view = ExprView::Pow(polyView);
        let hash = HashExprView(&view);
        let (insertSlot, existing) = self.LookupInternWithHash(hash, &view);
        if existing != u32::MAX
        {
            return Ok( existing);
        }
        let newId = self.Store(Box::new(PowExpr::New(joined, coSize)));
        self.InsertInternAt(insertSlot, InternEntry { _Hash: hash, _Id: newId });
        return Ok(newId);
    }

    // Create an interned power expression
    pub fn InternPowerCreate(
        &mut self,
        base: impl Into<u32>,
        exp: impl Into<u32>,
    ) -> Result<u32, &'static str>
    {
        let bases = [base.into()];
        let exps = [exp.into()];
        return self.InternPowCreate(Arr::from(&bases), Arr::from(&exps));
    }

    // Create an interned func expression
    pub fn InternFuncCreate(
        &mut self,
        name: String,
        arg: impl Into<u32>,
    ) -> Result<u32, &'static str>
    {
        let argId = arg.into();
        if !self.IsValidExprId(argId)
        {
            return Err("Function argument expression ID out of bounds");
        }
        let view = ExprView::Func { name: &name, arg: argId };
        let hash = HashExprView(&view);
        let (insertSlot, existing) = self.LookupInternWithHash(hash, &view);
        if existing != u32::MAX
        {
            return Ok( existing);
        }
        let newId = self.FuncCreate(name, argId);
        self.InsertInternAt(insertSlot, InternEntry { _Hash: hash, _Id: newId });
        return Ok(newId);
    }

    // Create an interned cond expression
    pub fn InternCondCreate(
        &mut self,
        cond: impl Into<u32>,
        ifTrue: impl Into<u32>,
        ifFalse: impl Into<u32>,
    ) -> Result<u32, &'static str>
    {
        let c = cond.into();
        let t = ifTrue.into();
        let f = ifFalse.into();
        if !self.IsValidExprId(c) || !self.IsValidExprId(t) || !self.IsValidExprId(f)
        {
            return Err("Conditional operand expression ID out of bounds");
        }
        let view = ExprView::Cond { condition: c, ifTrue: t, ifFalse: f };
        let hash = HashExprView(&view);
        return Ok(self.InternOrStoreWithHash(hash, &view, |r| r.CondCreate(c, t, f)));
    }

    // Create an interned logic expression
    pub fn InternLogicCreate(
        &mut self,
        op: LogicOp,
        left: impl Into<u32>,
        right: impl Into<u32>,
    ) -> Result<u32, &'static str>
    {
        if op == LogicOp::Not
        {
            return Err("Binary logic operation cannot be Not");
        }
        let l = left.into();
        let r = right.into();
        if !self.IsValidExprId(l) || !self.IsValidExprId(r)
        {
            return Err("Logic operand expression ID out of bounds");
        }
        let view = ExprView::Logic { op, left: l, right: r };
        let hash = HashExprView(&view);
        return Ok(self.InternOrStoreWithHash(hash, &view, |repo| repo.LogicCreate(op, l, r)));
    }

    // Create an interned logic unary expression
    pub fn InternLogicUnaryCreate(
        &mut self,
        op: LogicOp,
        operand: impl Into<u32>,
    ) -> Result<u32, &'static str>
    {
        if op != LogicOp::Not
        {
            return Err("Unary logic operation must be Not");
        }
        let l = operand.into();
        if !self.IsValidExprId(l)
        {
            return Err("Logic operand expression ID out of bounds");
        }
        let view = ExprView::Logic { op, left: l, right: u32::MAX };
        let hash = HashExprView(&view);
        return Ok(self.InternOrStoreWithHash(hash, &view, |repo| repo.LogicUnaryCreate(op, l)));
    }

    // Parse expression
    pub fn  ParseExpr( &mut self, text: &str) -> Result< u32, String>
    {
        ExprShard::Parse( self, text)
    }

    pub fn  SzVar( &self) -> u32
    { self._VarAttribs.Size() }

    pub fn  At< T: BaseExpr>( &self, index: u32) -> &T
    {
        match &self._Exprs[index]
        {
            ExprEntry::Expr( expression) => expression.Any().downcast_ref::< T>()
                .expect( "Expression type mismatch"),
            ExprEntry::Empty => panic!( "Empty expression entry"),
        }
    }

    // Resolve the variable name at the requested index
    pub fn  VarNameAt( &self, index: impl Into< u32>) -> &str
    {
        self._VarAttribs[index.into()].Name()
    }

    // Resolve variable attributes at the requested index
    pub fn  VarAttrAt( &self, index: impl Into< u32>) -> &VarAttrib
    {
        &self._VarAttribs[index.into()]
    }

    // Set variable kind
    pub fn  SetVarKind(
        &mut self,
        varIndex: impl Into< u32>,
        kind: VarKind,
        enabled: bool,
    ) -> Result< (), &'static str>
    {
        let     idx = varIndex.into();
        if idx >= self._VarAttribs.Size()
        {
            return Err( "Variable index out of bounds");
        }
        self._VarAttribs[idx].SetBit( kind, enabled);
        Ok(())
    }

    pub fn  IsValidExprId( &self, id: u32) -> bool
    { id < self._Exprs.Size() }

    pub fn  IsValidVarId( &self, id: u32) -> bool
    { id < self._VarAttribs.Size() }

    /// Looks up a node without allocating, cloning it, or exposing its concrete storage type.
    pub fn Inspect(&self, id: u32) -> Result<ExprView<'_>, ExprReadError>
    {
        let Some(entry) = self._Exprs.Arr().Get(id) else {
            return Err(ExprReadError::InvalidId(id));
        };
        return match entry {
            ExprEntry::Empty => Err(ExprReadError::EmptyNode(id)),
            ExprEntry::Expr(expression) => expression.View().ok_or(ExprReadError::UnsupportedNode(id)),
        };
    }

    // Try to resolve the requested repository entry
    pub fn  TryAt< T: BaseExpr>( &self, index: u32) -> Option< &T>
    {
        if index >= self._Exprs.Size()
        {
            return None;
        }
        match &self._Exprs[index]
        {
            ExprEntry::Expr( expression) => expression.Any().downcast_ref::< T>(),
            ExprEntry::Empty => None,
        }
    }

    // Create a checked power expression
    pub fn  CheckedPowerCreate(
        &mut self,
        base: impl Into< u32>,
        exp: impl Into< u32>,
    ) -> Result< u32, &'static str>
    {
        let     b = base.into();
        let     e = exp.into();
        if !self.IsValidExprId( b) || !self.IsValidExprId( e)
        {
            return Err( "Power operand expression ID out of bounds");
        }
        Ok( self.PowerCreate( b, e))
    }

    // Create a checked logic expression
    pub fn  CheckedLogicCreate(
        &mut self,
        op: LogicOp,
        left: impl Into< u32>,
        right: impl Into< u32>,
    ) -> Result< u32, &'static str>
    {
        if op == LogicOp::Not
        {
            return Err( "Binary logic operation cannot be Not");
        }
        let     l = left.into();
        let     r = right.into();
        if !self.IsValidExprId( l) || !self.IsValidExprId( r)
        {
            return Err( "Logic operand expression ID out of bounds");
        }
        Ok( self.LogicCreate( op, l, r))
    }

    // Create a checked logic unary expression
    pub fn  CheckedLogicUnaryCreate(
        &mut self,
        op: LogicOp,
        operand: impl Into< u32>,
    ) -> Result< u32, &'static str>
    {
        if op != LogicOp::Not
        {
            return Err( "Unary logic operation must be Not");
        }
        let     o = operand.into();
        if !self.IsValidExprId( o)
        {
            return Err( "Logic unary operand expression ID out of bounds");
        }
        Ok( self.LogicUnaryCreate( op, o))
    }

    // Create a checked cond expression
    pub fn  CheckedCondCreate(
        &mut self,
        cond: impl Into< u32>,
        ifTrue: impl Into< u32>,
        ifFalse: impl Into< u32>,
    ) -> Result< u32, &'static str>
    {
        let     c = cond.into();
        let     t = ifTrue.into();
        let     f = ifFalse.into();
        if !self.IsValidExprId( c) || !self.IsValidExprId( t) || !self.IsValidExprId( f)
        {
            return Err( "Conditional operand expression ID out of bounds");
        }
        Ok( self.CondCreate( c, t, f))
    }

    // Create a checked func expression
    pub fn  CheckedFuncCreate(
        &mut self,
        name: String,
        arg: impl Into< u32>,
    ) -> Result< u32, &'static str>
    {
        if name.is_empty()
        {
            return Err( "Function name cannot be empty");
        }
        let     a = arg.into();
        if !self.IsValidExprId( a)
        {
            return Err( "Function argument expression ID out of bounds");
        }
        Ok( self.FuncCreate( name, a))
    }

    // Post term tree
    pub fn  PostTermTree( &mut self, root: &dyn ITermNode) -> u32
    {
        let     mut expressions = Stash::New();
        Self::TraverseTree( self, root, 0, &mut expressions);
        expressions.Pop().expect( "Term tree did not produce an expression")
    }

    //---------------------------------------------------------------------------------------------

    // Join algebraic operands in the repository
    fn  Join( first: Arr< '_, u32>, second: Arr< '_, u32>) -> Buff< u32>
    {
        let     mut children = Stash::WithCapacity( first.Size() + second.Size());
        first.USeg().Traverse( |index| children.Push( first[index]));
        second.USeg().Traverse( |index| children.Push( second[index]));
        children.IntoBuff()
    }

    // Collect additive
    fn  CollectAdditive(
        repos: &mut Self,
        node: &dyn ITermNode,
        depth: u32,
        isPositive: bool,
        posTerms: &mut Stash< u32>,
        negTerms: &mut Stash< u32>,
    )
    {
        assert!( depth < Self::K_MAX_TREE_DEPTH, "Term tree nesting exceeds maximum supported depth");
        match node.Op()
        {
            BinOp::Sum =>
            {
                Self::CollectAdditive( repos, node.Child( 0), depth + 1, isPositive, posTerms, negTerms);
                Self::CollectAdditive( repos, node.Child( 1), depth + 1, isPositive, posTerms, negTerms);
            }
            BinOp::Sub =>
            {
                Self::CollectAdditive( repos, node.Child( 0), depth + 1, isPositive, posTerms, negTerms);
                Self::CollectAdditive( repos, node.Child( 1), depth + 1, !isPositive, posTerms, negTerms);
            }
            _ =>
            {
                let     mut exprs = Stash::New();
                Self::TraverseTree( repos, node, depth + 1, &mut exprs);
                if let      Some( expr) = exprs.Pop()
                {
                    if isPositive
                    {
                        posTerms.Push( expr);
                    }
                    else
                    {
                        negTerms.Push( expr);
                    }
                }
            }
        }
    }

    // Collect multiplicative
    fn  CollectMultiplicative(
        repos: &mut Self,
        node: &dyn ITermNode,
        depth: u32,
        isNumerator: bool,
        numFactors: &mut Stash< u32>,
        denFactors: &mut Stash< u32>,
    )
    {
        assert!( depth < Self::K_MAX_TREE_DEPTH, "Term tree nesting exceeds maximum supported depth");
        match node.Op()
        {
            BinOp::Prod =>
            {
                Self::CollectMultiplicative( repos, node.Child( 0), depth + 1, isNumerator, numFactors, denFactors);
                Self::CollectMultiplicative( repos, node.Child( 1), depth + 1, isNumerator, numFactors, denFactors);
            }
            BinOp::Div =>
            {
                Self::CollectMultiplicative( repos, node.Child( 0), depth + 1, isNumerator, numFactors, denFactors);
                Self::CollectMultiplicative( repos, node.Child( 1), depth + 1, !isNumerator, numFactors, denFactors);
            }
            _ =>
            {
                let     mut exprs = Stash::New();
                Self::TraverseTree( repos, node, depth + 1, &mut exprs);
                if let      Some( expr) = exprs.Pop()
                {
                    if isNumerator
                    {
                        numFactors.Push( expr);
                    }
                    else
                    {
                        denFactors.Push( expr);
                    }
                }
            }
        }
    }

    // Traverse tree
    fn  TraverseTree( repos: &mut Self, node: &dyn ITermNode, depth: u32, expressions: &mut Stash< u32>)
    {
        assert!( depth < Self::K_MAX_TREE_DEPTH, "Term tree nesting exceeds maximum supported depth");
        let     operation = node.Op();
        if operation == BinOp::None
        {
            let     expression = match node.Leaf()
            {
                Term::Null => panic!( "Null term cannot become an expression"),
                Term::String( value) => repos.VarCreate( value.clone(), false),
                Term::Real( value) => repos.RealCreate( *value),
            };
            expressions.Push( expression);
            return;
        }

        let     expression = match operation
        {
            BinOp::Sum | BinOp::Sub =>
            {
                let     mut posTerms = Stash::New();
                let     mut negTerms = Stash::New();
                Self::CollectAdditive( repos, node, depth + 1, true, &mut posTerms, &mut negTerms);
                let     coSize = posTerms.Size();
                let     mut children = Stash::WithCapacity( posTerms.Size() + negTerms.Size());
                posTerms.USeg().Traverse( |idx| children.Push( posTerms[idx]));
                negTerms.USeg().Traverse( |idx| children.Push( negTerms[idx]));
                repos.Store( Box::new( SumExpr::New( children.IntoBuff(), coSize)))
            }
            BinOp::Prod | BinOp::Div =>
            {
                let     mut numFactors = Stash::New();
                let     mut denFactors = Stash::New();
                Self::CollectMultiplicative( repos, node, depth + 1, true, &mut numFactors, &mut denFactors);
                let     coSize = numFactors.Size();
                let     mut children = Stash::WithCapacity( numFactors.Size() + denFactors.Size());
                numFactors.USeg().Traverse( |idx| children.Push( numFactors[idx]));
                denFactors.USeg().Traverse( |idx| children.Push( denFactors[idx]));
                repos.Store( Box::new( ProdExpr::New( children.IntoBuff(), coSize)))
            }
            BinOp::Pow =>
            {
                let     mut leftExprs = Stash::New();
                Self::TraverseTree( repos, node.Child( 0), depth + 1, &mut leftExprs);
                let     left = leftExprs.Pop().expect( "Missing base in pow term");

                let     mut rightExprs = Stash::New();
                Self::TraverseTree( repos, node.Child( 1), depth + 1, &mut rightExprs);
                let     right = rightExprs.Pop().expect( "Missing exponent in pow term");

                let     children = Buff::FromArr( Arr::from( &[left, right]));
                repos.Store( Box::new( PowExpr::New( children, 1)))
            }
            _ => panic!( "Unsupported term-tree operation"),
        };
        expressions.Push( expression);
    }
}

//-------------------------------------------------------------------------------------------------

impl Default for ExprRepos
{
    // Construct the default ExprRepos
    fn  default() -> Self
    { Self::New() }
}

//-------------------------------------------------------------------------------------------------

impl IFluxExportSource for ExprRepos
{
    // Expose fields to the Flux export sink
    fn  FetchFieldExp< 'a>( &'a self, field: &mut FieldExp< 'a>)
    {
        let     mut step = 0u32;
        let     repos = self;
        *field = FieldExp::Obj( Box::new( move |key, item| {
            if step == 0 {
                *key = "_Exprs".to_string();
                *item = FieldExp::FluxSource( &repos._Exprs);
                step += 1;
                return true;
            }
            if step == 1 {
                *key = "_VarAttribs".to_string();
                *item = FieldExp::FluxSource( &repos._VarAttribs);
                step += 1;
                return true;
            }
            false
        }));
    }
}

//-------------------------------------------------------------------------------------------------

/// Stages imported repository contents before replacing the destination repository.
struct ExprReposImport<'a>
{
    _Target: &'a mut ExprRepos,
    _Stage:  ExprRepos,
}

impl IObjectImport for ExprReposImport<'_>
{
    // Resolve an import destination for the named field
    fn Field(&mut self, key: &str) -> Result<FieldImp<'_>, FluxError>
    {
        return match key {
            "_Exprs" => Ok(FieldImp::FluxSource(&mut self._Stage._Exprs)),
            "_VarAttribs" => Ok(FieldImp::FluxSource(&mut self._Stage._VarAttribs)),
            _ => Err(FluxError::TypeMismatch),
        };
    }

    // Commit the staged state
    fn Commit(self: Box<Self>) -> Result<(), FluxError>
    {
        let Self { _Target: target,
                   _Stage: mut stage, } = *self;
        stage.RebuildSymbolIndex();
        *target = stage;
        return Ok(());
    }
}

impl IFluxImportSource for ExprRepos
{
    // Expose writable fields to the Flux importer
    fn FetchFieldImp<'a>(&'a mut self, field: &mut FieldImp<'a>)
    {
        // Preserve partial-update semantics while keeping failed imports isolated.
        let stage = ExprRepos { _Exprs:       self._Exprs.clone(),
                                _VarAttribs:  self._VarAttribs.clone(),
                                _SymbolIndex: Stash::New(),
                                _InternIndex: Stash::New(), };
        *field = FieldImp::Obj(Box::new(ExprReposImport { _Target: self,
                                                          _Stage:  stage, }));
    }
}

//-------------------------------------------------------------------------------------------------

// Mix bytes into the FNV hash
#[inline]
fn FnvMixBytes(mut h: u64, bytes: &[u8]) -> u64
{
    let mut i = 0usize;
    while i < bytes.len()
    {
        h ^= u64::from(bytes[i]);
        h = h.wrapping_mul(0x100000001b3);
        i += 1;
    }
    return h;
}

// Mix a u32 value into the FNV hash
#[inline]
fn FnvMixU32(h: u64, v: u32) -> u64
{
    return FnvMixBytes(h, &v.to_le_bytes());
}

// Hash poly view
fn HashPolyView(mut h: u64, tag: u8, poly: &PolyView<'_>) -> u64
{
    h = FnvMixBytes(h, &[tag]);
    h = FnvMixU32(h, poly.CommonSize());
    h = FnvMixU32(h, poly.SizeChild());
    let mut i = 0u32;
    while i < poly.SizeChild()
    {
        h = FnvMixU32(h, poly.Child(i));
        i += 1;
    }
    return h;
}

// Hash expression view
fn HashExprView(view: &ExprView<'_>) -> u64
{
    let h = 0xcbf29ce484222325u64;
    return match view
    {
        ExprView::Real(v) =>
        {
            let h = FnvMixBytes(h, &[0]);
            FnvMixBytes(h, &v.to_bits().to_le_bytes())
        }
        ExprView::Var(varId) =>
        {
            let h = FnvMixBytes(h, &[1]);
            FnvMixU32(h, *varId)
        }
        ExprView::Sum(poly) => HashPolyView(h, 2, poly),
        ExprView::Prod(poly) => HashPolyView(h, 3, poly),
        ExprView::Pow(poly) => HashPolyView(h, 4, poly),
        ExprView::Func { name, arg } =>
        {
            let h = FnvMixBytes(h, &[5]);
            let h = FnvMixU32(h, name.len() as u32);
            let h = FnvMixBytes(h, name.as_bytes());
            FnvMixU32(h, *arg)
        }
        ExprView::Logic { op, left, right } =>
        {
            let h = FnvMixBytes(h, &[6, *op as u8]);
            let h = FnvMixU32(h, *left);
            FnvMixU32(h, *right)
        }
        ExprView::Cond { condition, ifTrue, ifFalse } =>
        {
            let h = FnvMixBytes(h, &[7]);
            let h = FnvMixU32(h, *condition);
            let h = FnvMixU32(h, *ifTrue);
            FnvMixU32(h, *ifFalse)
        }
    };
}

// Poly views equal
fn PolyViewsEqual(a: &PolyView<'_>, b: &PolyView<'_>) -> bool
{
    if a.CommonSize() != b.CommonSize() || a.SizeChild() != b.SizeChild()
    {
        return false;
    }
    let mut i = 0u32;
    while i < a.SizeChild()
    {
        if a.Child(i) != b.Child(i)
        {
            return false;
        }
        i += 1;
    }
    return true;
}

// Expression views structurally equal
fn ExprViewsStructurallyEqual(a: &ExprView<'_>, b: &ExprView<'_>) -> bool
{
    return match (a, b)
    {
        (ExprView::Real(x), ExprView::Real(y)) => x.to_bits() == y.to_bits(),
        (ExprView::Var(x), ExprView::Var(y)) => x == y,
        (ExprView::Sum(x), ExprView::Sum(y))
        | (ExprView::Prod(x), ExprView::Prod(y))
        | (ExprView::Pow(x), ExprView::Pow(y)) => PolyViewsEqual(x, y),
        (ExprView::Func { name: na, arg: aa }, ExprView::Func { name: nb, arg: ab }) =>
        {
            na == nb && aa == ab
        }
        (
            ExprView::Logic { op: oa, left: la, right: ra },
            ExprView::Logic { op: ob, left: lb, right: rb },
        ) => oa == ob && la == lb && ra == rb,
        (
            ExprView::Cond { condition: ca, ifTrue: ta, ifFalse: fa },
            ExprView::Cond { condition: cb, ifTrue: tb, ifFalse: fb },
        ) => ca == cb && ta == tb && fa == fb,
        _ => false,
    };
}

//-------------------------------------------------------------------------------------------------
