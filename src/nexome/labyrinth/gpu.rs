// gpu.rs -----------------------------------------------------------------------------------------
use crate::heist::token::CancellationToken;
use crate::labyrinth::affine::{ AffineStepReport, AffineStopReason, PreparedAffineModel };
use crate::labyrinth::error::{ LabyrinthError, LabyrinthErrorKind };
use crate::labyrinth::tensor::ValidateFiniteF32;
use crate::silo::{ Arr, MutArr };
use crate::swarm::backend::IComputeBackend;
use crate::swarm::cuda_engine::{ CudaBuffer, CudaKernel, CudaOxideEngine };
use crate::swarm::traits::{ BufferUsage, KernelSource, WorkgroupDim };
use crate::swarm::wgpu_engine::{ WgpuComputeEngine, WgpuPreparedDispatch };
use bytemuck::{ Pod, Zeroable };
use core::ffi::c_void;

//-------------------------------------------------------------------------------------------------

pub const K_AFFINE_WORKGROUP_WIDTH: u32 = 64;

pub const K_AFFINE_RELU_WGSL: &str = r#"
struct AffineParams {
    batch_size: u32,
    in_dim:     u32,
    out_dim:    u32,
    _pad:       u32,
};

@group(0) @binding(0) var<uniform> params: AffineParams;
@group(0) @binding(1) var<storage, read> input_x: array<f32>;
@group(0) @binding(2) var<storage, read> weight_w: array<f32>;
@group(0) @binding(3) var<storage, read> bias_b: array<f32>;
@group(0) @binding(4) var<storage, read_write> output_y: array<f32>;

@compute @workgroup_size(64)
fn affine_relu_cs(@builtin(global_invocation_id) gid: vec3<u32>) {
    let idx = gid.x;
    let total = params.batch_size * params.out_dim;
    if idx >= total || idx >= arrayLength(&output_y) {
        return;
    }
    let b = idx / params.out_dim;
    let o = idx % params.out_dim;
    let x_base = b * params.in_dim;
    let w_base = o * params.in_dim;
    if x_base + params.in_dim > arrayLength(&input_x)
        || w_base + params.in_dim > arrayLength(&weight_w)
        || o >= arrayLength(&bias_b)
    {
        return;
    }
    var acc: f32 = bias_b[o];
    var i: u32 = 0u;
    loop {
        if i >= params.in_dim {
            break;
        }
        acc = acc + input_x[x_base + i] * weight_w[w_base + i];
        i = i + 1u;
    }
    // Preserve nonfinite accumulators so host validation can reject the result.
    let nonfinite = (bitcast<u32>(acc) & 0x7f800000u) == 0x7f800000u;
    if nonfinite || acc > 0.0 {
        output_y[idx] = acc;
    } else {
        output_y[idx] = 0.0;
    }
}
"#;

//-------------------------------------------------------------------------------------------------

#[repr( C)]
#[derive( Clone, Copy, Debug, PartialEq, Eq, Pod, Zeroable)]
struct AffineGpuParams
{
    _BatchSize: u32,
    _InDim:     u32,
    _OutDim:    u32,
    _Padding:   u32,
}

//-------------------------------------------------------------------------------------------------

/// Owns one writable GPU workspace and its prepared dispatch on the borrowed Swarm engine.
pub struct WgpuAffineSession< 'a>
{
    _Model:                PreparedAffineModel,
    _Dispatch:             WgpuPreparedDispatch< 'a>,
    _InputBuf:             wgpu::Buffer,
    _OutputBuf:            wgpu::Buffer,
    _InitialBytesUploaded: u64,
    _InFlight:             bool,
}

