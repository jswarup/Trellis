// gpu_decoder/mod.rs -----------------------------------------------------------------------------
//! Device-resident transformer decoder sessions (`CudaOxide` and `Wgpu`) for training and KV-cached
//! token inference with transactional candidate publish/discard and `IStagedWork` cycle slots.

pub mod common;
pub mod cuda_session;
pub mod cuda_slots;
#[cfg( feature = "gpu-wgpu")]
pub mod wgpu_session;
#[cfg( feature = "gpu-wgpu")]
pub mod wgpu_slots;

pub use common::{ GpuStepTelemetry, K_DECODER_CUDA_SOURCE };
#[cfg( feature = "gpu-wgpu")]
pub use common::K_DECODER_WGSL_SOURCE;
pub use cuda_session::{ CudaDecoderInferenceSession, CudaDecoderTrainingSession };
pub use cuda_slots::{
    CudaDecoderBatchSlot, CudaDecoderPreparedBatchSlot, CudaDecoderTokenSlot,
};
#[cfg( feature = "gpu-wgpu")]
pub use wgpu_session::{ WgpuDecoderInferenceSession, WgpuDecoderTrainingSession };
#[cfg( feature = "gpu-wgpu")]
pub use wgpu_slots::{
    WgpuDecoderBatchSlot, WgpuDecoderPreparedBatchSlot, WgpuDecoderTokenSlot,
};
