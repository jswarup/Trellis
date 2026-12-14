// affine.rs --------------------------------------------------------------------------------------
use crate::flock::CpuOutputPartition;
use crate::heist::ScopedExecutor;
use crate::heist::token::CancellationToken;
use crate::labyrinth::error::{ LabyrinthError, LabyrinthErrorKind };
use crate::labyrinth::tensor::{ TensorDesc, ValidateFiniteF32 };
use crate::silo::{ Arr, Buff, USeg };

// Prepared affine/ReLU models, owned run state, and staged training-step publication.

//-------------------------------------------------------------------------------------------------

/// Passive configuration record for a row-major `f32` affine + ReLU layer.
#[derive( Clone, Copy, Debug, PartialEq)]
pub struct AffineConfig
{
    pub batch_size:    u32,
    pub in_dim:        u32,
    pub out_dim:       u32,
    pub learning_rate: f32,
}

/// Terminal status for a bounded Labyrinth step or forward pass.
#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub enum AffineStopReason
{
    Completed,
    Cancelled,
}

/// Bounded summary returned by a Labyrinth training or forward step.
#[derive( Clone, Debug, PartialEq)]
pub struct AffineStepReport
{
    pub revision:      u64,
    pub step:          u64,
    pub loss:          f32,
    pub output_count:  u32,
    pub stop_reason:   AffineStopReason,
    pub backend_label: &'static str,
    pub adapter_name:  String,
}

//-------------------------------------------------------------------------------------------------

/// Read-only prepared specification for an affine + ReLU model.
#[derive( Clone, Copy, Debug, PartialEq)]
pub struct PreparedAffineModel
{
    _Config:     AffineConfig,
    _InputDesc:  TensorDesc,
    _WeightDesc: TensorDesc,
    _BiasDesc:   TensorDesc,
    _OutputDesc: TensorDesc,
}

impl PreparedAffineModel
{
    // Prepare resources for the next rendering pass
    pub fn  Prepare( config: AffineConfig) -> Result< Self, LabyrinthError>
    {
        if !config.learning_rate.is_finite() || config.learning_rate < 0.0
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::NonFiniteValue,
                "Learning rate must be finite and non-negative",
            ));
        }
        let     inputDesc = TensorDesc::Matrix( config.batch_size, config.in_dim)?;
        let     weightDesc = TensorDesc::Matrix( config.out_dim, config.in_dim)?;
        let     biasDesc = TensorDesc::Vector( config.out_dim)?;
        let     outputDesc = TensorDesc::Matrix( config.batch_size, config.out_dim)?;
        return Ok( Self {
            _Config:     config,
            _InputDesc:  inputDesc,
            _WeightDesc: weightDesc,
            _BiasDesc:   biasDesc,
            _OutputDesc: outputDesc,
        });
    }

    #[inline]
    pub fn  Config( &self) -> &AffineConfig
    {
        return &self._Config;
    }

    #[inline]
    pub fn  InputDesc( &self) -> &TensorDesc
    {
        return &self._InputDesc;
    }

    #[inline]
    pub fn  WeightDesc( &self) -> &TensorDesc
    {
        return &self._WeightDesc;
    }

    #[inline]
    pub fn  BiasDesc( &self) -> &TensorDesc
    {
        return &self._BiasDesc;
    }

    #[inline]
    pub fn  TargetDesc( &self) -> &TensorDesc
    {
        return self.OutputDesc();
    }

    #[inline]
    pub fn  OutputDesc( &self) -> &TensorDesc
    {
        return &self._OutputDesc;
    }

    // Allocate run
    pub fn  AllocRun(
        &self, initialWeights: Arr< '_, f32>, initialBias: Arr< '_, f32>,
    ) -> Result< AffineRun, LabyrinthError>
    {
        self.ValidateParameters( initialWeights, initialBias)?;
        let     outLen = self._OutputDesc.ElementCount();
        let     zeros = |len| Buff::FromDispenser( len, |_| 0.0);

        return Ok( AffineRun {
            _Model:       *self,
            _Weights:     Buff::FromArr( initialWeights),
            _Bias:        Buff::FromArr( initialBias),
            _CandWeights: zeros( initialWeights.Len()),
            _CandBias:    zeros( initialBias.Len()),
            _PreAct:      zeros( outLen),
            _Output:      zeros( outLen),
            _GradPreAct:  zeros( outLen),
            _GradWeights: zeros( initialWeights.Len()),
            _GradBias:    zeros( initialBias.Len()),
            _Step:        0,
            _LastLoss:    0.0,
            _Staged:      None,
        });
    }

    // Validate inputs
    pub(super) fn  ValidateInputs( &self, inputs: Arr< '_, f32>) -> Result< (), LabyrinthError>
    {
        self.InputDesc().ValidateElements( inputs.Len(), "inputs")?;
        return ValidateFiniteF32( inputs, "inputs");
    }

    // Validate parameters
    pub(super) fn  ValidateParameters( &self, weights: Arr< '_, f32>, bias: Arr< '_, f32>) -> Result< (), LabyrinthError>
    {
        self.WeightDesc().ValidateElements( weights.Len(), "weights")?;
        self.BiasDesc().ValidateElements( bias.Len(), "bias")?;
        ValidateFiniteF32( weights, "weights")?;
        return ValidateFiniteF32( bias, "bias");
    }
}

