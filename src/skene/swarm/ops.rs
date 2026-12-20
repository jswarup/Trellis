// ops.rs ----------------------------------------------------------------------------------------------------------
use crate::silo::{Arr, Buff};
use crate::swarm::traits::{BackendKind, ComputeBuffer, KernelSource, SwarmError, WorkgroupDim};
pub use crate::flock::StandardOpCpuKernelFn;
pub use crate::symph::{StandardOp, StandardOpLabel};

// Standard operation descriptors, binding ranges, and backend-neutral operation review records.

//-------------------------------------------------------------------------------------------------
/// Trait for backend-neutral buffer identification and layout inspection.
pub trait ISwarmBufferRef
{
    fn BufferId(&self) -> usize;
    fn ByteSize(&self) -> usize;

    // Same buffer
    fn SameBuffer(&self, other: &Self) -> bool
    {
        return self.BufferId() == other.BufferId();
    }
}

impl ISwarmBufferRef for ComputeBuffer
{
    fn BufferId(&self) -> usize
    {
        self as *const _ as usize
    }
    fn ByteSize(&self) -> usize
    {
        self.Size()
    }
}

#[cfg( feature = "gpu-wgpu")]
impl ISwarmBufferRef for wgpu::Buffer
{
    fn BufferId(&self) -> usize
    {
        self as *const _ as usize
    }
    fn ByteSize(&self) -> usize
    {
        self.size() as usize
    }

    // Same buffer
    fn SameBuffer(&self, other: &Self) -> bool
    {
        return self == other;
    }
}

impl<T: ISwarmBufferRef> ISwarmBufferRef for &T
{
    fn BufferId(&self) -> usize
    {
        (*self).BufferId()
    }
    fn ByteSize(&self) -> usize
    {
        (*self).ByteSize()
    }

    // Same buffer
    fn SameBuffer(&self, other: &Self) -> bool
    {
        return (*self).SameBuffer(*other);
    }
}

//-------------------------------------------------------------------------------------------------
/// Machine-checkable record of one touched buffer range during an operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BindingRangeRecord
{
    pub name: &'static str,
    pub access: StandardOpAccess,
    pub element: StandardOpElement,
    pub byte_offset: usize,
    pub byte_len: usize,
    pub element_count: usize,
}

/// Comprehensive review record generated from a standard operation contract.
/// Shows inputs, outputs, touched element/byte ranges, and completion boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperationReviewRecord
{
    pub op: StandardOp,
    pub label: &'static str,
    pub backend: BackendKind,
    pub invocations: u32,
    pub active_items: u32,
    pub completion: StandardOpCompletion,
    pub bindings: Buff<BindingRangeRecord>,
}

impl OperationReviewRecord
{
    pub fn Invocations(&self) -> u32
    {
        self.invocations
    }
    pub fn ActiveItems(&self) -> u32
    {
        self.active_items
    }
    pub fn Completion(&self) -> StandardOpCompletion
    {
        self.completion
    }
    pub fn Bindings(&self) -> Arr<'_, BindingRangeRecord>
    {
        self.bindings.Arr()
    }

    // Count bindings that read input data, including read-write bindings
    pub fn InputCount(&self) -> usize
    {
        let mut count = 0;
        self.bindings.Traverse(|b| {
            if b.access == StandardOpAccess::Read || b.access == StandardOpAccess::ReadWrite {
                count += 1;
            }
        });
        count
    }

    // Count bindings that write output data, including read-write bindings
    pub fn OutputCount(&self) -> usize
    {
        let mut count = 0;
        self.bindings.Traverse(|b| {
            if b.access == StandardOpAccess::Write || b.access == StandardOpAccess::ReadWrite {
                count += 1;
            }
        });
        count
    }

    // Format a structured memory-map table of all touched bindings
    pub fn RenderMemoryMapTable(&self) -> String
    {
        let mut out = format!(
            "Op: {} | Backend: {:?} | Invocations: {} | Active: {} | Completion: {:?}\n",
            self.label, self.backend, self.invocations, self.active_items, self.completion
        );
        out.push_str("Binding | Access | Element | ByteOffset | ByteLen | Elements\n");
        self.bindings.Traverse(|b| {
            out.push_str(&format!(
                "{} | {:?} | {:?} | {} | {} | {}\n",
                b.name, b.access, b.element, b.byte_offset, b.byte_len, b.element_count
            ));
        });
        return out;
    }

    // Render a Mermaid flowchart illustrating read/write dataflow for this operation
    pub fn RenderMemoryMapMermaid(&self) -> String
    {
        let mut out = String::from("flowchart LR\n");
        out.push_str(&format!("    OP[\"{} ({} active)\"]\n", self.label, self.active_items));
        let mut idx = 0usize;
        self.bindings.Traverse(|b| {
            let node = format!("B{idx}");
            out.push_str(&format!(
                "    {node}[\"{} [{:?}, {} elems]\"]\n",
                b.name, b.element, b.element_count
            ));
            match b.access {
                StandardOpAccess::Read => out.push_str(&format!("    {node} -->|Read| OP\n")),
                StandardOpAccess::Write => out.push_str(&format!("    OP -->|Write| {node}\n")),
                StandardOpAccess::ReadWrite => out.push_str(&format!("    {node} <-->|ReadWrite| OP\n")),
            }
            idx += 1;
        });
        return out;
    }
}

//-------------------------------------------------------------------------------------------------
/// Element representation used by a standard operation binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StandardOpElement
{
    F32,
    U32,
}
impl StandardOpElement
{
    pub const fn    ByteWidth( &self) -> usize
    {
        4
    }
}

/// Access granted to a standard operation binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StandardOpAccess
{
    Read,
    Write,
    ReadWrite,
}

/// Rule used to determine the active element range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StandardOpRange
{
    /// The active prefix is capped by dispatched invocations and each item-scaled binding.
    /// Fixed bindings satisfy a minimum size and do not cap the active item count.
    InvocationPrefix,
}

/// Point at which callers may observe completed writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StandardOpCompletion
{
    BackendSynchronization,
}

/// Human-readable and machine-checkable role of one operation binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StandardOpBinding
{
    pub name: &'static str,
    pub element: StandardOpElement,
    pub access: StandardOpAccess,
    /// Elements consumed or produced for each active item.
    pub item_width: u32,
    /// Minimum element count independent of the dispatch size.
    pub fixed_elements: u32,
}

const DOUBLE_BINDINGS: [StandardOpBinding; 1] = [
    StandardOpBinding {
        name: "data", element: StandardOpElement::F32, access: StandardOpAccess::ReadWrite,
        item_width: 1, fixed_elements: 0,
    },
];
const VECTOR_ADD_BINDINGS: [StandardOpBinding; 3] = [
    StandardOpBinding {
        name: "a", element: StandardOpElement::F32, access: StandardOpAccess::Read,
        item_width: 1, fixed_elements: 0,
    },
    StandardOpBinding {
        name: "b", element: StandardOpElement::F32, access: StandardOpAccess::Read,
        item_width: 1, fixed_elements: 0,
    },
    StandardOpBinding {
        name: "output", element: StandardOpElement::F32, access: StandardOpAccess::Write,
        item_width: 1, fixed_elements: 0,
    },
];
const COLLATZ_BINDINGS: [StandardOpBinding; 2] = [
    StandardOpBinding {
        name: "input", element: StandardOpElement::U32, access: StandardOpAccess::Read,
        item_width: 1, fixed_elements: 0,
    },
    StandardOpBinding {
        name: "output", element: StandardOpElement::U32, access: StandardOpAccess::Write,
        item_width: 1, fixed_elements: 0,
    },
];
const POINT_CLOUD_BINDINGS: [StandardOpBinding; 1] = [
    StandardOpBinding {
        name: "points", element: StandardOpElement::F32, access: StandardOpAccess::Write,
        item_width: 4, fixed_elements: 0,
    },
];
const CAMERA_TRANSFORM_BINDINGS: [StandardOpBinding; 3] = [
    StandardOpBinding {
        name: "points", element: StandardOpElement::F32, access: StandardOpAccess::Read,
        item_width: 3, fixed_elements: 0,
    },
    StandardOpBinding {
        name: "camera", element: StandardOpElement::F32, access: StandardOpAccess::Read,
        item_width: 0, fixed_elements: 13,
    },
    StandardOpBinding {
        name: "projected", element: StandardOpElement::F32, access: StandardOpAccess::Write,
        item_width: 6, fixed_elements: 0,
    },
];

