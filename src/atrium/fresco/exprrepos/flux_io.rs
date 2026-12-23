// exprrepos/flux_io.rs ---------------------------------------------------------------------------
//! Flux serialization and deserialization implementations for `ExprEntry` and `ExprRepos`.

use super::*;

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