//-------------------------------------------------------------------------------------------------

/// Exclusive owner of live weights, staged candidates, gradients, and training progress.
pub struct AffineRun
{
    _Model:       PreparedAffineModel,
    _Weights:     Buff< f32>,
    _Bias:        Buff< f32>,
    _CandWeights: Buff< f32>,
    _CandBias:    Buff< f32>,
    _PreAct:      Buff< f32>,
    _Output:      Buff< f32>,
    _GradPreAct:  Buff< f32>,
    _GradWeights: Buff< f32>,
    _GradBias:    Buff< f32>,
    _Step:        u64,
    _LastLoss:    f32,
    _Staged:      Option< StagedAffineStep>,
}

/// Holds one affine operation's candidate result until publication or discard.
struct StagedAffineStep
{
    _Loss:    f32,
    _Workers: u32,
}

impl AffineRun
{
    #[inline]
    pub fn  Model( &self) -> &PreparedAffineModel
    {
        return &self._Model;
    }

    #[inline]
    pub fn  Weights( &self) -> Arr< '_, f32>
    {
        return self._Weights.Arr();
    }

    #[inline]
    pub fn  Bias( &self) -> Arr< '_, f32>
    {
        return self._Bias.Arr();
    }

    /// Most recent pre-activation workspace, including work from unsuccessful attempts.
    #[inline]
    pub fn  PreAct( &self) -> Arr< '_, f32>
    {
        return self._PreAct.Arr();
    }

    /// Most recent output workspace.
    #[inline]
    pub fn  Output( &self) -> Arr< '_, f32>
    {
        return self._Output.Arr();
    }

    /// Most recent weight-gradient workspace.
    #[inline]
    pub fn  GradWeights( &self) -> Arr< '_, f32>
    {
        return self._GradWeights.Arr();
    }

    /// Most recent bias-gradient workspace.
    #[inline]
    pub fn  GradBias( &self) -> Arr< '_, f32>
    {
        return self._GradBias.Arr();
    }

    #[inline]
    pub fn  StepCount( &self) -> u64
    {
        return self._Step;
    }

    #[inline]
    pub fn  Revision( &self) -> u64
    {
        return self._Step;
    }

    #[inline]
    pub fn  LastLoss( &self) -> f32
    {
        return self._LastLoss;
    }

    // Forward CPU
    pub fn  ForwardCpu(
        &mut self, inputs: Arr< '_, f32>, workers: u32,
    ) -> Result< Arr< '_, f32>, LabyrinthError>
    {
        self._Model.ValidateInputs( inputs)?;
        self.EvaluateCpu( inputs, &ScopedExecutor::New( workers))?;
        return Ok( self._Output.Arr());
    }