impl< 'a> WgpuAffineSession< 'a>
{
    pub fn  Prepare(
        engine: &'a WgpuComputeEngine,
        model: &PreparedAffineModel,
        weights: Arr< '_, f32>,
        bias: Arr< '_, f32>,
    ) -> Result< Self, LabyrinthError>
    {
        model.ValidateParameters( weights, bias)?;

        let     limits = engine.Device().limits();
        let     maxStorage = limits.max_buffer_size.min( u64::from( limits.max_storage_buffer_binding_size));
        model.InputDesc().ValidateMinBytes( maxStorage as usize, "device input")?;
        model.WeightDesc().ValidateMinBytes( maxStorage as usize, "device weights")?;
        model.BiasDesc().ValidateMinBytes( maxStorage as usize, "device bias")?;
        model.OutputDesc().ValidateMinBytes( maxStorage as usize, "device output")?;

        let     workgroupsX = model.OutputDesc().ElementCount().div_ceil( K_AFFINE_WORKGROUP_WIDTH);
        if workgroupsX > limits.max_compute_workgroups_per_dimension
            || K_AFFINE_WORKGROUP_WIDTH > limits.max_compute_workgroup_size_x
            || K_AFFINE_WORKGROUP_WIDTH > limits.max_compute_invocations_per_workgroup
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::ShapeOverflow,
                "Affine dispatch exceeds device workgroup limits",
            ));
        }

        let     kernel = engine.CompileKernel(
            "labyrinth_affine_relu",
            "affine_relu_cs",
            &KernelSource::Wgsl( K_AFFINE_RELU_WGSL),
        )?;

        let     cfg = model.Config();
        let     params = AffineGpuParams {
            _BatchSize: cfg.batch_size,
            _InDim:     cfg.in_dim,
            _OutDim:    cfg.out_dim,
            _Padding:   0,
        };
        let     paramsBytes = bytemuck::bytes_of( &params);
        let     paramsBuf = engine.CreateBufferInit(
            "labyrinth_affine_params", paramsBytes, wgpu::BufferUsages::UNIFORM,
        );
        let     inputBuf = engine.CreateBuffer(
            "labyrinth_affine_input",
            u64::from( model.InputDesc().ByteCount()),
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        );
        let     weightBuf = engine.CreateBufferInit(
            "labyrinth_affine_weights", weights.CastArr().into(), wgpu::BufferUsages::STORAGE,
        );
        let     biasBuf = engine.CreateBufferInit(
            "labyrinth_affine_bias", bias.CastArr().into(), wgpu::BufferUsages::STORAGE,
        );
        let     outputBuf = engine.CreateBuffer(
            "labyrinth_affine_output",
            u64::from( model.OutputDesc().ByteCount()),
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        );
        let     dispatch = engine.PrepareDispatch(
            &kernel,
            Arr::from( &[&paramsBuf, &inputBuf, &weightBuf, &biasBuf, &outputBuf]),
            WorkgroupDim::Linear( workgroupsX),
        )?;
        return Ok( Self {
            _Model:                *model,
            _Dispatch:             dispatch,
            _InputBuf:             inputBuf,
            _OutputBuf:            outputBuf,
            _InitialBytesUploaded: paramsBytes.len() as u64 + weightBuf.size() + biasBuf.size(),
            _InFlight:             false,
        });
    }

    #[inline]
    pub fn  AdapterName( &self) -> &str
    {
        return self._Dispatch.Engine().AdapterName();
    }

    #[inline]
    pub fn  InitialBytesUploaded( &self) -> u64
    {
        return self._InitialBytesUploaded;
    }

    pub fn  Forward(
        &mut self,
        inputs: Arr< '_, f32>,
        mut outOutput: MutArr< '_, f32>,
        cancel: Option< &CancellationToken>,
    ) -> Result< AffineStepReport, LabyrinthError>
    {
        self._Model.ValidateInputs( inputs)?;
        self._Model.OutputDesc().ValidateElements( outOutput.Len(), "output")?;

        if cancel.is_some_and( |token| token.IsCancelled())
        {
            return Ok( self.Report( AffineStopReason::Cancelled));
        }

        let     engine = self._Dispatch.Engine();
        if self._InFlight
        {
            engine.Synchronize()?;
        }
        engine.Queue().write_buffer( &self._InputBuf, 0, inputs.CastArr().into());
        self._Dispatch.Submit();
        self._InFlight = true;
        // Readback is queued after the dispatch and waits for completion. A failed wait keeps the
        // workspace in flight until the next call can synchronize it.
        let     readback = engine.ReadbackF32( &self._OutputBuf, outOutput.Len() as usize)?;
        self._InFlight = false;

        if cancel.is_some_and( |token| token.IsCancelled())
        {
            return Ok( self.Report( AffineStopReason::Cancelled));
        }
        ValidateFiniteF32( readback.Arr(), "gpu_output")?;
        outOutput.CopyFrom( readback.Arr());
        return Ok( self.Report( AffineStopReason::Completed));
    }

    fn  Report( &self, stopReason: AffineStopReason) -> AffineStepReport
    {
        let     completed = u64::from( stopReason == AffineStopReason::Completed);
        return AffineStepReport {
            revision:      completed,
            step:          completed,
            loss:          0.0,
            output_count:  self._Model.OutputDesc().ElementCount(),
            stop_reason:   stopReason,
            backend_label: "WGPU",
            adapter_name:  self.AdapterName().to_owned(),
        };
    }
}

