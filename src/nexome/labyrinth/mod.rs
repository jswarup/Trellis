// mod.rs -----------------------------------------------------------------------------------------
#[cfg( feature = "tests")]
pub mod _tests;
pub mod affine;
pub mod cosim;
pub mod error;
pub mod gpu;
pub mod tensor;

pub use	affine::{
    AffineConfig, AffineRun, AffineStepReport, AffineStopReason, ForwardIntoPartition,
    ForwardPreActIntoPartition, PreparedAffineModel,
};
pub use	error::{ LabyrinthError, LabyrinthErrorKind };
pub use cosim::{ AffineCommand, AffineCommandId, AffineExecution, AffineExecutionReport, AffineOutcome };
pub use	gpu::{
    CudaAffineSession, K_AFFINE_RELU_PTX, K_AFFINE_RELU_WGSL, K_AFFINE_WORKGROUP_WIDTH,
    WgpuAffineSession,
};
pub use	tensor::{ CheckedF32Bytes, K_F32_BYTE_WIDTH, TensorDesc, ValidateFiniteF32 };

//-------------------------------------------------------------------------------------------------