    // Evaluate CPU
    fn  EvaluateCpu( &mut self, inputs: Arr< '_, f32>, executor: &ScopedExecutor) -> Result< (), LabyrinthError>
    {
        ComputeForward(
            &self._Model,
            inputs,
            self._Weights.Arr(),
            self._Bias.Arr(),
            &mut CpuOutputPartition::New( 0, self._PreAct.MutArr()),
            executor,
            core::convert::identity,
        );
        let     preAct = self._PreAct.Arr();
        ValidateFiniteF32( preAct, "pre_activation")?;
        CpuOutputPartition::New( 0, self._Output.MutArr()).ForEachScoped( executor, |idx, output| {
            *output = Relu( preAct[idx]);
        });
        return Ok(());
    }

    /// Stage one forward, backward, and candidate SGD update without modifying live weights.
    pub fn  StageStep(
        &mut self,
        inputs: Arr< '_, f32>,
        targets: Arr< '_, f32>,
        workers: u32,
        cancel: Option< &CancellationToken>,
    ) -> Result< AffineStopReason, LabyrinthError>
    {
        self._Staged = None;
        self._Model.ValidateInputs( inputs)?;
        self._Model.TargetDesc().ValidateElements( targets.Len(), "targets")?;
        ValidateFiniteF32( targets, "targets")?;

        if cancel.is_some_and( |token| token.IsCancelled())
        {
            return Ok( AffineStopReason::Cancelled);
        }

        let     executor = ScopedExecutor::New( workers);
        self.EvaluateCpu( inputs, &executor)?;
        let     loss = ComputeHalfMeanSquaredError( self._Output.Arr(), targets)?;

        if cancel.is_some_and( |token| token.IsCancelled())
        {
            return Ok( AffineStopReason::Cancelled);
        }

        BackwardPreActIntoPartition(
            self._PreAct.Arr(),
            self._Output.Arr(),
            targets,
            CpuOutputPartition::New( 0, self._GradPreAct.MutArr()),
            &executor,
        );
        BackwardWeightsIntoPartition(
            &self._Model,
            inputs,
            self._GradPreAct.Arr(),
            CpuOutputPartition::New( 0, self._GradWeights.MutArr()),
            &executor,
        );
        BackwardBiasIntoPartition(
            &self._Model,
            self._GradPreAct.Arr(),
            CpuOutputPartition::New( 0, self._GradBias.MutArr()),
            &executor,
        );

        ValidateFiniteF32( self._GradWeights.Arr(), "grad_weights")?;
        ValidateFiniteF32( self._GradBias.Arr(), "grad_bias")?;

        let     lr = self._Model.Config().learning_rate;
        StageSgdUpdate(
            self._Weights.Arr(),
            self._GradWeights.Arr(),
            lr,
            CpuOutputPartition::New( 0, self._CandWeights.MutArr()),
            &executor,
        );
        StageSgdUpdate(
            self._Bias.Arr(),
            self._GradBias.Arr(),
            lr,
            CpuOutputPartition::New( 0, self._CandBias.MutArr()),
            &executor,
        );

        ValidateFiniteF32( self._CandWeights.Arr(), "candidate_weights")?;
        ValidateFiniteF32( self._CandBias.Arr(), "candidate_bias")?;

        self._Staged = Some( StagedAffineStep { _Loss: loss, _Workers: workers });
        return Ok( AffineStopReason::Completed);
    }

    /// Publish staged candidate parameters if not cancelled; otherwise keep live state intact.
    pub fn  CommitStaged(
        &mut self, cancel: Option< &CancellationToken>,
    ) -> Result< AffineStepReport, LabyrinthError>
    {
        let     Some( staged) = self._Staged.take() else
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::BackendExecution,
                "No staged candidate state available to publish",
            ));
        };
        if cancel.is_some_and( |token| token.IsCancelled())
        {
            return Ok( self.BuildReport( AffineStopReason::Cancelled, staged._Workers));
        }

        core::mem::swap( &mut self._Weights, &mut self._CandWeights);
        core::mem::swap( &mut self._Bias, &mut self._CandBias);
        self._Step += 1;
        self._LastLoss = staged._Loss;
        return Ok( self.BuildReport( AffineStopReason::Completed, staged._Workers));
    }

    // Execute one bounded step
    pub fn  Step(
        &mut self,
        inputs: Arr< '_, f32>,
        targets: Arr< '_, f32>,
        workers: u32,
        cancel: Option< &CancellationToken>,
    ) -> Result< AffineStepReport, LabyrinthError>
    {
        let     stageStatus = self.StageStep( inputs, targets, workers, cancel)?;
        if stageStatus == AffineStopReason::Cancelled
        {
            return Ok( self.BuildReport( stageStatus, workers));
        }
        return self.CommitStaged( cancel);
    }

    // Build report
    fn  BuildReport( &self, stopReason: AffineStopReason, workers: u32) -> AffineStepReport
    {
        return AffineStepReport {
            revision:      self.Revision(),
            step:          self._Step,
            loss:          self._LastLoss,
            output_count:  self._Model.OutputDesc().ElementCount(),
            stop_reason:   stopReason,
            backend_label: "CPU",
            adapter_name:  format!( "CPU (workers={})", workers.max( 1)),
        };
    }
}

