// checkpoint.rs ----------------------------------------------------------------------------------
use crate::flux::{
    FluxFile, FluxFileError, FluxFileFormat, FluxFileMetadata, FluxReadLimits, FluxValue,
};
use crate::labyrinth::decoder::{ DecoderConfig, DecoderInference, DecoderRun, OptimizerKind, PreparedDecoderModel };
use crate::labyrinth::error::{ LabyrinthError, LabyrinthErrorKind };
use crate::silo::{ Arr, Buff, Stash };
use std::path::Path;

// Flux decoder checkpoints and validated restoration of training state.

//-------------------------------------------------------------------------------------------------

pub const K_MODEL_ARTIFACT_SCHEMA: &str = "trellis.labyrinth.model";
pub const K_TRAINING_CHECKPOINT_SCHEMA: &str = "trellis.labyrinth.checkpoint";
pub const K_ARTIFACT_SCHEMA_VERSION: u64 = 1;
pub const K_BYTE_TOKENIZER_ID: &str = "byte-258";

//-------------------------------------------------------------------------------------------------

impl From< FluxFileError> for LabyrinthError
{
    // Convert the source value into the destination representation
    fn  from( err: FluxFileError) -> Self
    {
        return Self::New( LabyrinthErrorKind::BackendExecution, err.to_string());
    }
}

//-------------------------------------------------------------------------------------------------

// Build model artifact file
pub fn  BuildModelArtifactFile( run: &DecoderRun) -> Result< FluxFile, LabyrinthError>
{
    let     payload = BuildPayload( run, None)?;
    return Ok( FluxFile::New(
        K_MODEL_ARTIFACT_SCHEMA,
        K_ARTIFACT_SCHEMA_VERSION,
        payload,
    )?);
}

// Build training checkpoint file
pub fn  BuildTrainingCheckpointFile(
    run: &DecoderRun, dataId: &str,
) -> Result< FluxFile, LabyrinthError>
{
    let     payload = BuildPayload( run, Some( dataId))?;
    return Ok( FluxFile::New(
        K_TRAINING_CHECKPOINT_SCHEMA,
        K_ARTIFACT_SCHEMA_VERSION,
        payload,
    )?);
}

// Encode model artifact
pub fn  EncodeModelArtifact( run: &DecoderRun) -> Result< Buff< u8>, LabyrinthError>
{
    let     file = BuildModelArtifactFile( run)?;
    return Ok( file.Encode( FluxFileFormat::Binary)?);
}

// Encode training checkpoint
pub fn  EncodeTrainingCheckpoint(
    run: &DecoderRun, dataId: &str,
) -> Result< Buff< u8>, LabyrinthError>
{
    let     file = BuildTrainingCheckpointFile( run, dataId)?;
    return Ok( file.Encode( FluxFileFormat::Binary)?);
}

// Save model artifact
pub fn  SaveModelArtifact( run: &DecoderRun, path: &Path) -> Result< (), LabyrinthError>
{
    let     file = BuildModelArtifactFile( run)?;
    file.Save( path)?;
    return Ok( ());
}

// Save training checkpoint
pub fn  SaveTrainingCheckpoint(
    run: &DecoderRun, dataId: &str, path: &Path,
) -> Result< (), LabyrinthError>
{
    let     file = BuildTrainingCheckpointFile( run, dataId)?;
    file.Save( path)?;
    return Ok( ());
}

/// Restore weights from either a model artifact or a training checkpoint's accepted weights.
pub fn  DecodeModelArtifact(
    bytes: Arr< '_, u8>, limits: FluxReadLimits,
) -> Result< DecoderRun, LabyrinthError>
{
    let     file = FluxFile::DecodeWithLimits( bytes, limits)?;
    return RestoreFromFluxFile( &file, false, None, limits._MaxAllocationBytes)?.IntoTrainingRun();
}

// Load model artifact
pub fn  LoadModelArtifact( path: &Path) -> Result< DecoderRun, LabyrinthError>
{
    let     file = FluxFile::Read( path)?;
    return RestoreFromFluxFile( &file, false, None, FluxReadLimits::default()._MaxAllocationBytes)?.IntoTrainingRun();
}

/// Decode either Flux artifact format directly into an inference session.
pub fn  DecodeDecoderInference(
    bytes: Arr< '_, u8>, capacity: u32, limits: FluxReadLimits,
) -> Result< DecoderInference, LabyrinthError>
{
    let     file = FluxFile::DecodeWithLimits( bytes, limits)?;
    return RestoreFromFluxFile( &file, false, None, limits._MaxAllocationBytes)?.IntoInference( capacity);
}

