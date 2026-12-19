// labyrinth.rs -------------------------------------------------------------------------------------
//! Python bindings for Labyrinth byte-corpus preparation, decoder training,
//! Flux checkpoint round-trips, and cached generation with explicit copy boundaries.

use crate::flux::FluxReadLimits;
use crate::labyrinth::{
    BuildModelArtifactFile, BuildTrainingCheckpointFile, ByteCorpus, DecodeByteTokens,
    DecodeDecoderInference, DecodeTrainingCheckpoint, DecoderConfig, DecoderInference, DecoderRun,
    DecoderStepReport, DecoderStopReason, EncodeFramedDocument, GenerationReport,
    GenerationRequest, GenerationStopReason, K_BYTE_VOCAB_SIZE, K_DEFAULT_LAYER_NORM_EPS,
    LabyrinthError, LoadDecoderInference, LoadModelArtifact, LoadTrainingCheckpoint,
    PreparedDecoderModel, SaveModelArtifact, SaveTrainingCheckpoint,
};
use crate::silo::Arr;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyList};
use std::path::Path;

// Python byte-corpus, decoder training/checkpoint, and cached inference wrappers.

//-------------------------------------------------------------------------------------------------

// Convert to py err
fn ToPyErr( err: LabyrinthError) -> PyErr
{
    return PyValueError::new_err( err.to_string());
}