//-------------------------------------------------------------------------------------------------

/// Write `ReLU(W x + b)` into a disjoint `CpuOutputPartition`, preserving global offsets.
/// A numeric error leaves the written contents available as workspace only.
pub fn  ForwardIntoPartition(
    model: &PreparedAffineModel,
    inputs: Arr< '_, f32>,
    weights: Arr< '_, f32>,
    bias: Arr< '_, f32>,
    outputPartition: CpuOutputPartition< '_, f32>,
    workers: u32,
) -> Result< (), LabyrinthError>
{
    return ForwardChecked( model, inputs, weights, bias, outputPartition, workers, Relu);
}

/// Write pre-activation `W x + b` into a disjoint `CpuOutputPartition`, preserving global offsets.
/// A numeric error leaves the written contents available as workspace only.
pub fn  ForwardPreActIntoPartition(
    model: &PreparedAffineModel,
    inputs: Arr< '_, f32>,
    weights: Arr< '_, f32>,
    bias: Arr< '_, f32>,
    preActPartition: CpuOutputPartition< '_, f32>,
    workers: u32,
) -> Result< (), LabyrinthError>
{
    return ForwardChecked( model, inputs, weights, bias, preActPartition, workers, core::convert::identity);
}

//-------------------------------------------------------------------------------------------------

// Forward checked
fn  ForwardChecked(
    model: &PreparedAffineModel,
    inputs: Arr< '_, f32>,
    weights: Arr< '_, f32>,
    bias: Arr< '_, f32>,
    mut output: CpuOutputPartition< '_, f32>,
    workers: u32,
    transform: impl Fn( f32) -> f32 + Sync,
) -> Result< (), LabyrinthError>
{
    model.ValidateInputs( inputs)?;
    model.ValidateParameters( weights, bias)?;
    ValidatePartitionRange( &output, model.OutputDesc().ElementCount(), "output")?;
    ComputeForward( model, inputs, weights, bias, &mut output, &ScopedExecutor::New( workers), transform);
    return ValidateFiniteF32( output.IntoOutput().Arr(), "output");
}

//-------------------------------------------------------------------------------------------------

// Validate partition range
fn  ValidatePartitionRange(
    partition: &CpuOutputPartition< '_, f32>, expectedTotal: u32, label: &'static str,
) -> Result< (), LabyrinthError>
{
    let     end = partition.GlobalBase().checked_add( partition.Count()).ok_or_else( || {
        LabyrinthError::New(
            LabyrinthErrorKind::ByteSizeOverflow,
            format!( "{} partition range overflows u32", label),
        )
    })?;
    if end > expectedTotal
    {
        return Err( LabyrinthError::New(
            LabyrinthErrorKind::BufferTooSmall,
            format!(
                "{} partition range [{}..{}) exceeds expected element count {}",
                label,
                partition.GlobalBase(),
                end,
                expectedTotal
            ),
        ));
    }
    return Ok( ());
}