//-------------------------------------------------------------------------------------------------

pub const K_AFFINE_RELU_PTX: &str = r#".version 9.3
.target sm_75
.address_size 64

.visible .entry affine_relu_kernel(
    .param .u64 affine_relu_kernel_param_0,
    .param .u64 affine_relu_kernel_param_1,
    .param .u64 affine_relu_kernel_param_2,
    .param .u64 affine_relu_kernel_param_3,
    .param .u32 affine_relu_kernel_param_4,
    .param .u32 affine_relu_kernel_param_5,
    .param .u32 affine_relu_kernel_param_6
)
{
    .reg .pred %p<10>;
    .reg .f32 %f<29>;
    .reg .b32 %r<46>;
    .reg .b64 %rd<33>;

    ld.param.u64 %rd5, [affine_relu_kernel_param_0];
    ld.param.u64 %rd6, [affine_relu_kernel_param_1];
    ld.param.u64 %rd3, [affine_relu_kernel_param_2];
    ld.param.u64 %rd4, [affine_relu_kernel_param_3];
    ld.param.u32 %r15, [affine_relu_kernel_param_4];
    ld.param.u32 %r13, [affine_relu_kernel_param_5];
    ld.param.u32 %r14, [affine_relu_kernel_param_6];
    cvta.to.global.u64 %rd1, %rd6;
    cvta.to.global.u64 %rd2, %rd5;
    mov.u32 %r16, %ntid.x;
    mov.u32 %r17, %ctaid.x;
    mov.u32 %r18, %tid.x;
    mad.lo.s32 %r1, %r17, %r16, %r18;
    mul.lo.s32 %r19, %r14, %r15;
    setp.ge.u32 %p1, %r1, %r19;
    @%p1 bra $L__BB0_8;

    cvta.to.global.u64 %rd7, %rd3;
    div.u32 %r20, %r1, %r14;
    mul.lo.s32 %r2, %r20, %r13;
    mul.lo.s32 %r21, %r20, %r14;
    sub.s32 %r22, %r1, %r21;
    mul.lo.s32 %r3, %r22, %r13;
    mul.wide.u32 %rd8, %r22, 4;
    add.s64 %rd9, %rd7, %rd8;
    ld.global.f32 %f28, [%rd9];
    setp.eq.s32 %p2, %r13, 0;
    @%p2 bra $L__BB0_7;

    add.s32 %r24, %r13, -1;
    and.b32 %r45, %r13, 3;
    setp.lt.u32 %p3, %r24, 3;
    mov.u32 %r43, 0;
    @%p3 bra $L__BB0_5;

    sub.s32 %r5, %r45, %r13;
    mov.u32 %r43, 0;

$L__BB0_4:
    add.s32 %r26, %r43, %r2;
    mul.wide.u32 %rd10, %r26, 4;
    add.s64 %rd11, %rd2, %rd10;
    add.s32 %r27, %r43, %r3;
    mul.wide.u32 %rd12, %r27, 4;
    add.s64 %rd13, %rd1, %rd12;
    ld.global.f32 %f10, [%rd13];
    ld.global.f32 %f11, [%rd11];
    fma.rn.f32 %f12, %f11, %f10, %f28;
    add.s32 %r28, %r43, 1;
    add.s32 %r29, %r28, %r2;
    mul.wide.u32 %rd14, %r29, 4;
    add.s64 %rd15, %rd2, %rd14;
    add.s32 %r30, %r28, %r3;
    mul.wide.u32 %rd16, %r30, 4;
    add.s64 %rd17, %rd1, %rd16;
    ld.global.f32 %f13, [%rd17];
    ld.global.f32 %f14, [%rd15];
    fma.rn.f32 %f15, %f14, %f13, %f12;
    add.s32 %r31, %r43, 2;
    add.s32 %r32, %r31, %r2;
    mul.wide.u32 %rd18, %r32, 4;
    add.s64 %rd19, %rd2, %rd18;
    add.s32 %r33, %r31, %r3;
    mul.wide.u32 %rd20, %r33, 4;
    add.s64 %rd21, %rd1, %rd20;
    ld.global.f32 %f16, [%rd21];
    ld.global.f32 %f17, [%rd19];
    fma.rn.f32 %f18, %f17, %f16, %f15;
    add.s32 %r34, %r43, 3;
    add.s32 %r35, %r34, %r2;
    mul.wide.u32 %rd22, %r35, 4;
    add.s64 %rd23, %rd2, %rd22;
    add.s32 %r36, %r34, %r3;
    mul.wide.u32 %rd24, %r36, 4;
    add.s64 %rd25, %rd1, %rd24;
    ld.global.f32 %f19, [%rd25];
    ld.global.f32 %f20, [%rd23];
    fma.rn.f32 %f28, %f20, %f19, %f18;
    add.s32 %r43, %r43, 4;
    add.s32 %r37, %r5, %r43;
    setp.ne.s32 %p4, %r37, 0;
    @%p4 bra $L__BB0_4;

$L__BB0_5:
    setp.eq.s32 %p5, %r45, 0;
    @%p5 bra $L__BB0_7;

$L__BB0_6:
    .pragma "nounroll";
    add.s32 %r38, %r43, %r2;
    mul.wide.u32 %rd26, %r38, 4;
    add.s64 %rd27, %rd2, %rd26;
    add.s32 %r39, %r43, %r3;
    mul.wide.u32 %rd28, %r39, 4;
    add.s64 %rd29, %rd1, %rd28;
    ld.global.f32 %f21, [%rd29];
    ld.global.f32 %f22, [%rd27];
    fma.rn.f32 %f28, %f22, %f21, %f28;
    add.s32 %r43, %r43, 1;
    add.s32 %r45, %r45, -1;
    setp.ne.s32 %p6, %r45, 0;
    @%p6 bra $L__BB0_6;

$L__BB0_7:
    mov.b32 %r40, %f28;
    and.b32 %r41, %r40, 2139095040;
    setp.eq.s32 %p7, %r41, 2139095040;
    setp.gt.f32 %p8, %f28, 0f00000000;
    or.pred %p9, %p8, %p7;
    selp.f32 %f23, %f28, 0f00000000, %p9;
    cvta.to.global.u64 %rd30, %rd4;
    mul.wide.u32 %rd31, %r1, 4;
    add.s64 %rd32, %rd30, %rd31;
    st.global.f32 [%rd32], %f23;

$L__BB0_8:
    ret;
}"#;