//-------------------------------------------------------------------------------------------------
/// Authoritative backend descriptor defining entry point names and dispatch contracts
/// for standard operations across all compute backends (CPU, RustGpu, CudaOxide).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StandardOpDescriptor
{
    pub op: StandardOp,
    pub label: &'static str,
    pub wgsl_entry_point: &'static str,
    pub ptx_entry_point: &'static str,
    pub spirv_entry_point: &'static str,
    pub cpu_entry_point: &'static str,
    pub required_buffer_count: u32,
    pub requires_linear_dim: bool,
    pub bindings: &'static [StandardOpBinding],
    pub requires_distinct_buffers: bool,
    pub workgroup_width: u32,
    pub active_range: StandardOpRange,
    pub completion: StandardOpCompletion,
}

impl StandardOpDescriptor
{
    // For op
    pub const fn ForOp(op: StandardOp) -> Self
    {
        match op {
            StandardOp::Double => Self {
                op,
                label: StandardOpLabel(op),
                wgsl_entry_point: "double_cs",
                ptx_entry_point: StandardOpLabel(op),
                spirv_entry_point: "compute::double_cs",
                cpu_entry_point: "main",
                required_buffer_count: 1,
                requires_linear_dim: true,
                bindings: &DOUBLE_BINDINGS,
                requires_distinct_buffers: false,
                workgroup_width: 64,
                active_range: StandardOpRange::InvocationPrefix,
                completion: StandardOpCompletion::BackendSynchronization,
            },
            StandardOp::VectorAdd => Self {
                op,
                label: StandardOpLabel(op),
                wgsl_entry_point: "vecadd_cs",
                ptx_entry_point: StandardOpLabel(op),
                spirv_entry_point: "compute::vecadd_cs",
                cpu_entry_point: "main",
                required_buffer_count: 3,
                requires_linear_dim: true,
                bindings: &VECTOR_ADD_BINDINGS,
                requires_distinct_buffers: true,
                workgroup_width: 64,
                active_range: StandardOpRange::InvocationPrefix,
                completion: StandardOpCompletion::BackendSynchronization,
            },
            StandardOp::Collatz => Self {
                op,
                label: StandardOpLabel(op),
                wgsl_entry_point: "collatz_cs",
                ptx_entry_point: StandardOpLabel(op),
                spirv_entry_point: "compute::collatz_cs",
                cpu_entry_point: "main",
                required_buffer_count: 2,
                requires_linear_dim: true,
                bindings: &COLLATZ_BINDINGS,
                requires_distinct_buffers: true,
                workgroup_width: 64,
                active_range: StandardOpRange::InvocationPrefix,
                completion: StandardOpCompletion::BackendSynchronization,
            },
            StandardOp::PointCloud => Self {
                op,
                label: StandardOpLabel(op),
                wgsl_entry_point: "pts_pointcloud_cs",
                ptx_entry_point: StandardOpLabel(op),
                spirv_entry_point: "compute::pts_pointcloud_cs",
                cpu_entry_point: "main",
                required_buffer_count: 1,
                requires_linear_dim: true,
                bindings: &POINT_CLOUD_BINDINGS,
                requires_distinct_buffers: false,
                workgroup_width: 64,
                active_range: StandardOpRange::InvocationPrefix,
                completion: StandardOpCompletion::BackendSynchronization,
            },
            StandardOp::CameraTransform => Self {
                op,
                label: StandardOpLabel(op),
                wgsl_entry_point: "camera_transform_cs",
                ptx_entry_point: StandardOpLabel(op),
                spirv_entry_point: "compute::camera_transform_cs",
                cpu_entry_point: "main",
                required_buffer_count: 3,
                requires_linear_dim: true,
                bindings: &CAMERA_TRANSFORM_BINDINGS,
                requires_distinct_buffers: true,
                workgroup_width: 64,
                active_range: StandardOpRange::InvocationPrefix,
                completion: StandardOpCompletion::BackendSynchronization,
            },
        }
    }

    pub fn EntryPoint(&self, backend: BackendKind) -> &'static str
    {
        match backend {
            BackendKind::Cpu => self.cpu_entry_point,
            BackendKind::RustGpu => self.spirv_entry_point,
            BackendKind::CudaOxide => self.ptx_entry_point,
        }
    }

    // Validate and plan
    pub fn ValidateAndPlan<B: ISwarmBufferRef>(
        &self,
        buffers: Arr<'_, B>,
        dim: WorkgroupDim,
        backend: BackendKind,
    ) -> Result<OperationReviewRecord, SwarmError>
    {
        if buffers.Len() != self.required_buffer_count {
            return Err(SwarmError::ExecutionError(
                "Buffer count does not match operation requirement",
            ));
        }
        if self.requires_linear_dim && (dim.Y() != 1 || dim.Z() != 1) {
            return Err(SwarmError::ExecutionError(
                "Operation requires linear dispatch dimensions",
            ));
        }
        let invocations = dim.X().checked_mul(self.workgroup_width).ok_or_else(|| {
            SwarmError::ExecutionError("Dispatch workgroup count overflows invocation range")
        })?;

        let mut validLayout = true;
        Arr::from(self.bindings).USeg().Traverse(|index| {
            let binding = self.bindings[index as usize];
            let byteWidth = binding.element.ByteWidth();
            let size = buffers[index].ByteSize();
            if !size.is_multiple_of(byteWidth)
                || size / byteWidth < binding.fixed_elements as usize
            {
                validLayout = false;
            }
        });
        if !validLayout {
            return Err(SwarmError::BufferError(
                "Operation buffer layout does not match its binding contract",
            ));
        }
        if self.requires_distinct_buffers {
            let mut distinct = true;
            buffers.USeg().Span(|left| {
                buffers.USeg().Span(|right| {
                    if left < right && buffers[left].SameBuffer(&buffers[right]) {
                        distinct = false;
                        return false;
                    }
                    true
                })
            });
            if !distinct {
                return Err(SwarmError::BufferError("Operation buffers must be distinct"));
            }
        }

        // Compute active item count (capped across all item-scaled bindings)
        let mut active_items = invocations as usize;
        Arr::from(self.bindings).USeg().Traverse(|index| {
            let binding = self.bindings[index as usize];
            if binding.item_width > 0 {
                let available_elements = buffers[index].ByteSize() / binding.element.ByteWidth();
                let max_items = available_elements / binding.item_width as usize;
                active_items = active_items.min(max_items);
            }
        });

        // Produce binding range records
        let binding_records = Buff::FromDispenser(self.bindings.len() as u32, |idx| {
            let binding = self.bindings[idx as usize];
            let elem_count = if binding.item_width > 0 {
                active_items * binding.item_width as usize
            } else {
                binding.fixed_elements as usize
            };
            let byte_len = elem_count * binding.element.ByteWidth();
            BindingRangeRecord {
                name: binding.name,
                access: binding.access,
                element: binding.element,
                byte_offset: 0,
                byte_len,
                element_count: elem_count,
            }
        });

        Ok(OperationReviewRecord {
            op: self.op,
            label: self.label,
            backend,
            invocations,
            active_items: active_items as u32,
            completion: self.completion,
            bindings: binding_records,
        })
    }

