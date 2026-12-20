// mod.rs -----------------------------------------------------------------------------------------
#[cfg( feature = "tests")]
pub mod _tests;
pub mod affine;
pub mod checkpoint;
pub mod corpus;
pub mod cosim;
pub mod decoder;
pub mod error;
pub mod gpu;
pub mod gpu_decoder;
pub mod tensor;

pub use affine::{
    AffineConfig, AffineRun, AffineStepReport, AffineStopReason, ForwardIntoPartition,
    ForwardPreActIntoPartition, PreparedAffineModel,
};
pub use checkpoint::{
    BuildModelArtifactFile, BuildTrainingCheckpointFile, DecodeModelArtifact,
    DecodeDecoderInference, DecodeTrainingCheckpoint, K_ARTIFACT_SCHEMA_VERSION, K_BYTE_TOKENIZER_ID,
    K_MODEL_ARTIFACT_SCHEMA, K_TRAINING_CHECKPOINT_SCHEMA, LoadModelArtifact,
    LoadDecoderInference, LoadTrainingCheckpoint, SaveModelArtifact, SaveTrainingCheckpoint,
};
pub use corpus::{
    ByteCorpus, DecodeByteTokens, EncodeFramedDocument, K_BOS_TOKEN, K_BYTE_VOCAB_SIZE,
    K_EOS_TOKEN, K_IGNORE_TARGET, SplitMix64,
};
pub use cosim::{
    AffineCommand, AffineCommandId, AffineExecution, AffineExecutionReport, AffineOutcome,
    CommandExecution, CommandId, CommandOutcome, CommandReport, KarstReadSlot,
};
pub use decoder::{
    CorpusBatchPrepSlot, DecoderCommand, DecoderCommandOutput, DecoderConfig, DecoderInference,
    DecoderPreparedBatchSlot, DecoderProjectionMetrics, DecoderTokenSlot,
    DecoderBatchSlot, DecoderRun, DecoderStepReport, DecoderStopReason,
    GenerationReport, GenerationRequest, GenerationStopReason, K_DEFAULT_LAYER_NORM_EPS,
    OptimizerKind, ParamRegionInfo, PreparedBatch, PreparedDecoderModel,
};
pub use error::{ LabyrinthError, LabyrinthErrorKind };
#[cfg( feature = "gpu-wgpu")]
pub use gpu::{
    K_AFFINE_RELU_WGSL, K_AFFINE_WORKGROUP_WIDTH, WgpuAffineSession,
};
pub use gpu::{
    CudaAffineSession, K_AFFINE_RELU_PTX,
};
#[cfg( feature = "gpu-wgpu")]
pub use gpu_decoder::{
    K_DECODER_WGSL_SOURCE, WgpuDecoderBatchSlot, WgpuDecoderInferenceSession,
    WgpuDecoderPreparedBatchSlot, WgpuDecoderTokenSlot, WgpuDecoderTrainingSession,
};
pub use gpu_decoder::{
    CudaDecoderBatchSlot, CudaDecoderInferenceSession, CudaDecoderPreparedBatchSlot,
    CudaDecoderTokenSlot, CudaDecoderTrainingSession, GpuStepTelemetry, K_DECODER_CUDA_SOURCE,
};
pub use tensor::{ CheckedF32Bytes, K_F32_BYTE_WIDTH, TensorDesc, ValidateFiniteF32 };

// Affine and decoder models, corpora, training, inference, and co-simulation exports.

//-------------------------------------------------------------------------------------------------
