// folio.rs ---------------------------------------------------------------------------------------
use crate::flux::{ FieldImp, FixedStream, FluxError, IFluxImportSink, IFluxImportSource, IObjectImport };
use crate::fresco::{ EvalError, EvalLimits, ExprRepos, VarExpr };
use crate::shard::{ Json, JsonGrammar, Parser };
use crate::silo::{ Arr, Buff, MutArr, Stash, USeg };
use std::path::Path;

// Named parameter, flux, and species aggregates for symbolic system models.

mod quasi;

//-------------------------------------------------------------------------------------------------

/// A single named variable entry inside a `Folio` aggregate (`m_ParamAggr`, `m_FluxAggr`,
/// `m_SpeciesAggr`, or `m_SpeciesRateAggr`).
#[derive( Clone, Debug, Default, PartialEq)]
pub struct FolioEntry
{
    pub _Id:   u64,
    pub _Name: String,
    pub _Expr: String,
}

impl IObjectImport for &mut FolioEntry
{
    // Resolve an import destination for the named field
    fn  Field( &mut self, key: &str) -> Result< FieldImp< '_>, FluxError>
    {
        return match key
        {
            "id" => Ok( FieldImp::U64( &mut self._Id)),
            "name" => Ok( FieldImp::String( &mut self._Name)),
            "expr" => Ok( FieldImp::String( &mut self._Expr)),
            _ => Err( FluxError::TypeMismatch),
        };
    }
}

impl IFluxImportSource for FolioEntry
{
    // Expose writable fields to the Flux importer
    fn  FetchFieldImp< 'a>( &'a mut self, field: &mut FieldImp< 'a>)
    {
        *field = FieldImp::Obj( Box::new( self));
    }
}

//-------------------------------------------------------------------------------------------------

/// Initial-value record used when building a named Folio aggregate.
#[derive( Clone, Copy, Debug, Default, PartialEq)]
struct FolioInitVal( pub Option< f64>);

impl IFluxImportSink for FolioInitVal
{
    // Import the supplied Flux field descriptor
    fn  FromFieldImp( &mut self, field: FieldImp) -> bool
    {
        return match field
        {
            FieldImp::U64( v) =>
            {
                self.0 = Some( *v as f64);
                true
            }
            FieldImp::F64( v) =>
            {
                self.0 = Some( *v);
                true
            }
            FieldImp::Null =>
            {
                self.0 = None;
                true
            }
            FieldImp::Str( s) =>
            {
                if *s == "null"
                {
                    self.0 = None;
                    true
                }
                else if let Ok( v) = s.parse::< f64>()
                {
                    self.0 = Some( v);
                    true
                }
                else
                {
                    false
                }
            }
            FieldImp::String( s) =>
            {
                if s == "null"
                {
                    self.0 = None;
                    true
                }
                else if let Ok( v) = s.parse::< f64>()
                {
                    self.0 = Some( v);
                    true
                }
                else
                {
                    false
                }
            }
            _ => false,
        };
    }
}

impl IFluxImportSource for FolioInitVal
{
    // Expose writable fields to the Flux importer
    fn  FetchFieldImp< 'a>( &'a mut self, field: &mut FieldImp< 'a>)
    {
        *field = FieldImp::FluxSink( self);
    }
}

/// Raw deserialized representation of a `Folio` JSON file.
#[derive( Default)]
struct FolioJson
{
    _ParamAggr:         Stash< FolioEntry>,
    _FluxAggr:          Stash< FolioEntry>,
    _SpeciesAggr:       Stash< FolioEntry>,
    _SpeciesRateAggr:   Stash< FolioEntry>,
    _QuasiParam:        Stash< FolioEntry>,
    _Assertion:         Stash< FolioEntry>,
    _SpeciesInitValues: Stash< FolioInitVal>,
}

impl IObjectImport for &mut FolioJson
{
    // Resolve an import destination for the named field
    fn  Field( &mut self, key: &str) -> Result< FieldImp< '_>, FluxError>
    {
        return match key
        {
            "m_ParamAggr" =>
            {
                let     mut field = FieldImp::Null;
                self._ParamAggr.FetchFieldImp( &mut field);
                Ok( field)
            }
            "m_FluxAggr" =>
            {
                let     mut field = FieldImp::Null;
                self._FluxAggr.FetchFieldImp( &mut field);
                Ok( field)
            }
            "m_SpeciesAggr" =>
            {
                let     mut field = FieldImp::Null;
                self._SpeciesAggr.FetchFieldImp( &mut field);
                Ok( field)
            }
            "m_SpeciesRateAggr" =>
            {
                let     mut field = FieldImp::Null;
                self._SpeciesRateAggr.FetchFieldImp( &mut field);
                Ok( field)
            }
            "m_QuasiParam" =>
            {
                let     mut field = FieldImp::Null;
                self._QuasiParam.FetchFieldImp( &mut field);
                Ok( field)
            }
            "m_Assertion" =>
            {
                let     mut field = FieldImp::Null;
                self._Assertion.FetchFieldImp( &mut field);
                Ok( field)
            }
            "m_SpeciesInitValues" =>
            {
                let     mut field = FieldImp::Null;
                self._SpeciesInitValues.FetchFieldImp( &mut field);
                Ok( field)
            }
            _ => Err( FluxError::TypeMismatch),
        };
    }
}