/// Load either a model artifact or accepted weights from a training checkpoint.
pub fn  LoadDecoderInference( path: &Path, capacity: u32) -> Result< DecoderInference, LabyrinthError>
{
    let     file = FluxFile::Read( path)?;
    return RestoreFromFluxFile( &file, false, None, FluxReadLimits::default()._MaxAllocationBytes)?.IntoInference( capacity);
}

// Decode training checkpoint
pub fn  DecodeTrainingCheckpoint(
    bytes: Arr< '_, u8>, expectedDataId: Option< &str>, limits: FluxReadLimits,
) -> Result< DecoderRun, LabyrinthError>
{
    let     file = FluxFile::DecodeWithLimits( bytes, limits)?;
    return RestoreFromFluxFile( &file, true, expectedDataId, limits._MaxAllocationBytes)?.IntoTrainingRun();
}

// Load training checkpoint
pub fn  LoadTrainingCheckpoint(
    path: &Path, expectedDataId: Option< &str>,
) -> Result< DecoderRun, LabyrinthError>
{
    let     file = FluxFile::Read( path)?;
    return RestoreFromFluxFile( &file, true, expectedDataId, FluxReadLimits::default()._MaxAllocationBytes)?.IntoTrainingRun();
}

//-------------------------------------------------------------------------------------------------

// Build payload
fn  BuildPayload(
    run: &DecoderRun, dataId: Option< &str>,
) -> Result< FluxValue, LabyrinthError>
{
    let     model = run.Model();
    let     cfg = model.Config();
    let     regions = model.ParamRegions();

    let     configVal = FluxValue::Record( crate::Buff![
        ("VocabSize", FluxValue::U64( u64::from( cfg.vocab_size))),
        ("ContextLen", FluxValue::U64( u64::from( cfg.context_len))),
        ("ModelWidth", FluxValue::U64( u64::from( cfg.model_width))),
        ("NumHeads", FluxValue::U64( u64::from( cfg.num_heads))),
        ("NumLayers", FluxValue::U64( u64::from( cfg.num_layers))),
        ("FfnWidth", FluxValue::U64( u64::from( cfg.ffn_width))),
        ("BatchSize", FluxValue::U64( u64::from( cfg.batch_size))),
        ("LearningRate", FluxValue::F64( f64::from( cfg.learning_rate))),
        ("LayerNormEps", FluxValue::F64( f64::from( cfg.layer_norm_eps))),
    ]);

    let     tensors = FluxValue::Array( Buff::FromDispenser( regions.Len(), |idx| {
        let     region = &regions[idx];
        let     shape = region.shape.Shape();
        let     shapeArr = FluxValue::Array( Buff::FromDispenser( shape.Rank(), |axis| {
            FluxValue::U64( u64::from( shape.Dim( axis)))
        }));
        let     slice = run.ParamSlice( region);
        let     valsArr = FluxValue::Array( Buff::FromDispenser( region.len, |j| {
            FluxValue::F64( f64::from( slice[j]))
        }));
        return FluxValue::Record( crate::Buff![
            ("Id", FluxValue::U64( u64::from( region.id))),
            ("Name", FluxValue::String( region.name.clone())),
            ("Shape", shapeArr),
            ("Values", valsArr),
        ]);
    }));

    let     mut fields = Stash::WithCapacity( 12);
    fields.Push( ( "Tokenizer", FluxValue::String( K_BYTE_TOKENIZER_ID.into())));
    fields.Push( ( "Precision", FluxValue::String( "f32".into())));
    fields.Push( ( "Layout", FluxValue::String( "row-major".into())));
    fields.Push( ( "WeightRevision", FluxValue::U64( run.Revision())));
    fields.Push( ( "Config", configVal));
    fields.Push( ( "Tensors", tensors));

    if let Some( dataset) = dataId
    {
        let     optimizer = match run.Optimizer()
        {
            OptimizerKind::Sgd => FluxValue::Record( crate::Buff![
                ("Kind", FluxValue::String( "sgd".into())),
                ("LearningRate", FluxValue::F64( f64::from( cfg.learning_rate))),
            ]),
            OptimizerKind::Adam { beta1, beta2, eps } => {
                let     m1 = run.Moment1();
                let     m2 = run.Moment2();
                let     m1Arr = FluxValue::Array( Buff::FromDispenser( m1.Len(), |j| FluxValue::F64( f64::from( m1[j]))));
                let     m2Arr = FluxValue::Array( Buff::FromDispenser( m2.Len(), |j| FluxValue::F64( f64::from( m2[j]))));
                FluxValue::Record( crate::Buff![
                    ("Kind", FluxValue::String( "adam".into())),
                    ("LearningRate", FluxValue::F64( f64::from( cfg.learning_rate))),
                    ("Beta1", FluxValue::F64( f64::from( beta1))),
                    ("Beta2", FluxValue::F64( f64::from( beta2))),
                    ("Eps", FluxValue::F64( f64::from( eps))),
                    ("Moment1", m1Arr),
                    ("Moment2", m2Arr),
                ])
            }
        };
        fields.Push( ( "Optimizer", optimizer));
        fields.Push( ( "CompletedStep", FluxValue::U64( run.StepCount())));
        fields.Push( ( "DataId", FluxValue::String( dataset.into())));
        if let Some( fingerprint) = run.CorpusFingerprint()
        {
            fields.Push( ( "CorpusFingerprint", FluxValue::U64( fingerprint)));
        }
        fields.Push( ( "Cursor", FluxValue::U64( u64::from( run.Cursor()))));
        fields.Push( ( "RngState", FluxValue::U64( run.RngState())));
        fields.Push( ( "LastLoss", FluxValue::F64( f64::from( run.LastLoss()))));
    }

    return Ok( FluxValue::Record( fields.IntoBuff()));
}