// Extract byte vec
fn ExtractByteVec( obj: &Bound< '_, PyAny>) -> PyResult< Vec< u8>>
{
    if let Ok( bytes) = obj.extract::< Vec< u8>>()
    {
        return Ok( bytes);
    }
    if let Ok( s) = obj.extract::< String>()
    {
        return Ok( s.into_bytes());
    }
    return Err( PyValueError::new_err( "Expected bytes or str for byte-tokenized document"));
}

// Extract f32 vec
fn ExtractF32Vec( obj: &Bound< '_, PyAny>) -> PyResult< Vec< f32>>
{
    if let Ok( vals) = obj.extract::< Vec< f32>>()
    {
        return Ok( vals);
    }
    if obj.hasattr( "tolist")?
    {
        let     flat = obj.call_method0( "ravel")?.call_method0( "tolist")?;
        return flat.extract::< Vec< f32>>();
    }
    return Err( PyValueError::new_err( "Expected sequence or NumPy array of floats"));
}

// Decoder stop to string
fn DecoderStopToStr( stop: DecoderStopReason) -> &'static str
{
    return match stop
    {
        DecoderStopReason::Completed => "Completed",
        DecoderStopReason::BudgetReached => "BudgetReached",
        DecoderStopReason::Cancelled => "Cancelled",
    };
}

// Generation stop to string
fn GenerationStopToStr( stop: GenerationStopReason) -> &'static str
{
    return match stop
    {
        GenerationStopReason::BudgetReached => "BudgetReached",
        GenerationStopReason::EndMarker => "EndMarker",
        GenerationStopReason::ContextLimit => "ContextLimit",
        GenerationStopReason::Cancelled => "Cancelled",
    };
}

//-------------------------------------------------------------------------------------------------

/// Document-split local byte corpus producing single-document shifted context windows.
#[pyclass( name = "ByteCorpus")]
pub struct PyByteCorpus
{
    _Inner: ByteCorpus,
}

#[pymethods]
impl PyByteCorpus
{
    // Default fixture
    #[staticmethod]
    #[pyo3( signature = (context_len=32))]
    pub fn default_fixture( context_len: u32) -> PyResult< Self>
    {
        let     inner = ByteCorpus::DefaultFixture( context_len).map_err( ToPyErr)?;
        return Ok( Self { _Inner: inner });
    }

    // Construct from documents
    #[staticmethod]
    #[pyo3( signature = (train_docs, val_docs, context_len=32))]
    pub fn from_documents(
        train_docs: Vec< Py< PyAny>>,
        val_docs: Vec< Py< PyAny>>,
        context_len: u32,
        py: Python< '_>,
    ) -> PyResult< Self>
    {
        let     mut trainBufs = Vec::with_capacity( train_docs.len());
        for doc in &train_docs
        {
            trainBufs.push( ExtractByteVec( doc.bind( py))?);
        }
        let     mut valBufs = Vec::with_capacity( val_docs.len());
        for doc in &val_docs
        {
            valBufs.push( ExtractByteVec( doc.bind( py))?);
        }
        let     trainArrs: Vec< Arr< '_, u8>> = trainBufs.iter().map( |v| Arr::from( &v[..])).collect();
        let     valArrs: Vec< Arr< '_, u8>> = valBufs.iter().map( |v| Arr::from( &v[..])).collect();
        let     inner = ByteCorpus::FromDocuments(
            Arr::from( &trainArrs[..]),
            Arr::from( &valArrs[..]),
            context_len,
        )
        .map_err( ToPyErr)?;
        return Ok( Self { _Inner: inner });
    }

    #[getter]
    pub fn context_len( &self) -> u32 { return self._Inner.ContextLen(); }

    // Train windows
    #[getter]
    pub fn train_windows( &self) -> u32 { return self._Inner.TrainWindowCount(); }

    #[getter]
    pub fn val_windows( &self) -> u32 { return self._Inner.ValWindowCount(); }

    #[getter]
    pub fn fingerprint( &self) -> u64 { return self._Inner.Fingerprint(); }

    // Build a corpus representation with context length and window counts
    fn __repr__( &self) -> String
    {
        return format!(
            "ByteCorpus(context_len={}, train_windows={}, val_windows={})",
            self._Inner.ContextLen(),
            self._Inner.TrainWindowCount(),
            self._Inner.ValWindowCount(),
        );
    }
}

//-------------------------------------------------------------------------------------------------

/// Read-only prepared Labyrinth transformer decoder topology.
#[pyclass( name = "DecoderModel")]
#[derive( Clone)]
pub struct PyDecoderModel
{
    _Inner: PreparedDecoderModel,
}

#[pymethods]
impl PyDecoderModel
{
    #[new]
    #[pyo3( signature = (
        vocab_size=K_BYTE_VOCAB_SIZE,
        context_len=32,
        model_width=32,
        num_heads=2,
        num_layers=1,
        ffn_width=128,
        batch_size=4,
        learning_rate=0.2,
        layer_norm_eps=K_DEFAULT_LAYER_NORM_EPS,
    ))]
    // Construct PyDecoderModel
    #[allow( clippy::too_many_arguments)]
    pub fn new(
        vocab_size: u32,
        context_len: u32,
        model_width: u32,
        num_heads: u32,
        num_layers: u32,
        ffn_width: u32,
        batch_size: u32,
        learning_rate: f32,
        layer_norm_eps: f32,
    ) -> PyResult< Self>
    {
        let     config = DecoderConfig {
            vocab_size,
            context_len,
            model_width,
            num_heads,
            num_layers,
            ffn_width,
            batch_size,
            learning_rate,
            layer_norm_eps,
        };
        let     inner = PreparedDecoderModel::Prepare( config).map_err( ToPyErr)?;
        return Ok( Self { _Inner: inner });
    }

    // Fixture default
    #[staticmethod]
    #[pyo3( signature = (batch_size=4, learning_rate=0.2))]
    pub fn fixture_default( batch_size: u32, learning_rate: f32) -> PyResult< Self>
    {
        let     config = DecoderConfig::FixtureDefault( batch_size, learning_rate);
        let     inner = PreparedDecoderModel::Prepare( config).map_err( ToPyErr)?;
        return Ok( Self { _Inner: inner });
    }

    #[getter]
    pub fn total_params( &self) -> u32 { return self._Inner.TotalParams(); }

    #[getter]
    pub fn vocab_size( &self) -> u32 { return self._Inner.Config().vocab_size; }

    #[getter]
    pub fn context_len( &self) -> u32 { return self._Inner.Config().context_len; }

    #[getter]
    pub fn model_width( &self) -> u32 { return self._Inner.Config().model_width; }

    #[getter]
    pub fn num_heads( &self) -> u32 { return self._Inner.Config().num_heads; }

    #[getter]
    pub fn num_layers( &self) -> u32 { return self._Inner.Config().num_layers; }

    #[getter]
    pub fn ffn_width( &self) -> u32 { return self._Inner.Config().ffn_width; }

    #[getter]
    pub fn batch_size( &self) -> u32 { return self._Inner.Config().batch_size; }

    #[getter]
    pub fn learning_rate( &self) -> f32 { return self._Inner.Config().learning_rate; }

    // Allocate init
    #[pyo3( signature = (seed=1))]
    pub fn alloc_init( &self, seed: u64) -> PyResult< PyDecoderRun>
    {
        let     run = self._Inner.AllocInit( seed).map_err( ToPyErr)?;
        return Ok( PyDecoderRun { _Inner: run });
    }

    /// Copies values from `params` into an independently owned `DecoderRun`.
    #[pyo3( signature = (params, step=0, revision=0, cursor=0, rng_state=1))]
    pub fn alloc_with_params(
        &self,
        params: &Bound< '_, PyAny>,
        step: u64,
        revision: u64,
        cursor: u32,
        rng_state: u64,
    ) -> PyResult< PyDecoderRun>
    {
        let     copied = ExtractF32Vec( params)?;
        let     run = self
            ._Inner
            .AllocWithParams( Arr::from( &copied[..]), step, revision, cursor, rng_state)
            .map_err( ToPyErr)?;
        return Ok( PyDecoderRun { _Inner: run });
    }

    // Build the decoder model representation from its configuration and parameter count
    fn __repr__( &self) -> String
    {
        let     cfg = self._Inner.Config();
        return format!(
            "DecoderModel(vocab={}, ctx={}, d={}, heads={}, layers={}, params={})",
            cfg.vocab_size, cfg.context_len, cfg.model_width, cfg.num_heads, cfg.num_layers,
            self._Inner.TotalParams(),
        );
    }
}

