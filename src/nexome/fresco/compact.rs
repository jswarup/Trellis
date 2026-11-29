// compact.rs --------------------------------------------------------------------------------------
//! Prototype compact built-in expression storage behind the borrowed `ExprView` contract.

use crate::flux::{FieldExp, IFluxExportSource};
use crate::fresco::{
    BaseExpr, EvalError, ExprReadError, ExprRepos, ExprView, LogicOp, PolyView,
    VarAttrib,
};
use crate::silo::{Arr, Buff, Stash};

//-------------------------------------------------------------------------------------------------

#[derive(Clone)]
enum CompactNode
{
    Empty,
    Real(f64),
    Var(u32),
    Sum
    {
        _First:  u32,
        _Count:  u32,
        _CoSize: u32,
    },
    Prod
    {
        _First:  u32,
        _Count:  u32,
        _CoSize: u32,
    },
    Pow
    {
        _First:  u32,
        _Count:  u32,
        _CoSize: u32,
    },
    Logic
    {
        _Op:    LogicOp,
        _Left:  u32,
        _Right: u32,
    },
    Cond
    {
        _Cond:    u32,
        _IfTrue:  u32,
        _IfFalse: u32,
    },
    Func
    {
        _NameStart: u32,
        _NameLen:   u32,
        _Arg:       u32,
    },
    Extension(Box<dyn BaseExpr>),
}

//-------------------------------------------------------------------------------------------------

/// Errors returned when validating and compacting a reachable expression subgraph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReachableCompactError
{
    InvalidId(u32),
    EmptyNode(u32),
    UnsupportedNode(u32),
    CycleDetected(u32),
    DepthExceeded(u32),
    NodeBudgetExceeded(u32),
    InvalidArity(u32),
}

//-------------------------------------------------------------------------------------------------

struct ReachableCollectCtx
{
    _MaxDepth:   u32,
    _MaxNodes:   u32,
    _VisitState: Buff<u8>,
    _Remap:      Buff<u32>,
    _Order:      Stash<u32>,
}

//-------------------------------------------------------------------------------------------------

/// Checkpoint covering all pools and indices in `CompactExprStore`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompactCheckpoint
{
    _NodeCount:        u32,
    _ChildCount:       u32,
    _NameByteCount:    u32,
    _VarCount:         u32,
    _SymbolIndexCount: u32,
}

//-------------------------------------------------------------------------------------------------

/// Compact contiguous prototype storage for built-in Fresco expression nodes.
#[derive(Clone)]
pub struct CompactExprStore
{
    _Nodes:       Stash<CompactNode>,
    _Children:    Stash<u32>,
    _FuncNames:   Stash<u8>,
    _VarAttribs:  Stash<VarAttrib>,
    _SymbolIndex: Stash<u32>,
}

impl Default for CompactExprStore
{
    fn default() -> Self
    {
        return Self::New();
    }
}

impl CompactExprStore
{
    pub fn New() -> Self
    {
        return Self {
            _Nodes:       Stash::New(),
            _Children:    Stash::New(),
            _FuncNames:   Stash::New(),
            _VarAttribs:  Stash::New(),
            _SymbolIndex: Stash::New(),
        };
    }