/// Owns decoded checkpoint state awaiting validation and installation into a decoder run.
struct RestoredDecoder
{
    _Model:             PreparedDecoderModel,
    _Params:            Buff< f32>,
    _Optimizer:         OptimizerKind,
    _Moment1:           Buff< f32>,
    _Moment2:           Buff< f32>,
    _Revision:          u64,
    _Step:              u64,
    _Cursor:            u32,
    _RngState:          u64,
    _LastLoss:          f32,
    _CorpusFingerprint: Option< u64>,
}

impl RestoredDecoder
{
    // Transfer into training run
    fn  IntoTrainingRun( self) -> Result< DecoderRun, LabyrinthError>
    {
        let     mut run = self._Model.AllocWithParams(
            self._Params.Arr(), self._Step, self._Revision, self._Cursor, self._RngState,
        )?;
        run.SetLastLoss( self._LastLoss);
        if let Some( fingerprint) = self._CorpusFingerprint
        {
            run.BindCorpus( fingerprint);
        }
        if matches!( self._Optimizer, OptimizerKind::Adam { .. })
        {
            run.RestoreAdamState( self._Optimizer, self._Moment1.Arr(), self._Moment2.Arr())?;
        }
        return Ok( run);
    }

    // Transfer into inference
    fn  IntoInference( self, capacity: u32) -> Result< DecoderInference, LabyrinthError>
    {
        return DecoderInference::New( self._Model, self._Params, self._Revision, capacity);
    }
}