//-------------------------------------------------------------------------------------------------

/// Bounded report from a Labyrinth decoder training step or corpus run.
#[pyclass( name = "DecoderStepReport")]
#[derive( Clone)]
pub struct PyDecoderStepReport
{
    #[pyo3( get)]
    pub revision:     u64,
    #[pyo3( get)]
    pub step:         u64,
    #[pyo3( get)]
    pub loss:         f32,
    #[pyo3( get)]
    pub valid_tokens: u32,
    #[pyo3( get)]
    pub cursor:       u32,
    #[pyo3( get)]
    pub rng_state:    u64,
    #[pyo3( get)]
    pub stop_reason:  String,
    #[pyo3( get)]
    pub backend:      String,
}

impl From< DecoderStepReport> for PyDecoderStepReport
{
    // Convert the source value into the destination representation
    fn  from( report: DecoderStepReport) -> Self
    {
        return Self {
            revision:     report.revision,
            step:         report.step,
            loss:         report.loss,
            valid_tokens: report.valid_tokens,
            cursor:       report.cursor,
            rng_state:    report.rng_state,
            stop_reason:  DecoderStopToStr( report.stop_reason).to_owned(),
            backend:      report.backend_label.to_owned(),
        };
    }
}

#[pymethods]
impl PyDecoderStepReport
{
    // Build a training report representation with revision, loss, and stop reason
    fn __repr__( &self) -> String
    {
        return format!(
            "DecoderStepReport(step={}, rev={}, loss={:.4}, stop={})",
            self.step, self.revision, self.loss, self.stop_reason,
        );
    }
}

//-------------------------------------------------------------------------------------------------

/// Exclusive owner of live Labyrinth decoder weights, staged updates, cursor, and RNG state.
#[pyclass( name = "DecoderRun")]
pub struct PyDecoderRun
{
    _Inner: DecoderRun,
}

#[pymethods]
impl PyDecoderRun
{
    // Execute one bounded step
    #[getter]
    pub fn step( &self) -> u64 { return self._Inner.StepCount(); }

    #[getter]
    pub fn revision( &self) -> u64 { return self._Inner.Revision(); }

    #[getter]
    pub fn cursor( &self) -> u32 { return self._Inner.Cursor(); }

    #[getter]
    pub fn rng_state( &self) -> u64 { return self._Inner.RngState(); }

    #[getter]
    pub fn last_loss( &self) -> f32 { return self._Inner.LastLoss(); }