impl IFluxImportSource for FolioJson
{
    // Expose writable fields to the Flux importer
    fn  FetchFieldImp< 'a>( &'a mut self, field: &mut FieldImp< 'a>)
    {
        *field = FieldImp::Obj( Box::new( self));
    }
}

//-------------------------------------------------------------------------------------------------

/// Associates a derived aggregate variable with its contributing expression IDs.
struct DerivedAggregate
{
    _VarId:     u32,
    _Exprs:     Buff< u32>,
}

/// A model with named aggregate variables. Species rate equations share
/// computed coefficients in `m_QuasiParam` and nonzero tests in `m_Assertion`.
pub struct Folio
{
    _Repos:               ExprRepos,
    _ParamAggrVarId:      u32,
    _FluxAggrVarId:       u32,
    _SpeciesAggrVarId:    u32,
    _SpeciesRateAggrVarId: u32,
    _QuasiParam:          DerivedAggregate,
    _Assertion:           DerivedAggregate,
    _ParamExprs:          Buff< u32>,
    _FluxExprs:           Buff< u32>,
    _SpeciesExprs:        Buff< u32>,
    _SpeciesRateExprs:    Buff< u32>,
    _ParamIds:            Buff< u64>,
    _FluxIds:             Buff< u64>,
    _SpeciesIds:          Buff< u64>,
    _SpeciesRateIds:      Buff< u64>,
    _SpeciesInitValues:   Buff< Option< f64>>,
}

//-------------------------------------------------------------------------------------------------

impl Folio
{
    // Construct from JSON file
    pub fn  FromJsonFile( path: impl AsRef< Path>) -> Result< Self, String>
    {
        let     pathRef = path.as_ref();
        let     text = std::fs::read_to_string( pathRef)
            .map_err( |e| format!( "Failed to read folio '{}': {}", pathRef.display(), e))?;
        return Self::FromJsonStr( &text);
    }