    pub fn FromRepos(repos: &ExprRepos) -> Self
    {
        let nodeCount = repos.Size();
        let varCount = repos.SzVar();
        let mut store = Self {
            _Nodes:       Stash::WithCapacity(nodeCount),
            _Children:    Stash::New(),
            _FuncNames:   Stash::New(),
            _VarAttribs:  Stash::WithCapacity(varCount),
            _SymbolIndex: Stash::New(),
        };

        let mut v = 0u32;
        while v < varCount
        {
            store._VarAttribs.Push(repos.VarAttrAt(v).clone());
            v += 1;
        }
        store.RebuildSymbolIndex();

        let mut id = 0u32;
        while id < nodeCount
        {
            match repos.Inspect(id)
            {
                Ok(ExprView::Real(val)) =>
                {
                    store._Nodes.Push(CompactNode::Real(val));
                }
                Ok(ExprView::Var(varIdx)) =>
                {
                    store._Nodes.Push(CompactNode::Var(varIdx));
                }
                Ok(ExprView::Sum(poly)) =>
                {
                    let first = store.AppendChildrenRaw(poly.Children());
                    store._Nodes.Push(CompactNode::Sum {
                        _First:  first,
                        _Count:  poly.SizeChild(),
                        _CoSize: poly.CommonSize(),
                    });
                }
                Ok(ExprView::Prod(poly)) =>
                {
                    let first = store.AppendChildrenRaw(poly.Children());
                    store._Nodes.Push(CompactNode::Prod {
                        _First:  first,
                        _Count:  poly.SizeChild(),
                        _CoSize: poly.CommonSize(),
                    });
                }
                Ok(ExprView::Pow(poly)) =>
                {
                    let first = store.AppendChildrenRaw(poly.Children());
                    store._Nodes.Push(CompactNode::Pow {
                        _First:  first,
                        _Count:  poly.SizeChild(),
                        _CoSize: poly.CommonSize(),
                    });
                }
                Ok(ExprView::Logic { op, left, right }) =>
                {
                    store._Nodes.Push(CompactNode::Logic {
                        _Op:    op,
                        _Left:  left,
                        _Right: right,
                    });
                }
                Ok(ExprView::Cond { condition, ifTrue, ifFalse }) =>
                {
                    store._Nodes.Push(CompactNode::Cond {
                        _Cond:    condition,
                        _IfTrue:  ifTrue,
                        _IfFalse: ifFalse,
                    });
                }
                Ok(ExprView::Func { name, arg }) =>
                {
                    let (start, len) = store.AppendNameBytes(name);
                    store._Nodes.Push(CompactNode::Func {
                        _NameStart: start,
                        _NameLen:   len,
                        _Arg:       arg,
                    });
                }
                Err(ExprReadError::EmptyNode(_)) =>
                {
                    store._Nodes.Push(CompactNode::Empty);
                }
                Err(ExprReadError::UnsupportedNode(_)) =>
                {
                    if let Some(ext) = repos.CloneExtensionBox(id)
                    {
                        store._Nodes.Push(CompactNode::Extension(ext));
                    }
                    else
                    {
                        store._Nodes.Push(CompactNode::Empty);
                    }
                }
                Err(ExprReadError::InvalidId(_)) =>
                {
                    store._Nodes.Push(CompactNode::Empty);
                }
            }
            id += 1;
        }
        return store;
    }

