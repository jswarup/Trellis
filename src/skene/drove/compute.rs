// compute.rs ------------------------------------------------------------------------------------------------------
use crate::silo::Arr;
use crate::symph::StandardOp;

// Host-side names for SPIR-V compute entry points.

//-------------------------------------------------------------------------------------------------
// SPIR-V compute entry points compiled from the Drove workspace member.
pub fn  ComputeEntryPoint( op: StandardOp) -> &'static str
{
    match op {
        StandardOp::Double => "compute::double_cs",
        StandardOp::VectorAdd => "compute::vecadd_cs",
        StandardOp::Collatz => "compute::collatz_cs",
        StandardOp::PointCloud => "compute::pts_pointcloud_cs",
        StandardOp::CameraTransform => "compute::camera_transform_cs",
    }
}

// Compute spir v
pub fn  ComputeSpirV( op: StandardOp) -> Option< Arr<'static, u8>>
{
    #[cfg( feature = "spirv-drove")]
    {
        const DOUBLE_SPIRV: &[u8] = include_bytes!( env!( "DROVE_SPV_PATH"));
        match op {
            StandardOp::Double => return Some( DOUBLE_SPIRV.into()),
            StandardOp::VectorAdd
            | StandardOp::Collatz
            | StandardOp::PointCloud
            | StandardOp::CameraTransform => return None,
        }
    }
    #[cfg( not( feature = "spirv-drove"))]
    {
        let _ = op;
        return None;
    }
}

//-------------------------------------------------------------------------------------------------