//-------------------------------------------------------------------------------------------------

/// Owns one resident CUDA workspace and prepared PTX kernel on a borrowed `CudaOxideEngine`.
pub struct CudaAffineSession< 'a>
{
    _Engine:               &'a CudaOxideEngine,
    _Model:                PreparedAffineModel,
    _Kernel:               CudaKernel,
    _InputBuf:             CudaBuffer,
    _WeightBuf:            CudaBuffer,
    _BiasBuf:              CudaBuffer,
    _OutputBuf:            CudaBuffer,
    _WorkgroupsX:          u32,
    _InitialBytesUploaded: u64,
}

impl< 'a> CudaAffineSession< 'a>
{
    pub fn	Prepare(
        engine: &'a CudaOxideEngine,
        model: &PreparedAffineModel,
        weights: Arr< '_, f32>,
        bias: Arr< '_, f32>,
    ) -> Result< Self, LabyrinthError>
    {
        model.ValidateParameters( weights, bias)?;

        let  	kernel = engine.CompileKernel(
            "labyrinth_affine_relu",
            "affine_relu_kernel",
            &KernelSource::Ptx( K_AFFINE_RELU_PTX.to_string()),
        )?;

        let  	inputBuf = engine.CreateBuffer(
            "labyrinth_cuda_input",
            model.InputDesc().ByteCount() as usize,
            BufferUsage::Storage() | BufferUsage::CopyDst(),
        )?;
        let  	weightBuf = engine.CreateBufferInit(
            "labyrinth_cuda_weights",
            weights.CastArr(),
            BufferUsage::Storage(),
        )?;
        let  	biasBuf = engine.CreateBufferInit(
            "labyrinth_cuda_bias",
            bias.CastArr(),
            BufferUsage::Storage(),
        )?;
        let  	outputBuf = engine.CreateBuffer(
            "labyrinth_cuda_output",
            model.OutputDesc().ByteCount() as usize,
            BufferUsage::Storage() | BufferUsage::CopySrc(),
        )?;

        let  	initialBytes = ( weightBuf.Size() + biasBuf.Size()) as u64;
        let  	workgroupsX = model.OutputDesc().ElementCount().div_ceil( K_AFFINE_WORKGROUP_WIDTH);
        return Ok( Self {
            _Engine:               engine,
            _Model:                *model,
            _Kernel:               kernel,
            _InputBuf:             inputBuf,
            _WeightBuf:            weightBuf,
            _BiasBuf:              biasBuf,
            _OutputBuf:            outputBuf,
            _WorkgroupsX:          workgroupsX,
            _InitialBytesUploaded: initialBytes,
        });
    }