    /// Validates and compacts only the subgraph reachable from `roots`, remapping node IDs densely.
    pub fn FromReachable(
        repos: &ExprRepos,
        roots: Arr<'_, u32>,
        maxDepth: u32,
        maxNodes: u32,
    ) -> Result<(Self, Buff<u32>), ReachableCompactError>
    {
        let total = repos.Size();
        let mut ctx = ReachableCollectCtx {
            _MaxDepth:   maxDepth,
            _MaxNodes:   maxNodes,
            _VisitState: Buff::FromDispenser(total, |_| 0u8),
            _Remap:      Buff::FromDispenser(total, |_| u32::MAX),
            _Order:      Stash::<u32>::New(),
        };

        let mut r = 0u32;
        while r < roots.Size()
        {
            Self::CollectReachablePostOrder(repos, roots[r], 0, &mut ctx)?;
            r += 1;
        }

        let order = ctx._Order;
        let remap = ctx._Remap;

        let mut store = Self {
            _Nodes:       Stash::WithCapacity(order.Size()),
            _Children:    Stash::New(),
            _FuncNames:   Stash::New(),
            _VarAttribs:  Stash::WithCapacity(repos.SzVar()),
            _SymbolIndex: Stash::New(),
        };

        let mut v = 0u32;
        while v < repos.SzVar()
        {
            store._VarAttribs.Push(repos.VarAttrAt(v).clone());
            v += 1;
        }
        store.RebuildSymbolIndex();

        let mut i = 0u32;
        while i < order.Size()
        {
            let oldId = order[i];
            let view = repos.Inspect(oldId).map_err(|err| match err
            {
                ExprReadError::InvalidId(id) => ReachableCompactError::InvalidId(id),
                ExprReadError::EmptyNode(id) => ReachableCompactError::EmptyNode(id),
                ExprReadError::UnsupportedNode(id) => ReachableCompactError::UnsupportedNode(id),
            })?;
            match view
            {
                ExprView::Real(val) => store._Nodes.Push(CompactNode::Real(val)),
                ExprView::Var(varIndex) => store._Nodes.Push(CompactNode::Var(varIndex)),
                ExprView::Sum(poly) | ExprView::Prod(poly) | ExprView::Pow(poly) =>
                {
                    let first = store._Children.Size();
                    let count = poly.SizeChild();
                    let coSize = poly.CommonSize();
                    let mut c = 0u32;
                    while c < count
                    {
                        store._Children.Push(remap[poly.Child(c)]);
                        c += 1;
                    }
                    let node = match view
                    {
                        ExprView::Sum(_) => CompactNode::Sum {
                            _First:  first,
                            _Count:  count,
                            _CoSize: coSize,
                        },
                        ExprView::Prod(_) => CompactNode::Prod {
                            _First:  first,
                            _Count:  count,
                            _CoSize: coSize,
                        },
                        ExprView::Pow(_) => CompactNode::Pow {
                            _First:  first,
                            _Count:  count,
                            _CoSize: coSize,
                        },
                        _ => unreachable!(),
                    };
                    store._Nodes.Push(node);
                }
                ExprView::Logic { op, left, right } =>
                {
                    store._Nodes.Push(CompactNode::Logic {
                        _Op:    op,
                        _Left:  remap[left],
                        _Right: if right == u32::MAX { u32::MAX } else { remap[right] },
                    });
                }
                ExprView::Cond { condition, ifTrue, ifFalse } =>
                {
                    store._Nodes.Push(CompactNode::Cond {
                        _Cond:    remap[condition],
                        _IfTrue:  remap[ifTrue],
                        _IfFalse: remap[ifFalse],
                    });
                }
                ExprView::Func { name, arg } =>
                {
                    let (start, len) = store.AppendNameBytes(name);
                    store._Nodes.Push(CompactNode::Func {
                        _NameStart: start,
                        _NameLen:   len,
                        _Arg:       remap[arg],
                    });
                }
            }
            i += 1;
        }

        let mut newRoots = Stash::WithCapacity(roots.Size());
        let mut k = 0u32;
        while k < roots.Size()
        {
            newRoots.Push(remap[roots[k]]);
            k += 1;
        }

        return Ok((store, newRoots.IntoBuff()));
    }

    fn CollectReachablePostOrder(
        repos: &ExprRepos,
        id: u32,
        depth: u32,
        ctx: &mut ReachableCollectCtx,
    ) -> Result<(), ReachableCompactError>
    {
        if depth > ctx._MaxDepth
        {
            return Err(ReachableCompactError::DepthExceeded(ctx._MaxDepth));
        }
        if !repos.IsValidExprId(id)
        {
            return Err(ReachableCompactError::InvalidId(id));
        }
        let state = ctx._VisitState[id];
        if state == 1
        {
            return Err(ReachableCompactError::CycleDetected(id));
        }
        if state == 2
        {
            return Ok(());
        }

        let view = repos.Inspect(id).map_err(|err| match err
        {
            ExprReadError::InvalidId(eid) => ReachableCompactError::InvalidId(eid),
            ExprReadError::EmptyNode(eid) => ReachableCompactError::EmptyNode(eid),
            ExprReadError::UnsupportedNode(eid) => ReachableCompactError::UnsupportedNode(eid),
        })?;

        ctx._VisitState[id] = 1;
        match view
        {
            ExprView::Real(_) | ExprView::Var(_) => {}
            ExprView::Sum(poly) | ExprView::Prod(poly) =>
            {
                let mut c = 0u32;
                while c < poly.SizeChild()
                {
                    Self::CollectReachablePostOrder(repos, poly.Child(c), depth + 1, ctx)?;
                    c += 1;
                }
            }
            ExprView::Pow(poly) =>
            {
                if poly.SizeChild() < 2
                {
                    return Err(ReachableCompactError::InvalidArity(id));
                }
                let mut c = 0u32;
                while c < poly.SizeChild()
                {
                    Self::CollectReachablePostOrder(repos, poly.Child(c), depth + 1, ctx)?;
                    c += 1;
                }
            }
            ExprView::Func { arg, .. } =>
            {
                Self::CollectReachablePostOrder(repos, arg, depth + 1, ctx)?;
            }
            ExprView::Logic { op, left, right } =>
            {
                let isUnary = right == u32::MAX;
                if (op == LogicOp::Not) != isUnary
                {
                    return Err(ReachableCompactError::InvalidArity(id));
                }
                Self::CollectReachablePostOrder(repos, left, depth + 1, ctx)?;
                if !isUnary
                {
                    Self::CollectReachablePostOrder(repos, right, depth + 1, ctx)?;
                }
            }
            ExprView::Cond { condition, ifTrue, ifFalse } =>
            {
                Self::CollectReachablePostOrder(repos, condition, depth + 1, ctx)?;
                Self::CollectReachablePostOrder(repos, ifTrue, depth + 1, ctx)?;
                Self::CollectReachablePostOrder(repos, ifFalse, depth + 1, ctx)?;
            }
        }

        if ctx._Order.Size() >= ctx._MaxNodes
        {
            return Err(ReachableCompactError::NodeBudgetExceeded(ctx._MaxNodes));
        }
        let newId = ctx._Order.Size();
        ctx._VisitState[id] = 2;
        ctx._Remap[id] = newId;
        ctx._Order.Push(id);
        return Ok(());
    }

