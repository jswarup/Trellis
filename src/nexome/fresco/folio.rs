// folio.rs ---------------------------------------------------------------------------------------
use	crate::flux::{ FieldImp, FixedStream, FluxError, IFluxImportSink, IFluxImportSource, IObjectImport };
use	crate::fresco::ExprRepos;
use	crate::shard::{ Json, JsonGrammar, Parser };
use	crate::silo::{ Arr, Buff, Stash, USeg };
use	std::path::Path;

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
    fn  FetchFieldImp< 'a>( &'a mut self, field: &mut FieldImp< 'a>)
    {
        *field = FieldImp::Obj( Box::new( self));
    }
}

//-------------------------------------------------------------------------------------------------

#[derive( Clone, Copy, Debug, Default, PartialEq)]
struct FolioInitVal( pub Option< f64>);

impl IFluxImportSink for FolioInitVal
{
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
    _SpeciesInitValues: Stash< FolioInitVal>,
}

impl IObjectImport for &mut FolioJson
{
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
    fn  FetchFieldImp< 'a>( &'a mut self, field: &mut FieldImp< 'a>)
    {
        *field = FieldImp::Obj( Box::new( self));
    }
}

//-------------------------------------------------------------------------------------------------

/// A biological/mathematical system folio loaded into `Fresco`'s `ExprRepos`, where
/// `m_ParamAggr`, `m_FluxAggr`, `m_SpeciesAggr`, and `m_SpeciesRateAggr` are each
/// materialized as an aggregate `Variable` whose elements are its named member variables.
pub struct Folio
{
    _Repos:               ExprRepos,
    _ParamAggrVarId:      u32,
    _FluxAggrVarId:       u32,
    _SpeciesAggrVarId:    u32,
    _SpeciesRateAggrVarId: u32,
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
    pub fn  FromJsonFile( path: impl AsRef< Path>) -> Result< Self, String>
    {
        let     pathRef = path.as_ref();
        let     text = std::fs::read_to_string( pathRef)
            .map_err( |e| format!( "Failed to read folio '{}': {}", pathRef.display(), e))?;
        return Self::FromJsonStr( &text);
    }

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

        let     (paramIds, paramExprs) = Self::ParseAggregateEntries( &mut repos, params.Arr())?;
        let     (fluxIds, fluxExprs) = Self::ParseAggregateEntries( &mut repos, fluxes.Arr())?;
        let     (speciesIds, speciesExprs) = Self::ParseAggregateEntries( &mut repos, species.Arr())?;
        let     (speciesRateIds, speciesRateExprs) = Self::ParseAggregateEntries( &mut repos, speciesRates.Arr())?;

        return Ok( Self {
            _Repos:               repos,
            _ParamAggrVarId:      paramAggrVarId,
            _FluxAggrVarId:       fluxAggrVarId,
            _SpeciesAggrVarId:    speciesAggrVarId,
            _SpeciesRateAggrVarId: speciesRateAggrVarId,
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

    fn  RegisterAggregate(
        repos:   &mut ExprRepos,
        name:    &str,
        entries: Arr< '_, FolioEntry>,
    ) -> Result< u32, String>
    {
        let     mut names = Stash::< String>::WithCapacity( entries.Size());
        USeg::FromLen( entries.Size()).Traverse( |i| {
            names.Push( entries[i]._Name.clone());
        });
        let     namesBuff = names.IntoBuff();
        return repos.AggregateVarCreate( name, namesBuff.Arr())
            .map_err( |e| format!( "Failed to create aggregate '{}': {:?}", name, e));
    }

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