// Compute forward
fn  ComputeForward(
    model: &PreparedAffineModel,
    inputs: Arr< '_, f32>,
    weights: Arr< '_, f32>,
    bias: Arr< '_, f32>,
    output: &mut CpuOutputPartition< '_, f32>,
    executor: &ScopedExecutor,
    transform: impl Fn( f32) -> f32 + Sync,
)
{
    let     inDim  = model.Config().in_dim;
    let     outDim = model.Config().out_dim;
    output.ForEachScoped( executor, |index, value| {
        let     batchRow  = index / outDim;
        let     outputRow = index % outDim;
        let     xBase     = batchRow * inDim;
        let     wBase     = outputRow * inDim;
        let     mut sum   = bias[outputRow];
        USeg::FromLen( inDim).Traverse( |i| {
            sum += inputs[xBase + i] * weights[wBase + i];
        });
        *value = transform( sum);
    });
}

// Clamp negative inputs to zero
fn  Relu( value: f32) -> f32
{
    return if value.is_finite() { 0.0f32.max( value) } else { value };
}

// Compute half mean squared error
fn  ComputeHalfMeanSquaredError( output: Arr< '_, f32>, targets: Arr< '_, f32>) -> Result< f32, LabyrinthError>
{
    let     mut sumSq = 0.0f64;
    output.USeg().Traverse( |idx| {
        let     diff = f64::from( output[idx]) - f64::from( targets[idx]);
        sumSq += diff * diff;
    });
    let     loss = ( 0.5 * sumSq / f64::from( output.Len())) as f32;
    if !loss.is_finite()
    {
        return Err( LabyrinthError::New(
            LabyrinthErrorKind::NonFiniteValue,
            "Computed loss is non-finite",
        ));
    }
    return Ok( loss);
}

// Backward pre act into partition
fn  BackwardPreActIntoPartition(
    preAct: Arr< '_, f32>,
    output: Arr< '_, f32>,
    targets: Arr< '_, f32>,
    mut gradPrePartition: CpuOutputPartition< '_, f32>,
    executor: &ScopedExecutor,
)
{
    let     invCount = 1.0f32 / output.Len() as f32;
    gradPrePartition.ForEachScoped( executor, |globalIdx, gradVal| {
        if preAct[globalIdx] > 0.0f32
        {
            *gradVal = ( output[globalIdx] - targets[globalIdx]) * invCount;
        }
        else
        {
            *gradVal = 0.0f32;
        }
    });
}

// Backward weights into partition
fn  BackwardWeightsIntoPartition(
    model: &PreparedAffineModel,
    inputs: Arr< '_, f32>,
    gradPre: Arr< '_, f32>,
    mut gradWeightsPartition: CpuOutputPartition< '_, f32>,
    executor: &ScopedExecutor,
)
{
    let     batch = model.Config().batch_size;
    let     inDim = model.Config().in_dim;
    let     outDim = model.Config().out_dim;
    gradWeightsPartition.ForEachScoped( executor, |globalIdx, gradW| {
        let     o = globalIdx / inDim;
        let     i = globalIdx % inDim;
        let     mut sum = 0.0f32;
        USeg::FromLen( batch).Traverse( |b| {
            sum += gradPre[b * outDim + o] * inputs[b * inDim + i];
        });
        *gradW = sum;
    });
}

// Backward bias into partition
fn  BackwardBiasIntoPartition(
    model: &PreparedAffineModel,
    gradPre: Arr< '_, f32>,
    mut gradBiasPartition: CpuOutputPartition< '_, f32>,
    executor: &ScopedExecutor,
)
{
    let     batch = model.Config().batch_size;
    let     outDim = model.Config().out_dim;
    gradBiasPartition.ForEachScoped( executor, |o, gradB| {
        let     mut sum = 0.0f32;
        USeg::FromLen( batch).Traverse( |b| {
            sum += gradPre[b * outDim + o];
        });
        *gradB = sum;
    });
}

// Stage SGD update
fn  StageSgdUpdate(
    params: Arr< '_, f32>,
    grads: Arr< '_, f32>,
    learningRate: f32,
    mut candPartition: CpuOutputPartition< '_, f32>,
    executor: &ScopedExecutor,
)
{
    candPartition.ForEachScoped( executor, |globalIdx, candVal| {
        *candVal = params[globalIdx] - learningRate * grads[globalIdx];
    });
}

//-------------------------------------------------------------------------------------------------