    pub fn Checkpoint(&self) -> CompactCheckpoint
    {
        return CompactCheckpoint {
            _NodeCount:        self._Nodes.Size(),
            _ChildCount:       self._Children.Size(),
            _NameByteCount:    self._FuncNames.Size(),
            _VarCount:         self._VarAttribs.Size(),
            _SymbolIndexCount: self._SymbolIndex.Size(),
        };
    }

    pub fn Rollback(&mut self, cp: CompactCheckpoint)
    {
        let symbolChanged = self._VarAttribs.Size() != cp._VarCount
            || self._SymbolIndex.Size() != cp._SymbolIndexCount;
        self._Nodes.Resize(cp._NodeCount, |_| CompactNode::Empty);
        self._Children.Resize(cp._ChildCount, |_| 0);
        self._FuncNames.Resize(cp._NameByteCount, |_| 0);
        self._VarAttribs.Resize(cp._VarCount, |_| VarAttrib::New(String::new()));
        if symbolChanged
        {
            self.RebuildSymbolIndex();
        }
    }

    pub fn RebuildSymbolIndex(&mut self)
    {
        self._SymbolIndex.Clear();
        let varCount = self._VarAttribs.Size();
        let mut v = 0u32;
        while v < varCount
        {
            let name = self._VarAttribs[v].Name();
            let (slot, _) = Self::FindSymbolSlot(&self._VarAttribs, &self._SymbolIndex, name);
            Self::InsertSymbolAt(&mut self._SymbolIndex, slot, v);
            v += 1;
        }
    }

    fn FindSymbolSlot(
        varAttribs: &Stash<VarAttrib>,
        symbolIndex: &Stash<u32>,
        name: &str,
    ) -> (u32, bool)
    {
        let mut low = 0u32;
        let mut high = symbolIndex.Size();
        while low < high
        {
            let mid = low + (high - low) / 2;
            let candVarId = symbolIndex[mid];
            let candName = varAttribs[candVarId].Name();
            if candName < name
            {
                low = mid + 1;
            }
            else if candName > name
            {
                high = mid;
            }
            else
            {
                return (mid, true);
            }
        }
        return (low, false);
    }

    fn InsertSymbolAt(symbolIndex: &mut Stash<u32>, slot: u32, varId: u32)
    {
        let len = symbolIndex.Size();
        symbolIndex.Push(varId);
        let mut i = len;
        while i > slot
        {
            symbolIndex[i] = symbolIndex[i - 1];
            i -= 1;
        }
        symbolIndex[slot] = varId;
    }