    // Construct from JSON string
    pub fn  FromJsonStr( jsonText: &str) -> Result< Self, String>
    {
        let     mut raw = FolioJson::default();
        {
            let     mut stream = FixedStream::from( jsonText);
            let     mut parser = Parser::New( &mut stream);
            let     mut field = FieldImp::Null;
            raw.FetchFieldImp( &mut field);
            let     mut json = Json::New( field);
            let     matched = parser.ParseGrammar( &JsonGrammar, &mut json, 0);
            drop( json);
            let     matched = matched.ok_or_else( || {
                format!(
                    "Failed to parse Folio JSON (parsed params={}, flux={}, species={}, rates={}, init={})",
                    raw._ParamAggr.Size(),
                    raw._FluxAggr.Size(),
                    raw._SpeciesAggr.Size(),
                    raw._SpeciesRateAggr.Size(),
                    raw._SpeciesInitValues.Size()
                )
            })?;
            if matched as usize != jsonText.len()
            {
                return Err( format!( "Trailing JSON content after byte {}", matched));
            }
        }

        let     params = raw._ParamAggr.IntoBuff();
        let     fluxes = raw._FluxAggr.IntoBuff();
        let     species = raw._SpeciesAggr.IntoBuff();
        let     speciesRates = raw._SpeciesRateAggr.IntoBuff();
        let     rawInitValues = raw._SpeciesInitValues.IntoBuff();
        let     mut initStash = Stash::< Option< f64>>::WithCapacity( rawInitValues.Size());
        USeg::FromLen( rawInitValues.Size()).Traverse( |i| {
            initStash.Push( rawInitValues[i].0);
        });
        let     initValues = initStash.IntoBuff();

        let     mut repos = ExprRepos::New();
        let     paramAggrVarId = Self::RegisterAggregate( &mut repos, "m_ParamAggr", params.Arr())?;
        let     fluxAggrVarId = Self::RegisterAggregate( &mut repos, "m_FluxAggr", fluxes.Arr())?;
        let     speciesAggrVarId = Self::RegisterAggregate( &mut repos, "m_SpeciesAggr", species.Arr())?;
        let     speciesRateAggrVarId = Self::RegisterAggregate( &mut repos, "m_SpeciesRateAggr", speciesRates.Arr())?;
        let     quasiId = Self::RegisterAggregate( &mut repos, "m_QuasiParam", raw._QuasiParam.Arr())?;
        let     assertionId = Self::RegisterAggregate( &mut repos, "m_Assertion", raw._Assertion.Arr())?;

        let     (paramIds, paramExprs) = Self::ParseAggregateEntries( &mut repos, params.Arr())?;
        let     (fluxIds, fluxExprs) = Self::ParseAggregateEntries( &mut repos, fluxes.Arr())?;
        let     (speciesIds, speciesExprs) = Self::ParseAggregateEntries( &mut repos, species.Arr())?;
        let     (speciesRateIds, mut speciesRateExprs) = Self::ParseAggregateEntries( &mut repos, speciesRates.Arr())?;

        // A named equation parses to a variable reference. Canonize its body,
        // keeping the reference and the external species rate ID stable.
        let     mut bodies = Buff::FromDispenser( speciesRateExprs.Size(), |i| {
            let     root = speciesRateExprs[i];
            let     var = repos.SubVarLinear( speciesRateAggrVarId, i).unwrap();
            if repos.TryAt::< VarExpr>( root).is_some_and( |v| v.VarIndex() == var)
            {
                return repos.VarAttrAt( var).DepExpr();
            }
            return root;
        });
        let     (quasiParam, assertion) = if quasiId == u32::MAX && assertionId == u32::MAX
        {
            quasi::Canonize( &mut repos, paramAggrVarId, speciesAggrVarId, speciesRateAggrVarId, bodies.MutArr())?
        }
        else
        {
            // Saved canonical rates already refer to these exact aggregate members.
            let     params = Self::ParseDerived( &mut repos, quasiId, raw._QuasiParam.Arr())?;
            let     checks = Self::ParseDerived( &mut repos, assertionId, raw._Assertion.Arr())?;
            ( params, checks)
        };
        bodies.USeg().Traverse( |i| {
            let     var = repos.SubVarLinear( speciesRateAggrVarId, i).unwrap();
            if bodies[i] != u32::MAX
            {
                if !repos.VarAttrAt( var).HasDepExpr()
                {
                    speciesRateExprs[i] = bodies[i];
                }
                repos.SetVarDepExpr( var, bodies[i]).unwrap();
            }
        });

        return Ok( Self {
            _Repos:               repos,
            _ParamAggrVarId:      paramAggrVarId,
            _FluxAggrVarId:       fluxAggrVarId,
            _SpeciesAggrVarId:    speciesAggrVarId,
            _SpeciesRateAggrVarId: speciesRateAggrVarId,
            _QuasiParam:          quasiParam,
            _Assertion:           assertion,
            _ParamExprs:          paramExprs,
            _FluxExprs:           fluxExprs,
            _SpeciesExprs:        speciesExprs,
            _SpeciesRateExprs:    speciesRateExprs,
            _ParamIds:            paramIds,
            _FluxIds:             fluxIds,
            _SpeciesIds:          speciesIds,
            _SpeciesRateIds:      speciesRateIds,
            _SpeciesInitValues:   initValues,
        });
    }

    // Register aggregate
    fn  RegisterAggregate(
        repos:   &mut ExprRepos,
        name:    &str,
        entries: Arr< '_, FolioEntry>,
    ) -> Result< u32, String>
    {
        if entries.IsEmpty()
        {
            return Ok( u32::MAX);
        }
        let     mut names = Stash::< String>::WithCapacity( entries.Size());
        USeg::FromLen( entries.Size()).Traverse( |i| {
            names.Push( entries[i]._Name.clone());
        });
        let     namesBuff = names.IntoBuff();
        return repos.AggregateVarCreate( name, namesBuff.Arr())
            .map_err( |e| format!( "Failed to create aggregate '{}': {:?}", name, e));
    }

    // Parse derived
    fn  ParseDerived(
        repos:      &mut ExprRepos,
        aggr:       u32,
        entries:    Arr< '_, FolioEntry>,
    ) -> Result< DerivedAggregate, String>
    {
        let     mut bodies = Stash::WithCapacity( entries.Size());
        let     mut i = 0;
        while i < entries.Size()
        {
            let     entry = &entries[i];
            let     var = repos.SubVarLinear( aggr, i).map_err( |e| e.to_string())?;
            let     root = repos.ParseExpr( &entry._Expr)
                .map_err( |e| format!( "Failed to parse '{}' (id {}): {}", entry._Name, entry._Id, e))?;
            if repos.TryAt::< VarExpr>( root).is_none_or( |v| v.VarIndex() != var)
                || !repos.VarAttrAt( var).HasDepExpr()
            {
                return Err( format!( "Expected a definition for '{}'", entry._Name));
            }
            bodies.Push( repos.VarAttrAt( var).DepExpr());
            i += 1;
        }
        return Ok( DerivedAggregate { _VarId: aggr, _Exprs: bodies.IntoBuff() });
    }