    // Validate dispatch
    pub fn ValidateDispatch(
        &self,
        buffers: Arr<'_, &ComputeBuffer>,
        dim: WorkgroupDim,
    ) -> Result<(), SwarmError>
    {
        self.ValidateAndPlan(buffers, dim, BackendKind::Cpu).map(|_| ())
    }
}

//-------------------------------------------------------------------------------------------------
// Standard compute operations supported out-of-the-box across all backends.
// Modeled directly from Trellis swarm/ops.h.
pub fn StandardOpEntryPoint(op: StandardOp, backend: BackendKind) -> &'static str
{
    StandardOpDescriptor::ForOp(op).EntryPoint(backend)
}

// Standard op wgsl
pub fn  StandardOpWgsl( op: StandardOp) -> &'static str {
    match op {
        StandardOp::Double => {
            r#"@group(0) @binding(0) var<storage, read_write> data: array<f32>;
@compute @workgroup_size( 64) fn    double_cs( @builtin( global_invocation_id) gid: vec3< u32>)
{
    let     idx = gid.x;
    if idx < arrayLength( &data)
    { data[idx] = data[idx] * 2.0; }
}"#
        }
        StandardOp::VectorAdd => {
            r#"@group(0) @binding(0) var<storage, read> a: array<f32>;
@group( 0) @binding( 1) var< storage, read> b: array< f32>;
@group( 0) @binding( 2) var< storage, read_write> result: array< f32>;
@compute @workgroup_size( 64) fn    vecadd_cs( @builtin( global_invocation_id) gid: vec3< u32>)
{
    let     idx = gid.x;
    if idx < arrayLength( &result) && idx < arrayLength( &a) && idx < arrayLength( &b)
    { result[idx] = a[idx] + b[idx]; }
}"#
        }
        StandardOp::Collatz => {
            r#"@group(0) @binding(0) var<storage, read> input: array<u32>;
@group( 0) @binding( 1) var< storage, read_write> output: array< u32>;
fn  collatz_steps( n_in: u32) -> u32
{
    var n: u32 = n_in;
    var steps: u32 = 0u;
    if n == 0u { return 0xFFFFFFFFu; }
    while n != 1u {
        if ( n % 2u) == 0u
        { n = n / 2u; } else
        { if n >= 0x55555555u { return 0xFFFFFFFFu; } n = 3u * n + 1u; }
        steps = steps + 1u;
    }
    return steps;
}
@compute @workgroup_size( 64) fn    collatz_cs( @builtin( global_invocation_id) gid: vec3< u32>)
{
    let     idx = gid.x;
    if idx < arrayLength( &output) && idx < arrayLength( &input)
    { output[idx] = collatz_steps( input[idx]); }
}"#
        }
        StandardOp::PointCloud => {
            r#"@group(0) @binding(0) var<storage, read_write> points: array<vec4<f32>>;
fn  wang_hash( seed_in: u32) -> u32
{
    var seed: u32 = seed_in;
    seed = ( seed ^ 61u) ^ ( seed >> 16u);
    seed = seed * 9u;
    seed = seed ^ ( seed >> 4u);
    seed = seed * 0x27d4eb2du;
    seed = seed ^ ( seed >> 15u);
    return seed;
}
fn  hash_to_float( h: u32) -> f32
{
    return f32( h & 0x00FFFFFFu) / 16777216.0;
}
@compute @workgroup_size( 64) fn    pts_pointcloud_cs( @builtin( global_invocation_id) gid: vec3< u32>)
{
    let     idx = gid.x;
    if idx < arrayLength( &points) {
        let     hx = wang_hash( idx * 3u);
        let     hy = wang_hash( idx * 3u + 1u);
        let     hz = wang_hash( idx * 3u + 2u);
        let     x = hash_to_float( hx) * 40.0 - 20.0;
        let     y = hash_to_float( hy) * 40.0 - 20.0;
        let     z = hash_to_float( hz) * 40.0 - 20.0;
        points[idx] = vec4< f32>( x, y, z, 1.0);
    }
}"#
        }
        StandardOp::CameraTransform => {
            r#"@group(0) @binding(0) var<storage, read> in_points: array<f32>;
@group( 0) @binding( 1) var< storage, read> cam_params: array< f32>;
@group( 0) @binding( 2) var< storage, read_write> out_projected: array< f32>;
@compute @workgroup_size( 64) fn    camera_transform_cs( @builtin( global_invocation_id) gid: vec3< u32>)
{
    let     idx = gid.x;
    let     in_base = idx * 3u;
    let     out_base = idx * 6u;
    if in_base + 2u < arrayLength( &in_points) && out_base + 5u < arrayLength( &out_projected) && arrayLength( &cam_params) >= 13u {
        let     x = in_points[in_base];
        let     y = in_points[in_base + 1u];
        let     z = in_points[in_base + 2u];
        let     rot_x = cam_params[0];
        let     rot_y = cam_params[1];
        let     zoom = cam_params[2];
        let     pan_x = cam_params[3];
        let     pan_y = cam_params[4];
        let     fov = cam_params[5];
        let     distance = cam_params[6];
        let     width = cam_params[7];
        let     height = cam_params[8];
        let     cx = cam_params[9];
        let     cy = cam_params[10];
        let     cz = cam_params[11];
        let     scale_norm = cam_params[12];
        let     nx = ( x - cx) * scale_norm;
        let     ny = ( y - cy) * scale_norm;
        let     nz = ( z - cz) * scale_norm;
        let     cos_y = cos( rot_y);
        let     sin_y = sin( rot_y);
        let     x1 = nx * cos_y + nz * sin_y;
        let     z1 = -nx * sin_y + nz * cos_y;
        let     cos_x = cos( rot_x);
        let     sin_x = sin( rot_x);
        let     y2 = ny * cos_x - z1 * sin_x;
        let     z2 = ny * sin_x + z1 * cos_x;
        let     scale = ( fov * zoom) / ( distance + z2);
        let     proj_x = width / 2.0 + pan_x + x1 * scale;
        let     proj_y = height / 2.0 + pan_y - y2 * scale;
        let     depth_factor = max( 0.3, min( 1.0, ( 300.0 - z2) / 400.0));
        let     radius = 3.0 + depth_factor * 4.0;
        let     core_radius = 1.0 + depth_factor * 1.5;
        let     alpha = 0.5 + depth_factor * 0.5;
        out_projected[out_base] = proj_x;
        out_projected[out_base + 1u] = proj_y;
        out_projected[out_base + 2u] = radius;
        out_projected[out_base + 3u] = core_radius;
        out_projected[out_base + 4u] = alpha;
        out_projected[out_base + 5u] = depth_factor;
    }
}"#
        }
    }
}