    #[getter]
    pub fn total_params( &self) -> u32 { return self._Inner.Model().TotalParams(); }

    #[getter]
    pub fn model( &self) -> PyDecoderModel
    {
        return PyDecoderModel { _Inner: self._Inner.Model().clone() };
    }

    /// Returns a fresh Python list copy of the accepted parameter vector.
    pub fn params_list( &self) -> Vec< f32>
    {
        let     slice: &[f32] = self._Inner.Params().into();
        return slice.to_vec();
    }

    /// Returns a freshly allocated 1D NumPy float32 ndarray copy of accepted parameters.
    pub fn params_numpy( &self, py: Python< '_>) -> PyResult< Py< PyAny>>
    {
        let     np = py.import( "numpy")?;
        let     pyList = PyList::new( py, self.params_list())?;
        let     arr = np.call_method1( "array", ( pyList, np.getattr( "float32")?))?;
        return Ok( arr.unbind());
    }

    // Train corpus
    pub fn train_corpus( &mut self, corpus: &PyByteCorpus, max_updates: u32) -> PyResult< PyDecoderStepReport>
    {
        let     report = self._Inner.TrainCorpus( &corpus._Inner, max_updates, None).map_err( ToPyErr)?;
        return Ok( report.into());
    }

    // Evaluate corpus
    #[pyo3( signature = (corpus, validation=true))]
    pub fn evaluate_corpus( &mut self, corpus: &PyByteCorpus, validation: bool) -> PyResult< f32>
    {
        return self._Inner.EvaluateCorpus( &corpus._Inner, validation).map_err( ToPyErr);
    }

    // Step batch
    pub fn step_batch(
        &mut self,
        inputs: Vec< u32>,
        targets: Vec< u32>,
        next_cursor: u32,
    ) -> PyResult< PyDecoderStepReport>
    {
        let     report = self
            ._Inner
            .StepBatch( Arr::from( &inputs[..]), Arr::from( &targets[..]), next_cursor, None)
            .map_err( ToPyErr)?;
        return Ok( report.into());
    }

    /// Allocates an inference session from an independent snapshot copy of accepted weights.
    #[pyo3( signature = (context_capacity=32))]
    pub fn alloc_inference( &self, context_capacity: u32) -> PyResult< PyDecoderInference>
    {
        let     session = self._Inner.AllocInference( context_capacity).map_err( ToPyErr)?;
        return Ok( PyDecoderInference { _Inner: session });
    }

    // Save model
    pub fn save_model( &self, path: &str) -> PyResult< ()>
    {
        return SaveModelArtifact( &self._Inner, Path::new( path)).map_err( ToPyErr);
    }

    // Save checkpoint
    pub fn save_checkpoint( &self, data_id: &str, path: &str) -> PyResult< ()>
    {
        return SaveTrainingCheckpoint( &self._Inner, data_id, Path::new( path)).map_err( ToPyErr);
    }

    // Encode model
    pub fn encode_model< 'py>( &self, py: Python< 'py>) -> PyResult< Bound< 'py, PyBytes>>
    {
        let     file = BuildModelArtifactFile( &self._Inner).map_err( ToPyErr)?;
        let     bytes = file
            .Encode( crate::flux::FluxFileFormat::Binary)
            .map_err( |e| ToPyErr( e.into()))?;
        let     slice: &[u8] = bytes.Arr().into();
        return Ok( PyBytes::new( py, slice));
    }

