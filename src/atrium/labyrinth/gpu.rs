// gpu.rs -----------------------------------------------------------------------------------------
use crate::heist::token::CancellationToken;
use crate::labyrinth::affine::{ AffineStepReport, AffineStopReason, PreparedAffineModel };
use crate::labyrinth::error::LabyrinthError;
#[cfg( feature = "gpu-wgpu")]
use crate::labyrinth::error::LabyrinthErrorKind;
use crate::labyrinth::tensor::ValidateFiniteF32;
use crate::silo::{ Arr, MutArr };
#[cfg( feature = "gpu-wgpu")]
use crate::swarm::backend::IComputeBackend;
use crate::swarm::cuda_engine::{ CudaOxideEngine, CudaPreparedAffine };
#[cfg( feature = "gpu-wgpu")]
use crate::swarm::traits::{ KernelSource, WorkgroupDim };
#[cfg( feature = "gpu-wgpu")]
use crate::swarm::wgpu_engine::{ WgpuComputeEngine, WgpuPreparedDispatch };
#[cfg( feature = "gpu-wgpu")]
use bytemuck::{ Pod, Zeroable };

// Prepared WGPU/CUDA affine sessions with reusable buffers and explicit completion.

//-------------------------------------------------------------------------------------------------

#[cfg( feature = "gpu-wgpu")]
pub const K_AFFINE_WORKGROUP_WIDTH: u32 = 64;

#[cfg( feature = "gpu-wgpu")]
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

/// GPU-compatible parameter block describing an affine dispatch.
#[cfg( feature = "gpu-wgpu")]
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
#[cfg( feature = "gpu-wgpu")]
pub struct WgpuAffineSession< 'a>
{
    _Model:                PreparedAffineModel,
    _Dispatch:             WgpuPreparedDispatch< 'a>,
    _InputBuf:             wgpu::Buffer,
    _OutputBuf:            wgpu::Buffer,
    _InitialBytesUploaded: u64,
    _InFlight:             bool,
}

#[cfg( feature = "gpu-wgpu")]
impl< 'a> WgpuAffineSession< 'a>
{
    // Prepare resources for the next rendering pass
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

    // Execute the affine forward pass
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

    // Build the affine step report from the run's stopping reason and counters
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

pub use crate::swarm::cuda_engine::K_AFFINE_RELU_PTX;

//-------------------------------------------------------------------------------------------------

/// Owns one resident CUDA workspace and prepared PTX kernel on a borrowed `CudaOxideEngine`.
pub struct CudaAffineSession< 'a>
{
    _Model: PreparedAffineModel,
    _Work:  CudaPreparedAffine< 'a>,
}

impl< 'a> CudaAffineSession< 'a>
{
    // Prepare resources for the next rendering pass
    pub fn  Prepare(
        engine: &'a CudaOxideEngine, model: &PreparedAffineModel,
        weights: Arr< '_, f32>, bias: Arr< '_, f32>,
    ) -> Result< Self, LabyrinthError>
    {
        model.ValidateParameters( weights, bias)?;
        let     cfg = model.Config();
        let     work = CudaPreparedAffine::Prepare(
            engine, [cfg.batch_size, cfg.in_dim, cfg.out_dim], weights, bias,
        )?;
        return Ok( Self { _Model: *model, _Work: work });
    }

    pub fn  AdapterName( &self) -> &str
    {
        return self._Work.AdapterName();
    }

    pub fn  InitialBytesUploaded( &self) -> u64
    {
        return self._Work.InitialBytesUploaded();
    }

    // Submit the prepared work
    pub(super) fn  Submit( &mut self, inputs: Arr< '_, f32>) -> Result< (), LabyrinthError>
    {
        self._Model.ValidateInputs( inputs)?;
        return Ok( self._Work.Submit( inputs)?);
    }

    // Poll for work completion
    pub(super) fn  Poll( &mut self) -> Result< bool, LabyrinthError>
    {
        return Ok( self._Work.Poll()?);
    }

    // Take output
    pub(super) fn  TakeOutput( &mut self) -> Result< Arr< '_, f32>, LabyrinthError>
    {
        let     output = self._Work.TakeOutput()?;
        ValidateFiniteF32( output, "cuda_output")?;
        return Ok( output);
    }

    // Execute the affine forward pass
    pub fn  Forward(
        &mut self, inputs: Arr< '_, f32>, mut outOutput: MutArr< '_, f32>,
        cancel: Option< &CancellationToken>,
    ) -> Result< AffineStepReport, LabyrinthError>
    {
        self._Model.OutputDesc().ValidateElements( outOutput.Len(), "output")?;
        if cancel.is_some_and( |token| token.IsCancelled())
        {
            return Ok( self.Report( AffineStopReason::Cancelled));
        }
        self.Submit( inputs)?;
        self._Work.Wait()?;
        if cancel.is_some_and( |token| token.IsCancelled())
        {
            self._Work.TakeOutput()?;
            return Ok( self.Report( AffineStopReason::Cancelled));
        }
        outOutput.CopyFrom( self.TakeOutput()?);
        return Ok( self.Report( AffineStopReason::Completed));
    }

    // Build the affine step report from the run's stopping reason and counters
    fn  Report( &self, stopReason: AffineStopReason) -> AffineStepReport
    {
        let     completed = u64::from( stopReason == AffineStopReason::Completed);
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