// Restore from flux file
fn  RestoreFromFluxFile(
    file: &FluxFile, requireCheckpoint: bool, expectedDataId: Option< &str>, maxBytes: usize,
) -> Result< RestoredDecoder, LabyrinthError>
{
    let     meta = FluxFileMetadata::Extract( file.Metadata())?;
    if meta.SchemaVersion() != K_ARTIFACT_SCHEMA_VERSION
    {
        return Err( LabyrinthError::New(
            LabyrinthErrorKind::InvalidDimension,
            format!( "Unsupported Labyrinth schema version {}", meta.SchemaVersion()),
        ));
    }
    let     schema = meta.Schema();
    let     isCheckpoint = schema == K_TRAINING_CHECKPOINT_SCHEMA;
    let     isModel = schema == K_MODEL_ARTIFACT_SCHEMA;
    if requireCheckpoint && !isCheckpoint
    {
        return Err( LabyrinthError::New(
            LabyrinthErrorKind::InvalidDimension,
            format!( "Expected training checkpoint schema, found '{}'", schema),
        ));
    }
    if !isCheckpoint && !isModel
    {
        return Err( LabyrinthError::New(
            LabyrinthErrorKind::InvalidDimension,
            format!( "Unrecognized Labyrinth schema '{}'", schema),
        ));
    }

    let     payload = file.Payload();
    if payload.Get( "Tokenizer")?.Text()? != K_BYTE_TOKENIZER_ID
    {
        return Err( LabyrinthError::New(
            LabyrinthErrorKind::InvalidDimension,
            "Unsupported tokenizer identifier in Labyrinth artifact",
        ));
    }
    if payload.Get( "Precision")?.Text()? != "f32"
        || payload.Get( "Layout")?.Text()? != "row-major"
    {
        return Err( LabyrinthError::New(
            LabyrinthErrorKind::InvalidDimension,
            "Unsupported tensor precision or layout in Labyrinth artifact",
        ));
    }

    let     weightRevision = payload.Get( "WeightRevision")?.UInt()?;
    let     cfgVal = payload.Get( "Config")?;
    let     config = DecoderConfig {
        vocab_size:     ToU32( cfgVal.Get( "VocabSize")?.UInt()?, "VocabSize")?,
        context_len:    ToU32( cfgVal.Get( "ContextLen")?.UInt()?, "ContextLen")?,
        model_width:    ToU32( cfgVal.Get( "ModelWidth")?.UInt()?, "ModelWidth")?,
        num_heads:      ToU32( cfgVal.Get( "NumHeads")?.UInt()?, "NumHeads")?,
        num_layers:     ToU32( cfgVal.Get( "NumLayers")?.UInt()?, "NumLayers")?,
        ffn_width:      ToU32( cfgVal.Get( "FfnWidth")?.UInt()?, "FfnWidth")?,
        batch_size:     ToU32( cfgVal.Get( "BatchSize")?.UInt()?, "BatchSize")?,
        learning_rate:  NarrowF32( cfgVal.Get( "LearningRate")?.Real()?, "LearningRate")?,
        layer_norm_eps: NarrowF32( cfgVal.Get( "LayerNormEps")?.Real()?, "LayerNormEps")?,
    };
    let     model = PreparedDecoderModel::PrepareWithAllocationLimit( config, maxBytes)?;
    let     regions = model.ParamRegions();

    let     tensorsVal = payload.Get( "Tensors")?.Items()?;
    if tensorsVal.Len() != regions.Len()
    {
        return Err( LabyrinthError::New(
            LabyrinthErrorKind::ElementCountMismatch,
            format!(
                "Tensor table count mismatch: expected {}, got {}",
                regions.Len(),
                tensorsVal.Len()
            ),
        ));
    }

    let     mut seenIds = Buff::FromDispenser( regions.Len(), |_| false);

    let     mut t = 0u32;
    while t < tensorsVal.Len()
    {
        let     rec = &tensorsVal[t];
        let     id = ToU32( rec.Get( "Id")?.UInt()?, "Tensor Id")?;
        if id >= regions.Len()
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                format!( "Tensor ID {} out of bounds ({})", id, regions.Len()),
            ));
        }
        if seenIds[id]
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                format!( "Duplicate tensor ID {} in Labyrinth artifact", id),
            ));
        }
        seenIds[id] = true;

        let     region = &regions[id];
        let     name = rec.Get( "Name")?.Text()?;
        if name != region.name.as_str()
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                format!( "Tensor name mismatch for ID {}: expected '{}', got '{}'", id, region.name, name),
            ));
        }

        let     shapeItems = rec.Get( "Shape")?.Items()?;
        let     expectedShape = region.shape.Shape();
        if shapeItems.Len() != expectedShape.Rank()
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                format!( "Tensor '{}' rank mismatch", region.name),
            ));
        }
        let     mut axis = 0u32;
        while axis < shapeItems.Len()
        {
            let     dim = ToU32( shapeItems[axis].UInt()?, "Shape dim")?;
            if dim != expectedShape.Dim( axis)
            {
                return Err( LabyrinthError::New(
                    LabyrinthErrorKind::InvalidDimension,
                    format!(
                        "Tensor '{}' axis {} mismatch: expected {}, got {}",
                        region.name,
                        axis,
                        expectedShape.Dim( axis),
                        dim
                    ),
                ));
            }
            axis += 1;
        }

        let     values = rec.Get( "Values")?.Items()?;
        if values.Len() != region.len
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::ElementCountMismatch,
                format!(
                    "Tensor '{}' value count mismatch: expected {}, got {}",
                    region.name,
                    region.len,
                    values.Len()
                ),
            ));
        }

        let     mut j = 0u32;
        while j < region.len
        {
            let     num = values[j].Real()?;
            NarrowF32( num, "Tensor scalar")?;
            j += 1;
        }

        t += 1;
    }

    let     mut step = 0u64;
    let     mut cursor = 0u32;
    let     mut rngState = 0u64;
    let     mut lastLoss = 0.0f32;
    let     mut corpusFingerprint = None;
    let     mut optimizer = OptimizerKind::Sgd;
    let     mut moment1 = Buff::New();
    let     mut moment2 = Buff::New();
    if isCheckpoint && requireCheckpoint
    {
        let     opt = payload.Get( "Optimizer")?;
        let     kindStr = opt.Get( "Kind")?.Text()?;
        let     optLr = NarrowF32( opt.Get( "LearningRate")?.Real()?, "Optimizer LearningRate")?;
        if optLr != config.learning_rate
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "Checkpoint optimizer learning rate does not match model config",
            ));
        }
        if kindStr == "sgd"
        {
            optimizer = OptimizerKind::Sgd;
        }
        else if kindStr == "adam"
        {
            let     beta1 = NarrowF32( opt.Get( "Beta1")?.Real()?, "Adam Beta1")?;
            let     beta2 = NarrowF32( opt.Get( "Beta2")?.Real()?, "Adam Beta2")?;
            let     eps = NarrowF32( opt.Get( "Eps")?.Real()?, "Adam Eps")?;
            optimizer = OptimizerKind::Adam { beta1, beta2, eps };
            optimizer.Validate()?;
            let     m1Items = opt.Get( "Moment1")?.Items()?;
            let     m2Items = opt.Get( "Moment2")?.Items()?;
            if m1Items.Len() != model.TotalParams() || m2Items.Len() != model.TotalParams()
            {
                return Err( LabyrinthError::New(
                    LabyrinthErrorKind::ElementCountMismatch,
                    "Checkpoint Adam moment length mismatch",
                ));
            }
            let     mut m1Buf = Buff::FromDispenser( model.TotalParams(), |_| 0.0f32);
            let     mut m2Buf = Buff::FromDispenser( model.TotalParams(), |_| 0.0f32);
            let     mut idx = 0u32;
            while idx < model.TotalParams()
            {
                m1Buf[idx] = NarrowF32( m1Items[idx].Real()?, "Adam Moment1 scalar")?;
                m2Buf[idx] = NarrowF32( m2Items[idx].Real()?, "Adam Moment2 scalar")?;
                idx += 1;
            }
            moment1 = m1Buf;
            moment2 = m2Buf;
        }
        else
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "Unsupported optimizer kind in training checkpoint",
            ));
        }
        let     dataId = payload.Get( "DataId")?.Text()?;
        if let Some( expected) = expectedDataId && dataId != expected
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                format!( "Checkpoint DataId '{}' does not match expected '{}'", dataId, expected),
            ));
        }
        corpusFingerprint = payload.Get( "CorpusFingerprint").ok().map( FluxValue::UInt).transpose()?;
        step = payload.Get( "CompletedStep")?.UInt()?;
        cursor = ToU32( payload.Get( "Cursor")?.UInt()?, "Cursor")?;
        rngState = payload.Get( "RngState")?.UInt()?;
        lastLoss = NarrowF32( payload.Get( "LastLoss")?.Real()?, "LastLoss")?;
    }

    let     mut stagedParams = Buff::FromDispenser( model.TotalParams(), |_| 0.0f32);
    let     mut index = 0;
    while index < tensorsVal.Len()
    {
        let     rec = &tensorsVal[index];
        let     region = &regions[rec.Get( "Id")?.UInt()? as u32];
        let     values = rec.Get( "Values")?.Items()?;
        values.USeg().Traverse( |item| {
            stagedParams[region.offset + item] = values[item].Real().expect( "validated scalar") as f32;
        });
        index += 1;
    }
    return Ok( RestoredDecoder {
        _Model:             model,
        _Params:            stagedParams,
        _Optimizer:         optimizer,
        _Moment1:           moment1,
        _Moment2:           moment2,
        _Revision:          weightRevision,
        _Step:              step,
        _Cursor:            cursor,
        _RngState:          rngState,
        _LastLoss:          lastLoss,
        _CorpusFingerprint: corpusFingerprint,
    });
}

// Convert to u32
fn  ToU32( value: u64, label: &str) -> Result< u32, LabyrinthError>
{
    return u32::try_from( value).map_err( |_| {
        LabyrinthError::New(
            LabyrinthErrorKind::ShapeOverflow,
            format!( "{} value {} exceeds u32 capacity", label, value),
        )
    });
}

// Narrow f32
fn  NarrowF32( value: f64, label: &str) -> Result< f32, LabyrinthError>
{
    if !value.is_finite()
    {
        return Err( LabyrinthError::New(
            LabyrinthErrorKind::NonFiniteValue,
            format!( "{} scalar is non-finite", label),
        ));
    }
    let     narrowed = value as f32;
    if !narrowed.is_finite()
    {
        return Err( LabyrinthError::New(
            LabyrinthErrorKind::NonFiniteValue,
            format!( "{} scalar {} overflows f32 range", label, value),
        ));
    }
    return Ok( narrowed);
}

//-------------------------------------------------------------------------------------------------