    #[inline]
    pub fn	AdapterName( &self) -> &str
    {
        return self._Engine.DeviceName();
    }

    #[inline]
    pub fn	InitialBytesUploaded( &self) -> u64
    {
        return self._InitialBytesUploaded;
    }

    pub fn	Forward(
        &mut self,
        inputs: Arr< '_, f32>,
        mut outOutput: MutArr< '_, f32>,
        cancel: Option< &CancellationToken>,
    ) -> Result< AffineStepReport, LabyrinthError>
    {
        self._Model.ValidateInputs( inputs)?;
        self._Model.OutputDesc().ValidateElements( outOutput.Len(), "output")?;

        if cancel.is_some_and( |token| token.IsCancelled())
        {
            return Ok( self.Report( AffineStopReason::Cancelled));
        }

        self._Engine.WriteBuffer( &self._InputBuf, inputs.CastArr())?;

        let  	cfg = self._Model.Config();
        let  	mut xPtr = self._InputBuf.DevicePtr();
        let  	mut wPtr = self._WeightBuf.DevicePtr();
        let  	mut bPtr = self._BiasBuf.DevicePtr();
        let  	mut yPtr = self._OutputBuf.DevicePtr();
        let  	mut batch = cfg.batch_size;
        let  	mut inDim = cfg.in_dim;
        let  	mut outDim = cfg.out_dim;
        let  	mut params: [*mut c_void; 7] = [
            &mut xPtr as *mut u64 as *mut c_void,
            &mut wPtr as *mut u64 as *mut c_void,
            &mut bPtr as *mut u64 as *mut c_void,
            &mut yPtr as *mut u64 as *mut c_void,
            &mut batch as *mut u32 as *mut c_void,
            &mut inDim as *mut u32 as *mut c_void,
            &mut outDim as *mut u32 as *mut c_void,
        ];
        self._Engine.LaunchRaw(
            &self._Kernel,
            ( self._WorkgroupsX, 1, 1),
            ( K_AFFINE_WORKGROUP_WIDTH, 1, 1),
            &mut params,
        )?;
        self._Engine.Synchronize()?;

        let  	readback = self._Engine.ReadbackF32( &self._OutputBuf, outOutput.Len() as usize)?;

        if cancel.is_some_and( |token| token.IsCancelled())
        {
            return Ok( self.Report( AffineStopReason::Cancelled));
        }
        ValidateFiniteF32( readback.Arr(), "cuda_output")?;
        outOutput.CopyFrom( readback.Arr());
        return Ok( self.Report( AffineStopReason::Completed));
    }

    fn	Report( &self, stopReason: AffineStopReason) -> AffineStepReport
    {
        let  	completed = u64::from( stopReason == AffineStopReason::Completed);
        return AffineStepReport {
            revision:      completed,
            step:          completed,
            loss:          0.0,
            output_count:  self._Model.OutputDesc().ElementCount(),
            stop_reason:   stopReason,
            backend_label: "CudaOxide",
            adapter_name:  self.AdapterName().to_owned(),
        };
    }
}

//-------------------------------------------------------------------------------------------------