// Standard op ptx
pub fn  StandardOpPtx( op: StandardOp) -> &'static str {
    match op {
        StandardOp::Double => {
            r#".version 9.3
.target sm_75
.address_size 64

.visible .entry double_kernel(
    .param .u64 double_kernel_param_0,
    .param .u32 double_kernel_param_1
)
{
    .reg .pred %p<2>;
    .reg .f32 %f<3>;
    .reg .b32 %r<6>;
    .reg .b64 %rd<5>;

    ld.param.u64 %rd1, [double_kernel_param_0];
    ld.param.u32 %r2, [double_kernel_param_1];
    mov.u32 %r3, %ctaid.x;
    mov.u32 %r4, %ntid.x;
    mov.u32 %r5, %tid.x;
    mad.lo.s32 %r1, %r3, %r4, %r5;
    setp.ge.u32 %p1, %r1, %r2;
    @%p1 bra $L__BB0_2;

    cvta.to.global.u64 %rd2, %rd1;
    mul.wide.u32 %rd3, %r1, 4;
    add.s64 %rd4, %rd2, %rd3;
    ld.global.f32 %f1, [%rd4];
    add.f32 %f2, %f1, %f1;
    st.global.f32 [%rd4], %f2;

$L__BB0_2:
    ret;
}"#
        }
        StandardOp::VectorAdd => {
            r#".version 9.3
.target sm_75
.address_size 64

.visible .entry vecadd_kernel(
    .param .u64 vecadd_kernel_param_0,
    .param .u64 vecadd_kernel_param_1,
    .param .u64 vecadd_kernel_param_2,
    .param .u32 vecadd_kernel_param_3
)
{
    .reg .pred %p<2>;
    .reg .f32 %f<4>;
    .reg .b32 %r<6>;
    .reg .b64 %rd<11>;

    ld.param.u64 %rd1, [vecadd_kernel_param_0];
    ld.param.u64 %rd2, [vecadd_kernel_param_1];
    ld.param.u64 %rd3, [vecadd_kernel_param_2];
    ld.param.u32 %r2, [vecadd_kernel_param_3];
    mov.u32 %r3, %ctaid.x;
    mov.u32 %r4, %ntid.x;
    mov.u32 %r5, %tid.x;
    mad.lo.s32 %r1, %r3, %r4, %r5;
    setp.ge.u32 %p1, %r1, %r2;
    @%p1 bra $L__BB1_2;

    cvta.to.global.u64 %rd4, %rd1;
    mul.wide.u32 %rd5, %r1, 4;
    add.s64 %rd6, %rd4, %rd5;
    cvta.to.global.u64 %rd7, %rd2;
    add.s64 %rd8, %rd7, %rd5;
    ld.global.f32 %f1, [%rd8];
    ld.global.f32 %f2, [%rd6];
    add.f32 %f3, %f2, %f1;
    cvta.to.global.u64 %rd9, %rd3;
    add.s64 %rd10, %rd9, %rd5;
    st.global.f32 [%rd10], %f3;

$L__BB1_2:
    ret;
}"#
        }
        StandardOp::Collatz => {
            r#".version 9.3
.target sm_75
.address_size 64

.visible .entry collatz_kernel(
    .param .u64 collatz_kernel_param_0,
    .param .u64 collatz_kernel_param_1,
    .param .u32 collatz_kernel_param_2
)
{
    .reg .pred %p<10>;
    .reg .b32 %r<23>;
    .reg .b64 %rd<10>;

    ld.param.u64 %rd2, [collatz_kernel_param_0];
    ld.param.u64 %rd3, [collatz_kernel_param_1];
    ld.param.u32 %r10, [collatz_kernel_param_2];
    mov.u32 %r11, %ctaid.x;
    mov.u32 %r12, %ntid.x;
    mov.u32 %r13, %tid.x;
    mad.lo.s32 %r1, %r11, %r12, %r13;
    setp.ge.u32 %p1, %r1, %r10;
    @%p1 bra $L__BB2_11;

    cvta.to.global.u64 %rd4, %rd2;
    cvt.u64.u32 %rd1, %r1;
    mul.wide.u32 %rd5, %r1, 4;
    add.s64 %rd6, %rd4, %rd5;
    ld.global.u32 %r20, [%rd6];
    mov.u32 %r14, -1;
    setp.eq.s32 %p2, %r20, 0;
    mov.u32 %r22, %r14;
    @%p2 bra $L__BB2_10;

    setp.ne.s32 %p3, %r20, 1;
    @%p3 bra $L__BB2_4;

    mov.u32 %r22, 0;
    bra.uni $L__BB2_10;

$L__BB2_4:
    mov.u32 %r19, 0;

$L__BB2_5:
    and.b32 %r17, %r20, 1;
    setp.eq.b32 %p4, %r17, 1;
    mov.pred %p5, 0;
    xor.pred %p6, %p4, %p5;
    not.pred %p7, %p6;
    @%p7 bra $L__BB2_8;
    bra.uni $L__BB2_6;

$L__BB2_8:
    shr.u32 %r20, %r20, 1;
    bra.uni $L__BB2_9;

$L__BB2_6:
    setp.gt.u32 %p8, %r20, 1431655764;
    mov.u32 %r22, %r14;
    @%p8 bra $L__BB2_10;

    mad.lo.s32 %r20, %r20, 3, 1;

$L__BB2_9:
    add.s32 %r19, %r19, 1;
    setp.ne.s32 %p9, %r20, 1;
    mov.u32 %r22, %r19;
    @%p9 bra $L__BB2_5;

$L__BB2_10:
    cvta.to.global.u64 %rd7, %rd3;
    shl.b64 %rd8, %rd1, 2;
    add.s64 %rd9, %rd7, %rd8;
    st.global.u32 [%rd9], %r22;

$L__BB2_11:
    ret;
}"#
        }
        StandardOp::PointCloud => {
            r#".version 9.3
.target sm_75
.address_size 64

.visible .entry pointcloud_kernel(
    .param .u64 pointcloud_kernel_param_0,
    .param .u32 pointcloud_kernel_param_1
)
{
    .reg .pred %p<2>;
    .reg .f32 %f<10>;
    .reg .b32 %r<41>;
    .reg .b64 %rd<5>;

    ld.param.u64 %rd1, [pointcloud_kernel_param_0];
    ld.param.u32 %r2, [pointcloud_kernel_param_1];
    mov.u32 %r3, %ntid.x;
    mov.u32 %r4, %ctaid.x;
    mov.u32 %r5, %tid.x;
    mad.lo.s32 %r1, %r4, %r3, %r5;
    setp.ge.u32 %p1, %r1, %r2;
    @%p1 bra $L__BB3_2;

    mul.lo.s32 %r6, %r1, 3;
    shr.u32 %r7, %r6, 16;
    xor.b32 %r8, %r6, %r7;
    xor.b32 %r9, %r8, 61;
    mul.lo.s32 %r10, %r9, 9;
    shr.u32 %r11, %r10, 4;
    xor.b32 %r12, %r11, %r10;
    mul.lo.s32 %r13, %r12, 668265261;
    shr.u32 %r14, %r13, 15;
    add.s32 %r15, %r6, 1;
    shr.u32 %r16, %r15, 16;
    xor.b32 %r17, %r15, %r16;
    xor.b32 %r18, %r17, 61;
    mul.lo.s32 %r19, %r18, 9;
    shr.u32 %r20, %r19, 4;
    xor.b32 %r21, %r20, %r19;
    mul.lo.s32 %r22, %r21, 668265261;
    shr.u32 %r23, %r22, 15;
    add.s32 %r24, %r6, 2;
    shr.u32 %r25, %r24, 16;
    xor.b32 %r26, %r24, %r25;
    xor.b32 %r27, %r26, 61;
    mul.lo.s32 %r28, %r27, 9;
    shr.u32 %r29, %r28, 4;
    xor.b32 %r30, %r29, %r28;
    mul.lo.s32 %r31, %r30, 668265261;
    shr.u32 %r32, %r31, 15;
    and.b32 %r33, %r13, 16777215;
    xor.b32 %r34, %r14, %r33;
    cvt.rn.f32.u32 %f1, %r34;
    mul.f32 %f2, %f1, 0f33800000;
    fma.rn.f32 %f3, %f2, 0f42200000, 0fC1A00000;
    shl.b32 %r35, %r1, 2;
    cvta.to.global.u64 %rd2, %rd1;
    mul.wide.u32 %rd3, %r35, 4;
    add.s64 %rd4, %rd2, %rd3;
    st.global.f32 [%rd4], %f3;
    and.b32 %r36, %r22, 16777215;
    xor.b32 %r37, %r23, %r36;
    cvt.rn.f32.u32 %f4, %r37;
    mul.f32 %f5, %f4, 0f33800000;
    fma.rn.f32 %f6, %f5, 0f42200000, 0fC1A00000;
    st.global.f32 [%rd4+4], %f6;
    and.b32 %r38, %r31, 16777215;
    xor.b32 %r39, %r32, %r38;
    cvt.rn.f32.u32 %f7, %r39;
    mul.f32 %f8, %f7, 0f33800000;
    fma.rn.f32 %f9, %f8, 0f42200000, 0fC1A00000;
    st.global.f32 [%rd4+8], %f9;
    mov.u32 %r40, 1065353216;
    st.global.u32 [%rd4+12], %r40;

$L__BB3_2:
    ret;
}"#
        }
        StandardOp::CameraTransform => {
            r#".version 9.3
.target sm_75
.address_size 64

.global .align 4 .b8 __cudart_i2opi_f[24] = {65, 144, 67, 60, 153, 149, 98, 219, 192, 221, 52, 245, 209, 87, 39, 252, 41, 21, 68, 78, 110, 131, 249, 162};

.visible .entry camera_transform_kernel(
    .param .u64 camera_transform_kernel_param_0,
    .param .u64 camera_transform_kernel_param_1,
    .param .u64 camera_transform_kernel_param_2,
    .param .u32 camera_transform_kernel_param_3
)
{
    .local .align 4 .b8 __local_depot4[28];
    .reg .b64 %SP;
    .reg .b64 %SPL;
    .reg .pred %p<42>;
    .reg .f32 %f<177>;
    .reg .b32 %r<225>;
    .reg .f64 %fd<9>;
    .reg .b64 %rd<98>;

    mov.u64 %SPL, __local_depot4;
    ld.param.u64 %rd28, [camera_transform_kernel_param_0];
    ld.param.u64 %rd29, [camera_transform_kernel_param_1];
    ld.param.u64 %rd30, [camera_transform_kernel_param_2];
    ld.param.u32 %r76, [camera_transform_kernel_param_3];
    add.u64 %rd1, %SPL, 0;
    mov.u32 %r77, %ntid.x;
    mov.u32 %r78, %ctaid.x;
    mov.u32 %r79, %tid.x;
    mad.lo.s32 %r1, %r78, %r77, %r79;
    setp.ge.u32 %p1, %r1, %r76;
    @%p1 bra $L__BB4_50;

    cvta.to.global.u64 %rd2, %rd30;
    cvta.to.global.u64 %rd32, %rd29;
    cvta.to.global.u64 %rd33, %rd28;
    mul.lo.s32 %r2, %r1, 3;
    mul.lo.s32 %r3, %r1, 6;
    mul.wide.u32 %rd34, %r2, 4;
    add.s64 %rd35, %rd33, %rd34;
    add.s32 %r80, %r2, 1;
    mul.wide.u32 %rd36, %r80, 4;
    add.s64 %rd37, %rd33, %rd36;
    add.s32 %r81, %r2, 2;
    mul.wide.u32 %rd38, %r81, 4;
    add.s64 %rd39, %rd33, %rd38;
    ld.global.f32 %f1, [%rd32];
    ld.global.f32 %f2, [%rd32+4];
    ld.global.f32 %f3, [%rd32+8];
    ld.global.f32 %f4, [%rd32+12];
    ld.global.f32 %f5, [%rd32+16];
    ld.global.f32 %f6, [%rd32+20];
    ld.global.f32 %f7, [%rd32+24];
    ld.global.f32 %f8, [%rd32+28];
    ld.global.f32 %f9, [%rd32+32];
    ld.global.f32 %f59, [%rd32+36];
    ld.global.f32 %f60, [%rd35];
    sub.f32 %f61, %f60, %f59;
    ld.global.f32 %f62, [%rd32+48];
    mul.f32 %f10, %f61, %f62;
    ld.global.f32 %f63, [%rd32+40];
    ld.global.f32 %f64, [%rd37];
    sub.f32 %f65, %f64, %f63;
    mul.f32 %f11, %f65, %f62;
    ld.global.f32 %f66, [%rd32+44];
    ld.global.f32 %f67, [%rd39];
    sub.f32 %f68, %f67, %f66;
    mul.f32 %f12, %f68, %f62;
    mul.f32 %f69, %f2, 0f3F22F983;
    cvt.rni.s32.f32 %r216, %f69;
    cvt.rn.f32.s32 %f70, %r216;
    mov.f32 %f71, 0fBFC90FDA;
    fma.rn.f32 %f72, %f70, %f71, %f2;
    mov.f32 %f73, 0fB3A22168;
    fma.rn.f32 %f74, %f70, %f73, %f72;
    mov.f32 %f75, 0fA7C234C5;
    fma.rn.f32 %f168, %f70, %f75, %f74;
    abs.f32 %f14, %f2;
    setp.ltu.f32 %p2, %f14, 0f47CE4780;
    add.s64 %rd3, %rd1, 24;
    mov.u32 %r212, %r216;
    mov.f32 %f165, %f168;
    @%p2 bra $L__BB4_9;

    setp.eq.f32 %p3, %f14, 0f7F800000;
    @%p3 bra $L__BB4_8;
    bra.uni $L__BB4_3;

$L__BB4_8:
    mov.f32 %f78, 0f00000000;
    mul.rn.f32 %f165, %f2, %f78;
    mov.u32 %r212, 0;
    bra.uni $L__BB4_9;

$L__BB4_3:
    mov.b32 %r5, %f2;
    shr.u32 %r83, %r5, 23;
    and.b32 %r84, %r83, 255;
    add.s32 %r6, %r84, -128;
    shl.b32 %r85, %r5, 8;
    or.b32 %r7, %r85, -2147483648;
    shr.u32 %r8, %r6, 5;
    mov.u64 %rd88, 0;
    mov.u32 %r209, 0;
    mov.u64 %rd87, __cudart_i2opi_f;
    mov.u64 %rd86, %rd1;

$L__BB4_4:
    .pragma "nounroll";
    ld.global.nc.u32 %r86, [%rd87];
    mad.wide.u32 %rd42, %r86, %r7, %rd88;
    shr.u64 %rd88, %rd42, 32;
    st.local.u32 [%rd86], %rd42;
    add.s64 %rd87, %rd87, 4;
    add.s64 %rd86, %rd86, 4;
    add.s32 %r209, %r209, 1;
    setp.ne.s32 %p4, %r209, 6;
    @%p4 bra $L__BB4_4;

    st.local.u32 [%rd3], %rd88;
    mov.u32 %r87, 4;
    sub.s32 %r11, %r87, %r8;
    mov.u32 %r88, 6;
    sub.s32 %r89, %r88, %r8;
    mul.wide.s32 %rd43, %r89, 4;
    add.s64 %rd44, %rd1, %rd43;
    ld.local.u32 %r210, [%rd44];
    ld.local.u32 %r211, [%rd44+-4];
    and.b32 %r14, %r6, 31;
    setp.eq.s32 %p5, %r14, 0;
    @%p5 bra $L__BB4_7;

    mov.u32 %r90, 32;
    sub.s32 %r91, %r90, %r14;
    shr.u32 %r92, %r211, %r91;
    shl.b32 %r93, %r210, %r14;
    add.s32 %r210, %r92, %r93;
    mul.wide.s32 %rd45, %r11, 4;
    add.s64 %rd46, %rd1, %rd45;
    ld.local.u32 %r94, [%rd46];
    shr.u32 %r95, %r94, %r91;
    shl.b32 %r96, %r211, %r14;
    add.s32 %r211, %r95, %r96;

$L__BB4_7:
    and.b32 %r97, %r5, -2147483648;
    shr.u32 %r98, %r211, 30;
    shl.b32 %r99, %r210, 2;
    or.b32 %r100, %r98, %r99;
    shr.u32 %r101, %r100, 31;
    shr.u32 %r102, %r210, 30;
    add.s32 %r103, %r101, %r102;
    neg.s32 %r104, %r103;
    setp.eq.s32 %p6, %r97, 0;
    selp.b32 %r212, %r103, %r104, %p6;
    setp.ne.s32 %p7, %r101, 0;
    xor.b32 %r105, %r97, -2147483648;
    selp.b32 %r106, %r105, %r97, %p7;
    selp.b32 %r107, -1, 0, %p7;
    xor.b32 %r108, %r100, %r107;
    shl.b32 %r109, %r211, 2;
    xor.b32 %r110, %r109, %r107;
    cvt.u64.u32 %rd47, %r108;
    cvt.u64.u32 %rd48, %r110;
    bfi.b64 %rd49, %rd47, %rd48, 32, 32;
    cvt.rn.f64.s64 %fd1, %rd49;
    mul.f64 %fd2, %fd1, 0d3BF921FB54442D19;
    cvt.rn.f32.f64 %f76, %fd2;
    setp.eq.s32 %p8, %r106, 0;
    neg.f32 %f77, %f76;
    selp.f32 %f165, %f76, %f77, %p8;

$L__BB4_9:
    add.s32 %r21, %r212, 1;
    and.b32 %r22, %r21, 1;
    setp.eq.s32 %p9, %r22, 0;
    selp.f32 %f18, %f165, 0f3F800000, %p9;
    mul.rn.f32 %f19, %f165, %f165;
    mov.f32 %f166, 0fB94D4153;
    @%p9 bra $L__BB4_11;

    mov.f32 %f80, 0fBAB607ED;
    mov.f32 %f81, 0f37CBAC00;
    fma.rn.f32 %f166, %f81, %f19, %f80;

$L__BB4_11:
    selp.f32 %f82, 0f3C0885E4, 0f3D2AAABB, %p9;
    fma.rn.f32 %f83, %f166, %f19, %f82;
    selp.f32 %f84, 0fBE2AAAA8, 0fBEFFFFFF, %p9;
    fma.rn.f32 %f85, %f83, %f19, %f84;
    mov.f32 %f86, 0f00000000;
    fma.rn.f32 %f87, %f19, %f18, %f86;
    fma.rn.f32 %f167, %f85, %f87, %f18;
    and.b32 %r112, %r21, 2;
    setp.eq.s32 %p11, %r112, 0;
    @%p11 bra $L__BB4_13;

    mov.f32 %f89, 0fBF800000;
    fma.rn.f32 %f167, %f167, %f89, %f86;

$L__BB4_13:
    @%p2 bra $L__BB4_21;

    setp.eq.f32 %p13, %f14, 0f7F800000;
    @%p13 bra $L__BB4_20;
    bra.uni $L__BB4_15;

$L__BB4_20:
    mov.f32 %f92, 0f00000000;
    mul.rn.f32 %f168, %f2, %f92;
    mov.u32 %r216, 0;
    bra.uni $L__BB4_21;

$L__BB4_15:
    mov.b32 %r23, %f2;
    shr.u32 %r114, %r23, 23;
    and.b32 %r115, %r114, 255;
    add.s32 %r24, %r115, -128;
    shl.b32 %r116, %r23, 8;
    or.b32 %r25, %r116, -2147483648;
    shr.u32 %r26, %r24, 5;
    mov.u64 %rd91, 0;
    mov.u32 %r213, 0;
    mov.u64 %rd90, __cudart_i2opi_f;
    mov.u64 %rd89, %rd1;

$L__BB4_16:
    .pragma "nounroll";
    ld.global.nc.u32 %r117, [%rd90];
    mad.wide.u32 %rd52, %r117, %r25, %rd91;
    shr.u64 %rd91, %rd52, 32;
    st.local.u32 [%rd89], %rd52;
    add.s64 %rd90, %rd90, 4;
    add.s64 %rd89, %rd89, 4;
    add.s32 %r213, %r213, 1;
    setp.ne.s32 %p14, %r213, 6;
    @%p14 bra $L__BB4_16;

    st.local.u32 [%rd3], %rd91;
    mov.u32 %r118, 4;
    sub.s32 %r29, %r118, %r26;
    mov.u32 %r119, 6;
    sub.s32 %r120, %r119, %r26;
    mul.wide.s32 %rd53, %r120, 4;
    add.s64 %rd54, %rd1, %rd53;
    ld.local.u32 %r214, [%rd54];
    ld.local.u32 %r215, [%rd54+-4];
    and.b32 %r32, %r24, 31;
    setp.eq.s32 %p15, %r32, 0;
    @%p15 bra $L__BB4_19;

    mov.u32 %r121, 32;
    sub.s32 %r122, %r121, %r32;
    shr.u32 %r123, %r215, %r122;
    shl.b32 %r124, %r214, %r32;
    add.s32 %r214, %r123, %r124;
    mul.wide.s32 %rd55, %r29, 4;
    add.s64 %rd56, %rd1, %rd55;
    ld.local.u32 %r125, [%rd56];
    shr.u32 %r126, %r125, %r122;
    shl.b32 %r127, %r215, %r32;
    add.s32 %r215, %r126, %r127;

$L__BB4_19:
    and.b32 %r128, %r23, -2147483648;
    shr.u32 %r129, %r215, 30;
    shl.b32 %r130, %r214, 2;
    or.b32 %r131, %r129, %r130;
    shr.u32 %r132, %r131, 31;
    shr.u32 %r133, %r214, 30;
    add.s32 %r134, %r132, %r133;
    neg.s32 %r135, %r134;
    setp.eq.s32 %p16, %r128, 0;
    selp.b32 %r216, %r134, %r135, %p16;
    setp.ne.s32 %p17, %r132, 0;
    xor.b32 %r136, %r128, -2147483648;
    selp.b32 %r137, %r136, %r128, %p17;
    selp.b32 %r138, -1, 0, %p17;
    xor.b32 %r139, %r131, %r138;
    shl.b32 %r140, %r215, 2;
    xor.b32 %r141, %r140, %r138;
    cvt.u64.u32 %rd57, %r139;
    cvt.u64.u32 %rd58, %r141;
    bfi.b64 %rd59, %rd57, %rd58, 32, 32;
    cvt.rn.f64.s64 %fd3, %rd59;
    mul.f64 %fd4, %fd3, 0d3BF921FB54442D19;
    cvt.rn.f32.f64 %f90, %fd4;
    setp.eq.s32 %p18, %r137, 0;
    neg.f32 %f91, %f90;
    selp.f32 %f168, %f90, %f91, %p18;

$L__BB4_21:
    and.b32 %r39, %r216, 1;
    setp.eq.s32 %p19, %r39, 0;
    selp.f32 %f28, %f168, 0f3F800000, %p19;
    mul.rn.f32 %f29, %f168, %f168;
    mov.f32 %f169, 0fB94D4153;
    @%p19 bra $L__BB4_23;

    mov.f32 %f94, 0fBAB607ED;
    mov.f32 %f95, 0f37CBAC00;
    fma.rn.f32 %f169, %f95, %f29, %f94;

$L__BB4_23:
    selp.f32 %f96, 0f3C0885E4, 0f3D2AAABB, %p19;
    fma.rn.f32 %f97, %f169, %f29, %f96;
    selp.f32 %f98, 0fBE2AAAA8, 0fBEFFFFFF, %p19;
    fma.rn.f32 %f99, %f97, %f29, %f98;
    mov.f32 %f100, 0f00000000;
    fma.rn.f32 %f101, %f29, %f28, %f100;
    fma.rn.f32 %f170, %f99, %f101, %f28;
    and.b32 %r143, %r216, 2;
    setp.eq.s32 %p21, %r143, 0;
    @%p21 bra $L__BB4_25;

    mov.f32 %f103, 0fBF800000;
    fma.rn.f32 %f170, %f170, %f103, %f100;

$L__BB4_25:
    mul.f32 %f104, %f12, %f170;
    fma.rn.f32 %f35, %f10, %f167, %f104;
    mul.f32 %f105, %f12, %f167;
    mul.f32 %f106, %f10, %f170;
    sub.f32 %f36, %f105, %f106;
    mul.f32 %f107, %f1, 0f3F22F983;
    cvt.rni.s32.f32 %r224, %f107;
    cvt.rn.f32.s32 %f108, %r224;
    mov.f32 %f109, 0fBFC90FDA;
    fma.rn.f32 %f110, %f108, %f109, %f1;
    mov.f32 %f111, 0fB3A22168;
    fma.rn.f32 %f112, %f108, %f111, %f110;
    mov.f32 %f113, 0fA7C234C5;
    fma.rn.f32 %f174, %f108, %f113, %f112;
    abs.f32 %f38, %f1;
    setp.ltu.f32 %p22, %f38, 0f47CE4780;
    mov.u32 %r220, %r224;
    mov.f32 %f171, %f174;
    @%p22 bra $L__BB4_33;

    setp.eq.f32 %p23, %f38, 0f7F800000;
    @%p23 bra $L__BB4_32;
    bra.uni $L__BB4_27;

$L__BB4_32:
    mov.f32 %f116, 0f00000000;
    mul.rn.f32 %f171, %f1, %f116;
    mov.u32 %r220, 0;
    bra.uni $L__BB4_33;

$L__BB4_27:
    mov.b32 %r41, %f1;
    shr.u32 %r145, %r41, 23;
    and.b32 %r146, %r145, 255;
    add.s32 %r42, %r146, -128;
    shl.b32 %r147, %r41, 8;
    or.b32 %r43, %r147, -2147483648;
    shr.u32 %r44, %r42, 5;
    mov.u64 %rd94, 0;
    mov.u32 %r217, 0;
    mov.u64 %rd93, __cudart_i2opi_f;
    mov.u64 %rd92, %rd1;

$L__BB4_28:
    .pragma "nounroll";
    ld.global.nc.u32 %r148, [%rd93];
    mad.wide.u32 %rd62, %r148, %r43, %rd94;
    shr.u64 %rd94, %rd62, 32;
    st.local.u32 [%rd92], %rd62;
    add.s64 %rd93, %rd93, 4;
    add.s64 %rd92, %rd92, 4;
    add.s32 %r217, %r217, 1;
    setp.ne.s32 %p24, %r217, 6;
    @%p24 bra $L__BB4_28;

    st.local.u32 [%rd3], %rd94;
    mov.u32 %r149, 4;
    sub.s32 %r47, %r149, %r44;
    mov.u32 %r150, 6;
    sub.s32 %r151, %r150, %r44;
    mul.wide.s32 %rd63, %r151, 4;
    add.s64 %rd64, %rd1, %rd63;
    ld.local.u32 %r218, [%rd64];
    ld.local.u32 %r219, [%rd64+-4];
    and.b32 %r50, %r42, 31;
    setp.eq.s32 %p25, %r50, 0;
    @%p25 bra $L__BB4_31;

    mov.u32 %r152, 32;
    sub.s32 %r153, %r152, %r50;
    shr.u32 %r154, %r219, %r153;
    shl.b32 %r155, %r218, %r50;
    add.s32 %r218, %r154, %r155;
    mul.wide.s32 %rd65, %r47, 4;
    add.s64 %rd66, %rd1, %rd65;
    ld.local.u32 %r156, [%rd66];
    shr.u32 %r157, %r156, %r153;
    shl.b32 %r158, %r219, %r50;
    add.s32 %r219, %r157, %r158;

$L__BB4_31:
    and.b32 %r159, %r41, -2147483648;
    shr.u32 %r160, %r219, 30;
    shl.b32 %r161, %r218, 2;
    or.b32 %r162, %r160, %r161;
    shr.u32 %r163, %r162, 31;
    shr.u32 %r164, %r218, 30;
    add.s32 %r165, %r163, %r164;
    neg.s32 %r166, %r165;
    setp.eq.s32 %p26, %r159, 0;
    selp.b32 %r220, %r165, %r166, %p26;
    setp.ne.s32 %p27, %r163, 0;
    xor.b32 %r167, %r159, -2147483648;
    selp.b32 %r168, %r167, %r159, %p27;
    selp.b32 %r169, -1, 0, %p27;
    xor.b32 %r170, %r162, %r169;
    shl.b32 %r171, %r219, 2;
    xor.b32 %r172, %r171, %r169;
    cvt.u64.u32 %rd67, %r170;
    cvt.u64.u32 %rd68, %r172;
    bfi.b64 %rd69, %rd67, %rd68, 32, 32;
    cvt.rn.f64.s64 %fd5, %rd69;
    mul.f64 %fd6, %fd5, 0d3BF921FB54442D19;
    cvt.rn.f32.f64 %f114, %fd6;
    setp.eq.s32 %p28, %r168, 0;
    neg.f32 %f115, %f114;
    selp.f32 %f171, %f114, %f115, %p28;

$L__BB4_33:
    add.s32 %r57, %r220, 1;
    and.b32 %r58, %r57, 1;
    setp.eq.s32 %p29, %r58, 0;
    selp.f32 %f42, %f171, 0f3F800000, %p29;
    mul.rn.f32 %f43, %f171, %f171;
    mov.f32 %f172, 0fB94D4153;
    @%p29 bra $L__BB4_35;

    mov.f32 %f118, 0fBAB607ED;
    mov.f32 %f119, 0f37CBAC00;
    fma.rn.f32 %f172, %f119, %f43, %f118;

$L__BB4_35:
    selp.f32 %f120, 0f3C0885E4, 0f3D2AAABB, %p29;
    fma.rn.f32 %f121, %f172, %f43, %f120;
    selp.f32 %f122, 0fBE2AAAA8, 0fBEFFFFFF, %p29;
    fma.rn.f32 %f123, %f121, %f43, %f122;
    mov.f32 %f124, 0f00000000;
    fma.rn.f32 %f125, %f43, %f42, %f124;
    fma.rn.f32 %f173, %f123, %f125, %f42;
    and.b32 %r174, %r57, 2;
    setp.eq.s32 %p31, %r174, 0;
    @%p31 bra $L__BB4_37;

    mov.f32 %f127, 0fBF800000;
    fma.rn.f32 %f173, %f173, %f127, %f124;

$L__BB4_37:
    @%p22 bra $L__BB4_45;

    setp.eq.f32 %p33, %f38, 0f7F800000;
    @%p33 bra $L__BB4_44;
    bra.uni $L__BB4_39;

$L__BB4_44:
    mov.f32 %f130, 0f00000000;
    mul.rn.f32 %f174, %f1, %f130;
    mov.u32 %r224, 0;
    bra.uni $L__BB4_45;

$L__BB4_39:
    mov.b32 %r59, %f1;
    shr.u32 %r176, %r59, 23;
    and.b32 %r177, %r176, 255;
    add.s32 %r60, %r177, -128;
    shl.b32 %r178, %r59, 8;
    or.b32 %r61, %r178, -2147483648;
    shr.u32 %r62, %r60, 5;
    mov.u64 %rd97, 0;
    mov.u32 %r221, 0;
    mov.u64 %rd96, __cudart_i2opi_f;
    mov.u64 %rd95, %rd1;

$L__BB4_40:
    .pragma "nounroll";
    ld.global.nc.u32 %r179, [%rd96];
    mad.wide.u32 %rd72, %r179, %r61, %rd97;
    shr.u64 %rd97, %rd72, 32;
    st.local.u32 [%rd95], %rd72;
    add.s64 %rd96, %rd96, 4;
    add.s64 %rd95, %rd95, 4;
    add.s32 %r221, %r221, 1;
    setp.ne.s32 %p34, %r221, 6;
    @%p34 bra $L__BB4_40;

    st.local.u32 [%rd3], %rd97;
    mov.u32 %r180, 4;
    sub.s32 %r65, %r180, %r62;
    mov.u32 %r181, 6;
    sub.s32 %r182, %r181, %r62;
    mul.wide.s32 %rd73, %r182, 4;
    add.s64 %rd74, %rd1, %rd73;
    ld.local.u32 %r222, [%rd74];
    ld.local.u32 %r223, [%rd74+-4];
    and.b32 %r68, %r60, 31;
    setp.eq.s32 %p35, %r68, 0;
    @%p35 bra $L__BB4_43;

    mov.u32 %r183, 32;
    sub.s32 %r184, %r183, %r68;
    shr.u32 %r185, %r223, %r184;
    shl.b32 %r186, %r222, %r68;
    add.s32 %r222, %r185, %r186;
    mul.wide.s32 %rd75, %r65, 4;
    add.s64 %rd76, %rd1, %rd75;
    ld.local.u32 %r187, [%rd76];
    shr.u32 %r188, %r187, %r184;
    shl.b32 %r189, %r223, %r68;
    add.s32 %r223, %r188, %r189;

$L__BB4_43:
    and.b32 %r190, %r59, -2147483648;
    shr.u32 %r191, %r223, 30;
    shl.b32 %r192, %r222, 2;
    or.b32 %r193, %r191, %r192;
    shr.u32 %r194, %r193, 31;
    shr.u32 %r195, %r222, 30;
    add.s32 %r196, %r194, %r195;
    neg.s32 %r197, %r196;
    setp.eq.s32 %p36, %r190, 0;
    selp.b32 %r224, %r196, %r197, %p36;
    setp.ne.s32 %p37, %r194, 0;
    xor.b32 %r198, %r190, -2147483648;
    selp.b32 %r199, %r198, %r190, %p37;
    selp.b32 %r200, -1, 0, %p37;
    xor.b32 %r201, %r193, %r200;
    shl.b32 %r202, %r223, 2;
    xor.b32 %r203, %r202, %r200;
    cvt.u64.u32 %rd77, %r201;
    cvt.u64.u32 %rd78, %r203;
    bfi.b64 %rd79, %rd77, %rd78, 32, 32;
    cvt.rn.f64.s64 %fd7, %rd79;
    mul.f64 %fd8, %fd7, 0d3BF921FB54442D19;
    cvt.rn.f32.f64 %f128, %fd8;
    setp.eq.s32 %p38, %r199, 0;
    neg.f32 %f129, %f128;
    selp.f32 %f174, %f128, %f129, %p38;

$L__BB4_45:
    and.b32 %r75, %r224, 1;
    setp.eq.s32 %p39, %r75, 0;
    selp.f32 %f52, %f174, 0f3F800000, %p39;
    mul.rn.f32 %f53, %f174, %f174;
    mov.f32 %f175, 0fB94D4153;
    @%p39 bra $L__BB4_47;

    mov.f32 %f132, 0fBAB607ED;
    mov.f32 %f133, 0f37CBAC00;
    fma.rn.f32 %f175, %f133, %f53, %f132;

$L__BB4_47:
    selp.f32 %f134, 0f3C0885E4, 0f3D2AAABB, %p39;
    fma.rn.f32 %f135, %f175, %f53, %f134;
    selp.f32 %f136, 0fBE2AAAA8, 0fBEFFFFFF, %p39;
    fma.rn.f32 %f137, %f135, %f53, %f136;
    mov.f32 %f138, 0f00000000;
    fma.rn.f32 %f139, %f53, %f52, %f138;
    fma.rn.f32 %f176, %f137, %f139, %f52;
    and.b32 %r205, %r224, 2;
    setp.eq.s32 %p41, %r205, 0;
    @%p41 bra $L__BB4_49;

    mov.f32 %f141, 0fBF800000;
    fma.rn.f32 %f176, %f176, %f141, %f138;

$L__BB4_49:
    mul.f32 %f142, %f36, %f176;
    mul.f32 %f143, %f11, %f173;
    sub.f32 %f144, %f143, %f142;
    mul.f32 %f145, %f11, %f176;
    fma.rn.f32 %f146, %f36, %f173, %f145;
    add.f32 %f147, %f7, %f146;
    mul.f32 %f148, %f3, %f6;
    div.rn.f32 %f149, %f148, %f147;
    fma.rn.f32 %f150, %f8, 0f3F000000, %f4;
    fma.rn.f32 %f151, %f35, %f149, %f150;
    fma.rn.f32 %f152, %f9, 0f3F000000, %f5;
    mul.f32 %f153, %f144, %f149;
    sub.f32 %f154, %f152, %f153;
    mov.f32 %f155, 0f43960000;
    sub.f32 %f156, %f155, %f146;
    div.rn.f32 %f157, %f156, 0f43C80000;
    mov.f32 %f158, 0f3F800000;
    min.f32 %f159, %f158, %f157;
    mov.f32 %f160, 0f3E99999A;
    max.f32 %f161, %f160, %f159;
    fma.rn.f32 %f162, %f161, 0f40800000, 0f40400000;
    fma.rn.f32 %f163, %f161, 0f3FC00000, 0f3F800000;
    fma.rn.f32 %f164, %f161, 0f3F000000, 0f3F000000;
    mul.wide.u32 %rd80, %r3, 4;
    add.s64 %rd81, %rd2, %rd80;
    st.global.f32 [%rd81], %f151;
    st.global.f32 [%rd81+4], %f154;
    add.s32 %r206, %r2, %r2;
    add.s32 %r207, %r206, 2;
    mul.wide.u32 %rd82, %r207, 4;
    add.s64 %rd83, %rd2, %rd82;
    st.global.f32 [%rd83], %f162;
    st.global.f32 [%rd83+4], %f163;
    add.s32 %r208, %r3, 4;
    mul.wide.u32 %rd84, %r208, 4;
    add.s64 %rd85, %rd2, %rd84;
    st.global.f32 [%rd85], %f164;
    st.global.f32 [%rd85+4], %f161;

$L__BB4_50:
    ret;
}"#
        }
    }
}

// Standard op kernel source
pub fn  StandardOpKernelSource(
    op: StandardOp, backend: BackendKind,
) -> Result<KernelSource, crate::swarm::traits::SwarmError>
{
    match backend {
        BackendKind::Cpu => Ok( KernelSource::CpuStandard( op, crate::flock::StandardOpCpuKernelFn( op))),
        BackendKind::RustGpu => crate::drove::ComputeSpirV( op)
            .map( KernelSource::SpirV)
            .ok_or_else( || crate::swarm::traits::SwarmError::CompilationError(
                format!( "Drove has no SPIR-V entry point for {}", StandardOpLabel( op)),
            )),
        BackendKind::CudaOxide => Ok( KernelSource::Ptx( StandardOpPtx( op))),
    }
}

//-------------------------------------------------------------------------------------------------