    fn AppendChildrenRaw(&mut self, children: Arr<'_, u32>) -> u32
    {
        let first = self._Children.Size();
        let count = children.Size();
        let mut i = 0u32;
        while i < count
        {
            self._Children.Push(children[i]);
            i += 1;
        }
        return first;
    }

    fn AppendNameBytes(&mut self, name: &str) -> (u32, u32)
    {
        let start = self._FuncNames.Size();
        let bytes = name.as_bytes();
        let len = bytes.len() as u32;
        let mut i = 0usize;
        while i < bytes.len()
        {
            self._FuncNames.Push(bytes[i]);
            i += 1;
        }
        return (start, len);
    }

    pub fn AppendPoolChildren(&mut self, children: Arr<'_, u32>) -> Result<u32, &'static str>
    {
        let first = self._Children.Size();
        if first.checked_add(children.Size()).is_none()
        {
            return Err("Child pool overflow");
        }
        let mut i = 0u32;
        while i < children.Size()
        {
            self._Children.Push(children[i]);
            i += 1;
        }
        return Ok(first);
    }

    pub fn PublishSum(
        &mut self,
        first: u32,
        count: u32,
        coSize: u32,
    ) -> Result<u32, &'static str>
    {
        let Some(end) = first.checked_add(count) else {
            return Err("Child pool range overflow");
        };
        if end > self._Children.Size() || coSize > count
        {
            return Err("Invalid child pool bounds or common count");
        }
        let id = self._Nodes.Size();
        self._Nodes.Push(CompactNode::Sum {
            _First:  first,
            _Count:  count,
            _CoSize: coSize,
        });
        return Ok(id);
    }

    pub fn Size(&self) -> u32
    {
        return self._Nodes.Size();
    }

    pub fn ChildPoolSize(&self) -> u32
    {
        return self._Children.Size();
    }

    pub fn NamePoolSize(&self) -> u32
    {
        return self._FuncNames.Size();
    }

    pub fn SzVar(&self) -> u32
    {
        return self._VarAttribs.Size();
    }

    pub fn FindVarExact(&self, name: &str) -> u32
    {
        let (slot, found) = Self::FindSymbolSlot(&self._VarAttribs, &self._SymbolIndex, name);
        if found
        {
            return self._SymbolIndex[slot];
        }
        return u32::MAX;
    }

    pub fn VarNameAt(&self, index: u32) -> &str
    {
        return self._VarAttribs[index].Name();
    }

    pub fn VarAttrAt(&self, index: u32) -> &VarAttrib
    {
        return &self._VarAttribs[index];
    }

    fn SlicePoly(&self, id: u32, first: u32, count: u32, coSize: u32) -> Result<PolyView<'_>, ExprReadError>
    {
        let Some(end) = first.checked_add(count) else {
            return Err(ExprReadError::UnsupportedNode(id));
        };
        if end > self._Children.Size() || coSize > count
        {
            return Err(ExprReadError::UnsupportedNode(id));
        }
        return Ok(PolyView::FromParts(
            self._Children.Arr().Slice(first, count),
            coSize,
        ));
    }

    pub fn Inspect(&self, id: u32) -> Result<ExprView<'_>, ExprReadError>
    {
        let Some(node) = self._Nodes.Arr().Get(id) else {
            return Err(ExprReadError::InvalidId(id));
        };
        return match node
        {
            CompactNode::Empty => Err(ExprReadError::EmptyNode(id)),
            CompactNode::Real(val) => Ok(ExprView::Real(*val)),
            CompactNode::Var(varIdx) => Ok(ExprView::Var(*varIdx)),
            CompactNode::Sum { _First, _Count, _CoSize } =>
            {
                Ok(ExprView::Sum(self.SlicePoly(id, *_First, *_Count, *_CoSize)?))
            }
            CompactNode::Prod { _First, _Count, _CoSize } =>
            {
                Ok(ExprView::Prod(self.SlicePoly(id, *_First, *_Count, *_CoSize)?))
            }
            CompactNode::Pow { _First, _Count, _CoSize } =>
            {
                Ok(ExprView::Pow(self.SlicePoly(id, *_First, *_Count, *_CoSize)?))
            }
            CompactNode::Logic { _Op, _Left, _Right } => Ok(ExprView::Logic {
                op:    *_Op,
                left:  *_Left,
                right: *_Right,
            }),
            CompactNode::Cond { _Cond, _IfTrue, _IfFalse } => Ok(ExprView::Cond {
                condition: *_Cond,
                ifTrue:    *_IfTrue,
                ifFalse:   *_IfFalse,
            }),
            CompactNode::Func { _NameStart, _NameLen, _Arg } =>
            {
                let Some(end) = _NameStart.checked_add(*_NameLen) else {
                    return Err(ExprReadError::UnsupportedNode(id));
                };
                if end > self._FuncNames.Size()
                {
                    return Err(ExprReadError::UnsupportedNode(id));
                }
                let slice = self._FuncNames.Arr().Slice(*_NameStart, *_NameLen);
                let name = slice.TryStr().map_err(|_| ExprReadError::UnsupportedNode(id))?;
                Ok(ExprView::Func { name, arg: *_Arg })
            }
            CompactNode::Extension(ext) => ext.View().ok_or(ExprReadError::UnsupportedNode(id)),
        };
    }

    pub fn MemoryFootprintBytes(&self) -> u64
    {
        let nodesBytes = u64::from(self._Nodes.Size()) * (core::mem::size_of::<CompactNode>() as u64);
        let childBytes = u64::from(self._Children.Size()) * (core::mem::size_of::<u32>() as u64);
        let nameBytes = u64::from(self._FuncNames.Size());
        return nodesBytes + childBytes + nameBytes;
    }

    pub fn BytesPerNode(&self) -> f64
    {
        if self._Nodes.Size() == 0
        {
            return 0.0;
        }
        return (self.MemoryFootprintBytes() as f64) / f64::from(self._Nodes.Size());
    }

    pub fn Evaluate(&self, root: u32, bindings: Arr<'_, f64>) -> Result<f64, EvalError>
    {
        return crate::fresco::eval::EvaluateCompactMemoized( self, root, bindings);
    }
}

//-------------------------------------------------------------------------------------------------

impl IFluxExportSource for CompactExprStore
{
    fn FetchFieldExp<'a>(&'a self, field: &mut FieldExp<'a>)
    {
        let mut step = 0u32;
        let store = self;
        *field = FieldExp::Obj(Box::new(move |key, item| {
            if step == 0
            {
                *key = "_Exprs".to_string();
                let mut idx = 0u32;
                let count = store._Nodes.Size();
                *item = FieldExp::Arr(Box::new(move |elem| {
                    if idx < count
                    {
                        *elem = store.NodeFluxField(idx);
                        idx += 1;
                        return true;
                    }
                    return false;
                }));
                step += 1;
                return true;
            }
            if step == 1
            {
                *key = "_VarAttribs".to_string();
                *item = FieldExp::FluxSource(&store._VarAttribs);
                step += 1;
                return true;
            }
            return false;
        }));
    }
}

impl CompactExprStore
{
    fn NodeFluxField<'a>(&'a self, id: u32) -> FieldExp<'a>
    {
        return match &self._Nodes[id]
        {
            CompactNode::Empty => FieldExp::Null,
            CompactNode::Extension(ext) =>
            {
                let mut out = FieldExp::Null;
                ext.FetchFieldExp(&mut out);
                out
            }
            _ => self.BuildOwnedNodeFlux(id),
        };
    }

    fn BuildOwnedNodeFlux<'a>(&'a self, id: u32) -> FieldExp<'a>
    {
        match &self._Nodes[id]
        {
            CompactNode::Real(val) =>
            {
                let v = *val;
                let mut step = 0u32;
                return FieldExp::Obj(Box::new(move |key, item| {
                    if step == 0
                    {
                        *key = "Type".to_string();
                        *item = FieldExp::String("RealExpr".to_string());
                        step += 1;
                        return true;
                    }
                    if step == 1
                    {
                        *key = "_Value".to_string();
                        *item = FieldExp::F64(v);
                        step += 1;
                        return true;
                    }
                    return false;
                }));
            }
            CompactNode::Var(varIdx) =>
            {
                let idx = *varIdx;
                let mut step = 0u32;
                return FieldExp::Obj(Box::new(move |key, item| {
                    if step == 0
                    {
                        *key = "Type".to_string();
                        *item = FieldExp::String("VarExpr".to_string());
                        step += 1;
                        return true;
                    }
                    if step == 1
                    {
                        *key = "_VarIndex".to_string();
                        *item = FieldExp::U64(u64::from(idx));
                        step += 1;
                        return true;
                    }
                    return false;
                }));
            }
            CompactNode::Sum { _First, _Count, _CoSize }
            | CompactNode::Prod { _First, _Count, _CoSize }
            | CompactNode::Pow { _First, _Count, _CoSize } =>
            {
                let typeName = match &self._Nodes[id]
                {
                    CompactNode::Sum { .. } => "SumExpr",
                    CompactNode::Prod { .. } => "ProdExpr",
                    _ => "PowExpr",
                };
                let poly = self
                    .SlicePoly(id, *_First, *_Count, *_CoSize)
                    .expect("valid poly bounds for flux export");
                let children = Buff::FromArr(poly.Children());
                let coSize = poly.CommonSize();
                let mut step = 0u32;
                return FieldExp::Obj(Box::new(move |key, item| {
                    if step == 0
                    {
                        *key = "Type".to_string();
                        *item = FieldExp::String(typeName.to_string());
                        step += 1;
                        return true;
                    }
                    if step == 1
                    {
                        *key = "_Poly".to_string();
                        let mut pStep = 0u32;
                        let pChildren = children.clone();
                        *item = FieldExp::Obj(Box::new(move |pKey, pItem| {
                            if pStep == 0
                            {
                                *pKey = "_CoSize".to_string();
                                *pItem = FieldExp::U64(u64::from(coSize));
                                pStep += 1;
                                return true;
                            }
                            if pStep == 1
                            {
                                *pKey = "_Children".to_string();
                                let mut cIdx = 0u32;
                                let cArr = pChildren.clone();
                                *pItem = FieldExp::Arr(Box::new(move |cItem| {
                                    if cIdx < cArr.Size()
                                    {
                                        *cItem = FieldExp::U64(u64::from(cArr[cIdx]));
                                        cIdx += 1;
                                        return true;
                                    }
                                    return false;
                                }));
                                pStep += 1;
                                return true;
                            }
                            return false;
                        }));
                        step += 1;
                        return true;
                    }
                    return false;
                }));
            }
            CompactNode::Logic { _Op, _Left, _Right } =>
            {
                let op = *_Op;
                let left = *_Left;
                let right = *_Right;
                let mut step = 0u32;
                return FieldExp::Obj(Box::new(move |key, item| {
                    if step == 0
                    {
                        *key = "Type".to_string();
                        *item = FieldExp::String("LogicExpr".to_string());
                        step += 1;
                        return true;
                    }
                    if step == 1
                    {
                        *key = "_Op".to_string();
                        *item = FieldExp::Str(op.AsStr());
                        step += 1;
                        return true;
                    }
                    if step == 2
                    {
                        *key = "_Left".to_string();
                        *item = FieldExp::U64(u64::from(left));
                        step += 1;
                        return true;
                    }
                    if step == 3
                    {
                        *key = "_Right".to_string();
                        *item = FieldExp::U64(u64::from(right));
                        step += 1;
                        return true;
                    }
                    return false;
                }));
            }
            CompactNode::Cond { _Cond, _IfTrue, _IfFalse } =>
            {
                let cond = *_Cond;
                let ifTrue = *_IfTrue;
                let ifFalse = *_IfFalse;
                let mut step = 0u32;
                return FieldExp::Obj(Box::new(move |key, item| {
                    if step == 0
                    {
                        *key = "Type".to_string();
                        *item = FieldExp::String("CondExpr".to_string());
                        step += 1;
                        return true;
                    }
                    if step == 1
                    {
                        *key = "_Cond".to_string();
                        *item = FieldExp::U64(u64::from(cond));
                        step += 1;
                        return true;
                    }
                    if step == 2
                    {
                        *key = "_IfTrue".to_string();
                        *item = FieldExp::U64(u64::from(ifTrue));
                        step += 1;
                        return true;
                    }
                    if step == 3
                    {
                        *key = "_IfFalse".to_string();
                        *item = FieldExp::U64(u64::from(ifFalse));
                        step += 1;
                        return true;
                    }
                    return false;
                }));
            }
            CompactNode::Func { _NameStart, _NameLen, _Arg } =>
            {
                let slice = self._FuncNames.Arr().Slice(*_NameStart, *_NameLen);
                let name = slice.TryStr().unwrap_or("").to_string();
                let arg = *_Arg;
                let mut step = 0u32;
                return FieldExp::Obj(Box::new(move |key, item| {
                    if step == 0
                    {
                        *key = "Type".to_string();
                        *item = FieldExp::String("FuncExpr".to_string());
                        step += 1;
                        return true;
                    }
                    if step == 1
                    {
                        *key = "_Name".to_string();
                        *item = FieldExp::String(name.clone());
                        step += 1;
                        return true;
                    }
                    if step == 2
                    {
                        *key = "_Arg".to_string();
                        *item = FieldExp::U64(u64::from(arg));
                        step += 1;
                        return true;
                    }
                    return false;
                }));
            }
            CompactNode::Empty | CompactNode::Extension(_) => FieldExp::Null,
        }
    }
}

//-------------------------------------------------------------------------------------------------