    // Encode checkpoint
    pub fn encode_checkpoint< 'py>( &self, py: Python< 'py>, data_id: &str) -> PyResult< Bound< 'py, PyBytes>>
    {
        let     file = BuildTrainingCheckpointFile( &self._Inner, data_id).map_err( ToPyErr)?;
        let     bytes = file
            .Encode( crate::flux::FluxFileFormat::Binary)
            .map_err( |e| ToPyErr( e.into()))?;
        let     slice: &[u8] = bytes.Arr().into();
        return Ok( PyBytes::new( py, slice));
    }

    // Load model
    #[staticmethod]
    pub fn load_model( path: &str) -> PyResult< Self>
    {
        let     run = LoadModelArtifact( Path::new( path)).map_err( ToPyErr)?;
        return Ok( Self { _Inner: run });
    }

    // Load checkpoint
    #[staticmethod]
    #[pyo3( signature = (path, expected_data_id=None))]
    pub fn load_checkpoint( path: &str, expected_data_id: Option< &str>) -> PyResult< Self>
    {
        let     run = LoadTrainingCheckpoint( Path::new( path), expected_data_id).map_err( ToPyErr)?;
        return Ok( Self { _Inner: run });
    }

    // Decode checkpoint
    #[staticmethod]
    #[pyo3( signature = (data, expected_data_id=None))]
    pub fn decode_checkpoint( data: &[u8], expected_data_id: Option< &str>) -> PyResult< Self>
    {
        let     run = DecodeTrainingCheckpoint(
            Arr::from( data), expected_data_id, FluxReadLimits::default(),
        )
        .map_err( ToPyErr)?;
        return Ok( Self { _Inner: run });
    }

    // Build the decoder run representation from its training progress
    fn __repr__( &self) -> String
    {
        return format!(
            "DecoderRun(step={}, revision={}, cursor={}, last_loss={:.4})",
            self._Inner.StepCount(),
            self._Inner.Revision(),
            self._Inner.Cursor(),
            self._Inner.LastLoss(),
        );
    }
}

//-------------------------------------------------------------------------------------------------

/// Bounded report from a cached CPU generation request.
#[pyclass( name = "GenerationReport")]
#[derive( Clone)]
pub struct PyGenerationReport
{
    #[pyo3( get)]
    pub request_id:  u64,
    #[pyo3( get)]
    pub revision:    u64,
    #[pyo3( get)]
    pub requested:   u32,
    #[pyo3( get)]
    pub generated:   u32,
    #[pyo3( get)]
    pub position:    u32,
    #[pyo3( get)]
    pub stop_reason: String,
    #[pyo3( get)]
    pub backend:     String,
}

impl From< GenerationReport> for PyGenerationReport
{
    // Convert the source value into the destination representation
    fn  from( report: GenerationReport) -> Self
    {
        return Self {
            request_id:  report.request_id,
            revision:    report.revision,
            requested:   report.requested,
            generated:   report.generated,
            position:    report.position,
            stop_reason: GenerationStopToStr( report.stop_reason).to_owned(),
            backend:     report.backend_label.to_owned(),
        };
    }
}

#[pymethods]
impl PyGenerationReport
{
    // Build the generation report representation from its request and outcome
    fn __repr__( &self) -> String
    {
        return format!(
            "GenerationReport(req={}, rev={}, generated={}, pos={}, stop={})",
            self.request_id, self.revision, self.generated, self.position, self.stop_reason,
        );
    }
}

//-------------------------------------------------------------------------------------------------

/// Stateful single-session cached CPU decoder inference owning its KV cache and score copy.
#[pyclass( name = "DecoderInference")]
pub struct PyDecoderInference
{
    _Inner: DecoderInference,
}

#[pymethods]
impl PyDecoderInference
{
    // Load the requested resource
    #[staticmethod]
    #[pyo3( signature = (path, capacity=32))]
    pub fn load( path: &str, capacity: u32) -> PyResult< Self>
    {
        let     inner = LoadDecoderInference( Path::new( path), capacity).map_err( ToPyErr)?;
        return Ok( Self { _Inner: inner });
    }

    // Decode the encoded input
    #[staticmethod]
    #[pyo3( signature = (data, capacity=32))]
    pub fn decode( data: &[u8], capacity: u32) -> PyResult< Self>
    {
        let     inner = DecodeDecoderInference(
            Arr::from( data), capacity, FluxReadLimits::default(),
        )
        .map_err( ToPyErr)?;
        return Ok( Self { _Inner: inner });
    }

    #[getter]
    pub fn revision( &self) -> u64 { return self._Inner.Revision(); }

    #[getter]
    pub fn position( &self) -> u32 { return self._Inner.Position(); }

    #[getter]
    pub fn capacity( &self) -> u32 { return self._Inner.Capacity(); }

    pub fn tokens( &self) -> Vec< u32>
    {
        let     slice: &[u32] = self._Inner.Tokens().into();
        return slice.to_vec();
    }