    // Parse aggregate entries
    fn  ParseAggregateEntries(
        repos:   &mut ExprRepos,
        entries: Arr< '_, FolioEntry>,
    ) -> Result< ( Buff< u64>, Buff< u32>), String>
    {
        let     len = entries.Size();
        let     mut ids = Stash::< u64>::WithCapacity( len);
        let     mut exprs = Stash::< u32>::WithCapacity( len);
        let     mut i = 0u32;
        while i < len
        {
            let     entry = &entries[i];
            let     exprId = repos.ParseExpr( &entry._Expr)
                .map_err( |e| format!( "Failed to parse '{}' (id {}): {}", entry._Name, entry._Id, e))?;
            ids.Push( entry._Id);
            exprs.Push( exprId);
            i += 1;
        }
        return Ok( ( ids.IntoBuff(), exprs.IntoBuff()));
    }

    pub fn  Repos( &self) -> &ExprRepos { return &self._Repos; }
    pub fn  ReposMut( &mut self) -> &mut ExprRepos { return &mut self._Repos; }

    pub fn  ParamAggrVarId( &self) -> u32 { return self._ParamAggrVarId; }
    pub fn  FluxAggrVarId( &self) -> u32 { return self._FluxAggrVarId; }
    pub fn  SpeciesAggrVarId( &self) -> u32 { return self._SpeciesAggrVarId; }
    pub fn  SpeciesRateAggrVarId( &self) -> u32 { return self._SpeciesRateAggrVarId; }

    /// Returns `u32::MAX` when no rate needs a parameter.
    pub fn  QuasiParamAggrVarId( &self) -> u32 { return self._QuasiParam._VarId; }

    /// Right-hand sides in the same order as the members of `m_QuasiParam`.
    pub fn  QuasiParamExprs( &self) -> Arr< '_, u32> { return self._QuasiParam._Exprs.Arr(); }

    /// Returns `u32::MAX` when no inequalities were needed.
    pub fn  AssertionAggrVarId( &self) -> u32 { return self._Assertion._VarId; }

    /// Nonzero tests for original divisors and normalization factors. These
    /// use the original bindings, so they can be evaluated before compaction.
    pub fn  AssertionExprs( &self) -> Arr< '_, u32> { return self._Assertion._Exprs.Arr(); }

    /// Read parameter bindings and publish all quasi values together. Recompute
    /// after changing parameters. Species updates can reuse the same values.
    pub fn  ComputeQuasiParams( &self, mut bindings: MutArr< '_, f64>) -> Result< (), EvalError>
    {
        let     count = self.QuasiParamExprs().Size();
        if count == 0
        {
            return Ok( ());
        }
        let     first = self._Repos.VarAttrAt( self.QuasiParamAggrVarId()).SubVarStart();
        if bindings.Size() < first + count
        {
            return Err( EvalError::UndefinedVariable( first + count - 1));
        }
        let     values = self._Repos.EvaluateManyMemoizedOutcomeWithLimits(
            self.QuasiParamExprs(), bindings.Arr(), &EvalLimits::default(),
        )._Value?;
        bindings.Slice( first, count).CopyFrom( values.Arr());
        return Ok( ());
    }

    pub fn  ParamExprs( &self) -> Arr< '_, u32> { return self._ParamExprs.Arr(); }
    pub fn  FluxExprs( &self) -> Arr< '_, u32> { return self._FluxExprs.Arr(); }
    pub fn  SpeciesExprs( &self) -> Arr< '_, u32> { return self._SpeciesExprs.Arr(); }
    pub fn  SpeciesRateExprs( &self) -> Arr< '_, u32> { return self._SpeciesRateExprs.Arr(); }

    pub fn  ParamIds( &self) -> Arr< '_, u64> { return self._ParamIds.Arr(); }
    pub fn  FluxIds( &self) -> Arr< '_, u64> { return self._FluxIds.Arr(); }
    pub fn  SpeciesIds( &self) -> Arr< '_, u64> { return self._SpeciesIds.Arr(); }
    pub fn  SpeciesRateIds( &self) -> Arr< '_, u64> { return self._SpeciesRateIds.Arr(); }

    pub fn  SpeciesInitValues( &self) -> Arr< '_, Option< f64>> { return self._SpeciesInitValues.Arr(); }
}

//-------------------------------------------------------------------------------------------------