    // Copy the accepted generated token IDs into a Python-owned list
    pub fn generated_tokens( &self) -> Vec< u32>
    {
        let     slice: &[u32] = self._Inner.GeneratedTokens().into();
        return slice.to_vec();
    }

    // Decode the generated byte tokens into a Python string
    pub fn generated_text( &self) -> PyResult< String>
    {
        let     bytes = DecodeByteTokens( self._Inner.GeneratedTokens()).map_err( ToPyErr)?;
        let     slice: &[u8] = bytes.Arr().into();
        return Ok( String::from_utf8_lossy( slice).into_owned());
    }

    /// Returns a fresh Python list copy of the committed next-token logits.
    pub fn scores( &self) -> Vec< f32>
    {
        let     slice: &[f32] = self._Inner.Scores().into();
        return slice.to_vec();
    }

    /// Returns a fresh NumPy float32 copy of the committed next-token logits.
    pub fn scores_numpy( &self, py: Python< '_>) -> PyResult< Py< PyAny>>
    {
        let     np = py.import( "numpy")?;
        let     pyList = PyList::new( py, self.scores())?;
        let     arr = np.call_method1( "array", ( pyList, np.getattr( "float32")?))?;
        return Ok( arr.unbind());
    }

    // Populate the inference cache with the prompt
    #[pyo3( signature = (prompt_tokens=None))]
    pub fn prefill( &mut self, prompt_tokens: Option< Vec< u32>>) -> PyResult< ()>
    {
        let     tokens = prompt_tokens.unwrap_or_default();
        return self._Inner.Prefill( Arr::from( &tokens[..]), None).map_err( ToPyErr);
    }

    // Prefill bytes
    pub fn prefill_bytes( &mut self, data: &Bound< '_, PyAny>) -> PyResult< ()>
    {
        let     bytes = ExtractByteVec( data)?;
        let     framed = EncodeFramedDocument( Arr::from( &bytes[..]));
        // Exclude trailing EOS so generation continues naturally from the byte prefix.
        let     prefix = framed.Arr().Slice( 0, framed.Len() - 1);
        return self._Inner.Prefill( prefix, None).map_err( ToPyErr);
    }

    // Generate tokens within the requested budget
    #[pyo3( signature = (max_new_tokens, context_limit=None, request_id=1))]
    pub fn generate(
        &mut self,
        max_new_tokens: u32,
        context_limit: Option< u32>,
        request_id: u64,
    ) -> PyResult< PyGenerationReport>
    {
        let     request = GenerationRequest {
            request_id,
            max_new_tokens,
            context_limit: context_limit.unwrap_or( self._Inner.Capacity()),
        };
        let     report = self._Inner.Generate( request, None).map_err( ToPyErr)?;
        return Ok( report.into());
    }

    // Build the inference representation with revision and token capacity
    fn __repr__( &self) -> String
    {
        return format!(
            "DecoderInference(rev={}, pos={}, cap={})",
            self._Inner.Revision(),
            self._Inner.Position(),
            self._Inner.Capacity(),
        );
    }
}

//-------------------------------------------------------------------------------------------------

/// Frames bytes with `[BOS, ...bytes..., EOS]`.
#[pyfunction]
pub fn encode_byte_tokens( data: &Bound< '_, PyAny>) -> PyResult< Vec< u32>>
{
    let     bytes = ExtractByteVec( data)?;
    let     buff = EncodeFramedDocument( Arr::from( &bytes[..]));
    let     slice: &[u32] = buff.Arr().into();
    return Ok( slice.to_vec());
}

/// Decodes byte tokens into raw bytes, stripping BOS/EOS boundary markers.
#[pyfunction]
pub fn decode_byte_tokens< 'py>( py: Python< 'py>, tokens: Vec< u32>) -> PyResult< Bound< 'py, PyBytes>>
{
    let     bytes = DecodeByteTokens( Arr::from( &tokens[..])).map_err( ToPyErr)?;
    let     slice: &[u8] = bytes.Arr().into();
    return Ok( PyBytes::new( py, slice));
}

//-------------------------------------------------------------------------------------------------
