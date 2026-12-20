// _tests.rs --------------------------------------------------------------------------------------
use crate::flock::CpuOutputPartition;
use crate::fresco::{ CompileLimits, CompiledProgram, ExprRepos, TensorShape };
use crate::flux::FluxReadLimits;
use crate::heist::token::CancellationToken;
use crate::labyrinth::affine::{
    AffineConfig, AffineStopReason, ForwardIntoPartition, PreparedAffineModel,
};
use crate::labyrinth::checkpoint::{
    BuildTrainingCheckpointFile, DecodeTrainingCheckpoint, K_TRAINING_CHECKPOINT_SCHEMA,
    LoadModelArtifact, LoadTrainingCheckpoint, SaveModelArtifact, SaveTrainingCheckpoint,
};
use crate::labyrinth::corpus::{
    ByteCorpus, DecodeByteTokens, EncodeFramedDocument, K_BOS_TOKEN, K_BYTE_VOCAB_SIZE,
    K_EOS_TOKEN, K_IGNORE_TARGET,
};
use crate::labyrinth::cosim::{
    AffineCommand, AffineCommandId, AffineExecution, AffineOutcome, DeviceReply,
};
use crate::labyrinth::decoder::{
    DecoderConfig, DecoderStopReason, GenerationRequest, GenerationStopReason, PreparedDecoderModel,
};
use crate::labyrinth::error::LabyrinthErrorKind;
use crate::labyrinth::gpu::CudaAffineSession;
#[cfg(feature = "gpu-wgpu")]
use crate::labyrinth::gpu::{ K_AFFINE_RELU_WGSL, WgpuAffineSession };
use crate::labyrinth::tensor::TensorDesc;
use crate::silo::{ Arr, Buff, IArr, USeg };
use crate::swarm::cuda_engine::CudaOxideEngine;
#[cfg(feature = "gpu-wgpu")]
use crate::swarm::wgpu_engine::WgpuComputeEngine;
use crate::{ jeeves_assert, jeeves_assert_eq, jeeves_println, jeeves_test };
use std::time::Duration;

// Labyrinth component tests and fixtures for the registered Cove/Rust test harnesses.

//-------------------------------------------------------------------------------------------------

// Controller command
fn  ControllerCommand( attempt: u32) -> AffineCommand
{
    let     model = PreparedAffineModel::Prepare( AffineConfig {
        batch_size: 1, in_dim: 2, out_dim: 1, learning_rate: 0.1,
    }).unwrap();
    return AffineCommand::Prepare(
        AffineCommandId { run: 7, revision: 3, step: 0, attempt }, &model,
        Arr::from( &[2.0, 1.0]), Arr::from( &[1.0, -1.0]), Arr::from( &[0.0]),
    ).unwrap();
}

jeeves_test!( Labyrinth, AffineRubeReplayAndPublicationBudget, XplrExample, |ctx| {
    let     token = CancellationToken::New();
    let     budget = Duration::from_secs( 5);
    let     cpu = ControllerCommand( 11).Run( AffineExecution::Cpu, 0, budget, &token);
    let     replay = ControllerCommand( 11).Run( AffineExecution::RubeCpu, 5, budget, &token);
    let     (AffineOutcome::Completed( reference), AffineOutcome::Completed( output)) = (&cpu.outcome, &replay.outcome) else
    {
        panic!( "direct CPU and Rube replay must complete");
    };
    jeeves_assert_eq!( ctx, output[0], reference[0]);
    jeeves_assert_eq!( ctx, output[0], 1.0);
    jeeves_assert_eq!( ctx, replay.command, cpu.command);
    jeeves_assert_eq!( ctx, replay.accepted_commands, 1);
    jeeves_assert_eq!( ctx, replay.device_submissions, 0);
    jeeves_assert_eq!( ctx, replay.matched_completions, 1);
    jeeves_assert_eq!( ctx, replay.published_results, 1);
    jeeves_assert_eq!( ctx, replay.simulated_ticks, 5);
    jeeves_assert!( ctx, replay.waveform.contains( "result_transfer"));
    let     retraced = ControllerCommand( 11).Run( AffineExecution::RubeCpu, 5, budget, &token);
    jeeves_assert_eq!( ctx, replay.waveform.as_str(), retraced.waveform.as_str());

    let     stopped = ControllerCommand( 12).Run( AffineExecution::RubeCpu, 4, budget, &token);
    jeeves_assert!( ctx, matches!( stopped.outcome, AffineOutcome::BudgetReached));
    jeeves_assert_eq!( ctx, stopped.accepted_commands, 1);
    jeeves_assert_eq!( ctx, stopped.published_results, 0);
    token.Cancel();
    let     cancelled = ControllerCommand( 13).Run( AffineExecution::RubeCpu, 5, budget, &token);
    jeeves_assert!( ctx, matches!( cancelled.outcome, AffineOutcome::Cancelled));
    jeeves_assert_eq!( ctx, cancelled.accepted_commands, 0);
    return Ok( Box::new( crate::fenst::example::ExampleText::New(
        "Replay an affine command through Rube",
        "example://Labyrinth/AffineRubeReplayAndPublicationBudget", "vcd", replay.waveform,
    )));
});

jeeves_test!( Labyrinth, AffineRubeResetAndBackpressure, |ctx| {
    use crate::rube::{ CycleEvent, CycleInput, CycleRunner, IStagedWork, PollStatus };

    /// Controlled affine work slot for exercising cycle handoff and publication.
    #[derive( Default)]
    struct MockAffineSlot
    {
        _Available: bool,
        _Pending:   bool,
        _Ready:     bool,
        _Retired:   u32,
        _Published: u32,
    }
    impl IStagedWork for MockAffineSlot
    {
        type Error = &'static str;

        fn  CanSubmit( &self) -> bool { return self._Available && !self._Pending; }

        // Submit the prepared work
        fn  Submit( &mut self) -> Result< (), Self::Error>
        {
            self._Pending = true;
            return Ok(());
        }

        // Poll for work completion
        fn  Poll( &mut self) -> PollStatus< Self::Error>
        {
            return if self._Ready { PollStatus::CompletedOk } else { PollStatus::Pending };
        }

        // Request cancellation of pending work
        fn  CancelPending( &mut self) { self._Retired += 1; }

        // Publish the staged result
        fn  Publish( &mut self) -> Result< (), Self::Error>
        {
            self._Published += 1;
            self._Pending = false;
            self._Ready = false;
            return Ok(());
        }

        // Discard the staged result
        fn  Discard( &mut self)
        {
            self._Pending = false;
            self._Ready = false;
        }
    }

    let     mut runner = CycleRunner::WithBudget( MockAffineSlot::default(), || {}, 16, true);
    jeeves_assert!( ctx, runner.SetNextTag( 4));
    // Blocked by slot backpressure while CanSubmit is false.
    jeeves_assert_eq!( ctx, runner.Step( CycleInput { offer: true, ..CycleInput::default() }).unwrap(), CycleEvent::Idle);
    runner.WorkMut()._Available = true;
    jeeves_assert_eq!( ctx, runner.Step( CycleInput { offer: true, ..CycleInput::default() }).unwrap(), CycleEvent::Accepted);
    jeeves_assert_eq!( ctx, runner.ActiveTag(), 4);
    // Reset abandons active command 4 and allows new tag 5 after drain.
    jeeves_assert_eq!( ctx, runner.Reset().unwrap(), CycleEvent::Reset);
    runner.WorkMut()._Ready = true;
    jeeves_assert_eq!( ctx, runner.Step( CycleInput { completion_visible: true, ..CycleInput::default() }).unwrap(), CycleEvent::Drained);
    jeeves_assert_eq!( ctx, runner.Work()._Retired, 1);

    jeeves_assert_eq!( ctx, runner.Step( CycleInput { offer: true, ..CycleInput::default() }).unwrap(), CycleEvent::Accepted);
    jeeves_assert_eq!( ctx, runner.ActiveTag(), 5);
    runner.WorkMut()._Ready = true;
    // Completed work stays held on controller until result_ready triggers Publish.
    jeeves_assert_eq!( ctx, runner.Step( CycleInput { completion_visible: true, ..CycleInput::default() }).unwrap(), CycleEvent::Completed);
    jeeves_assert_eq!( ctx, runner.Work()._Published, 0);
    jeeves_assert_eq!( ctx, runner.Step( CycleInput::default()).unwrap(), CycleEvent::Waiting);
    jeeves_assert_eq!( ctx, runner.Work()._Published, 0);
    jeeves_assert_eq!( ctx, runner.Step( CycleInput { result_ready: true, ..CycleInput::default() }).unwrap(), CycleEvent::Published);
    jeeves_assert_eq!( ctx, runner.Work()._Published, 1);
});

jeeves_test!( Labyrinth, AffineHeistDrainsRejectedCompletion, |ctx| {
    let     token = CancellationToken::New();
    let     (drained, observed) = std::sync::mpsc::sync_channel( 1);
    let     report = ControllerCommand( 14).RunWith(
        AffineExecution::RubeCpu, 5, Duration::from_secs( 5), &token,
        move |command, _, cancel| {
            // The responder owns an admitted submission while cancellation requests a reset.
            cancel.Cancel();
            drained.send(()).unwrap();
            return DeviceReply::Inject( command, Ok( Buff::FromArr( Arr::from( &[1.0]))));
        },
    );
    jeeves_assert!( ctx, matches!( report.outcome, AffineOutcome::Cancelled));
    jeeves_assert_eq!( ctx, report.accepted_commands, 1);
    jeeves_assert_eq!( ctx, report.device_submissions, 1);
    jeeves_assert_eq!( ctx, report.published_results, 0);
    jeeves_assert!( ctx, observed.try_recv().is_ok());
});

jeeves_test!( Labyrinth, AffineRubeFailureTimeoutAndConcurrentJob, |ctx| {
    let     token = CancellationToken::New();
    let     failed = ControllerCommand( 15).RunWith(
        AffineExecution::RubeCpu, 5, Duration::from_secs( 5), &token,
        move |command, _, _| {
            return DeviceReply::Inject(
                command,
                Err( crate::labyrinth::error::LabyrinthError::New(
                    LabyrinthErrorKind::BackendExecution,
                    "injected device failure",
                )),
            );
        },
    );
    jeeves_assert!( ctx, matches!( failed.outcome, AffineOutcome::Failed( _)));
    jeeves_assert_eq!( ctx, failed.accepted_commands, 1);
    jeeves_assert_eq!( ctx, failed.device_submissions, 1);
    jeeves_assert_eq!( ctx, failed.matched_completions, 1);
    jeeves_assert_eq!( ctx, failed.published_results, 0);

    // Short wall budget expires while responder is busy, yet still joins/drains responder.
    let     (doneTx, doneRx) = std::sync::mpsc::sync_channel( 1);
    let     timedOut = ControllerCommand( 16).RunWith(
        AffineExecution::RubeCpu, 8, Duration::from_millis( 50), &token,
        move |command, _, _| {
            std::thread::sleep( Duration::from_millis( 120));
            let _ = doneTx.send( ());
            return DeviceReply::Inject( command, Ok( Buff::FromArr( Arr::from( &[1.0]))));
        },
    );
    jeeves_assert!( ctx, matches!( timedOut.outcome, AffineOutcome::BudgetReached));
    jeeves_assert_eq!( ctx, timedOut.published_results, 0);
    jeeves_assert!( ctx, doneRx.try_recv().is_ok());

    // Independent Heist job runs concurrently on an Atelier alongside an affine command.
    let     atelier = crate::heist::Atelier::New( 2);
    let     (sideTx, sideRx) = std::sync::mpsc::sync_channel( 1);
    atelier.MainMaestro().PostWithPlacement( crate::heist::ChorePlacement::Any, move |_| {
        let _ = sideTx.send( true);
    });
    let     mut concurrentOut = AffineOutcome::BudgetReached;
    std::thread::scope( |scope| {
        scope.spawn( || atelier.DoLaunch());
        let     res = ControllerCommand( 17).Run(
            AffineExecution::RubeCpu, 5, Duration::from_secs( 5), &token,
        );
        concurrentOut = res.outcome;
    });
    jeeves_assert_eq!( ctx, sideRx.try_recv(), Ok( true));
    jeeves_assert!( ctx, matches!( concurrentOut, AffineOutcome::Completed( _)));
});

jeeves_test!( Labyrinth, AffineHeistCudaAndRubeParity, |ctx| {
    if std::env::var( "TRELLIS_CUDA_TEST").as_deref() != Ok( "1")
    {
        return;
    }
    let     token = CancellationToken::New();
    let     budget = Duration::from_secs( 15);
    let     modes = [AffineExecution::HeistCuda, AffineExecution::RubeCuda];
    Arr::from( &modes).USeg().Traverse( |idx| {
        let     execution = modes[idx as usize];
        let     report = ControllerCommand( idx).Run( execution, 5, budget, &token);
        let     output = match report.outcome
        {
            AffineOutcome::Completed( output) => output,
            AffineOutcome::Failed( err) => panic!( "Heist CUDA affine job failed: {err}"),
            _ => panic!( "Heist CUDA affine job stopped before publication"),
        };
        jeeves_assert!( ctx, ApproxEq( output[0], 1.0, 1e-6, 1e-6));
        jeeves_assert_eq!( ctx, report.accepted_commands, 1);
        jeeves_assert_eq!( ctx, report.device_submissions, 1);
        jeeves_assert_eq!( ctx, report.matched_completions, 1);
        jeeves_assert_eq!( ctx, report.published_results, 1);
    });
    let     engine = CudaOxideEngine::New().unwrap();
    jeeves_println!( ctx, "Heist and Rube CUDA affine parity on '{}' (driver API {})",
        engine.DeviceName(), engine.DriverVersion().unwrap());
});

//-------------------------------------------------------------------------------------------------

// Approx eq
fn  ApproxEq( a: f32, b: f32, absTol: f32, relTol: f32) -> bool
{
    let     diff = ( a - b).abs();
    let     scale = a.abs().max( b.abs());
    return diff <= absTol + relTol * scale;
}

//-------------------------------------------------------------------------------------------------

jeeves_test!( Labyrinth, AffineStepWalkthrough, |ctx| {
    let     config = AffineConfig {
        batch_size:    1,
        in_dim:        2,
        out_dim:       1,
        learning_rate: 0.1,
    };
    let     model = PreparedAffineModel::Prepare( config).expect( "prepare affine model");
    let     mut run = model
        .AllocRun( Arr::from( &[1.0f32, -1.0f32]), Arr::from( &[0.0f32]))
        .expect( "allocate affine run");

    let     inputs = [2.0f32, 1.0f32];
    let     targets = [0.0f32];
    let     report1 = run
        .Step( Arr::from( &inputs), Arr::from( &targets), 1, None)
        .expect( "step 1");

    jeeves_assert_eq!( ctx, report1.stop_reason, AffineStopReason::Completed);
    jeeves_assert_eq!( ctx, report1.step, 1);
    jeeves_assert_eq!( ctx, report1.revision, 1);
    jeeves_assert!( ctx, ApproxEq( report1.loss, 0.5, 1e-6, 1e-6));
    jeeves_assert!( ctx, ApproxEq( run.GradWeights()[0], 2.0, 1e-6, 1e-6));
    jeeves_assert!( ctx, ApproxEq( run.GradWeights()[1], 1.0, 1e-6, 1e-6));
    jeeves_assert!( ctx, ApproxEq( run.GradBias()[0], 1.0, 1e-6, 1e-6));
    jeeves_assert!( ctx, ApproxEq( run.Weights()[0], 0.8, 1e-6, 1e-6));
    jeeves_assert!( ctx, ApproxEq( run.Weights()[1], -1.1, 1e-6, 1e-6));
    jeeves_assert!( ctx, ApproxEq( run.Bias()[0], -0.1, 1e-6, 1e-6));

    let     nextOutVal = run.ForwardCpu( Arr::from( &inputs), 1).expect( "forward after step 1")[0];
    jeeves_assert!( ctx, ApproxEq( nextOutVal, 0.4, 1e-6, 1e-6));

    let     report2 = run
        .Step( Arr::from( &inputs), Arr::from( &targets), 1, None)
        .expect( "step 2");
    jeeves_assert!( ctx, ApproxEq( report2.loss, 0.08, 1e-6, 1e-6));

    jeeves_println!(
        ctx,
        "Labyrinth affine walkthrough: step1 loss={:.4}, post-update out={:.4}, step2 loss={:.4}",
        report1.loss,
        nextOutVal,
        report2.loss
    );
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Labyrinth, FrescoScalarGradientAndFiniteDiffParity, |ctx| {
    // Compare Milestone 1 gradients against Fresco ReverseVjp on the active ReLU branch.
    let     mut repos = ExprRepos::New();
    let     lossExpr = repos
        .ParseExpr( "0.5 * (x0 * w0 + x1 * w1 + b - t)^2")
        .expect( "parse scalar loss");
    let     prog = CompiledProgram::Compile(
        &repos,
        Arr::from( &[lossExpr]),
        &CompileLimits::default(),
    )
    .expect( "compile Fresco program");

    let     mut ws = prog.AllocWorkspace();
    let     x0Id = repos.FindVar( "x0");
    let     x1Id = repos.FindVar( "x1");
    let     w0Id = repos.FindVar( "w0");
    let     w1Id = repos.FindVar( "w1");
    let     bId = repos.FindVar( "b");
    let     tId = repos.FindVar( "t");

    ws.SetInput( x0Id, 2.0).unwrap();
    ws.SetInput( x1Id, 1.0).unwrap();
    ws.SetInput( w0Id, 1.0).unwrap();
    ws.SetInput( w1Id, -1.0).unwrap();
    ws.SetInput( bId, 0.0).unwrap();
    ws.SetInput( tId, 0.0).unwrap();

    let     evalOut = ws.Evaluate( &prog).expect( "evaluate Fresco loss");
    let     frescoLoss = evalOut[0];
    let     mut vjp = Buff::FromDispenser( prog.VarCount(), |_| 0.0f64);
    let     mut vjpMut = vjp.MutArr();
    ws.ReverseVjp( &prog, Arr::from( &[1.0f64]), &mut vjpMut).expect( "reverse VJP");

    let     model = PreparedAffineModel::Prepare( AffineConfig {
        batch_size:    1,
        in_dim:        2,
        out_dim:       1,
        learning_rate: 0.1,
    })
    .unwrap();
    let     mut run = model
        .AllocRun( Arr::from( &[1.0f32, -1.0f32]), Arr::from( &[0.0f32]))
        .unwrap();
    let     report = run
        .Step( Arr::from( &[2.0f32, 1.0f32]), Arr::from( &[0.0f32]), 1, None)
        .unwrap();

    jeeves_assert!( ctx, ApproxEq( report.loss, frescoLoss as f32, 1e-6, 1e-6));
    jeeves_assert!( ctx, ApproxEq( run.GradWeights()[0], vjp[w0Id] as f32, 1e-6, 1e-6));
    jeeves_assert!( ctx, ApproxEq( run.GradWeights()[1], vjp[w1Id] as f32, 1e-6, 1e-6));
    jeeves_assert!( ctx, ApproxEq( run.GradBias()[0], vjp[bId] as f32, 1e-6, 1e-6));

    // Check central finite differences away from the ReLU corner on a 2x2x2 fixture
    // (one active output and one inactive output).
    let     fdModel = PreparedAffineModel::Prepare( AffineConfig {
        batch_size:    2,
        in_dim:        2,
        out_dim:       2,
        learning_rate: 0.05,
    })
    .unwrap();
    let     baseW = [0.6f32, -0.3f32, -1.2f32, -0.8f32];
    let     baseB = [0.25f32, -0.5f32];
    let     fdX = [1.5f32, 0.5f32, 2.0f32, -1.0f32];
    let     fdT = [0.2f32, 0.7f32, 1.1f32, 0.4f32];

    let     mut fdRun = fdModel
        .AllocRun( Arr::from( &baseW), Arr::from( &baseB))
        .unwrap();
    fdRun.StageStep( Arr::from( &fdX), Arr::from( &fdT), 2, None).unwrap();

    let     eps = 1e-3f32;
    USeg::FromLen( 4).Traverse( |wIdx| {
        let     mut wPlus = baseW;
        let     mut wMinus = baseW;
        wPlus[wIdx as usize] += eps;
        wMinus[wIdx as usize] -= eps;

        let     mut rPlus = fdModel.AllocRun( Arr::from( &wPlus), Arr::from( &baseB)).unwrap();
        let     mut rMinus = fdModel.AllocRun( Arr::from( &wMinus), Arr::from( &baseB)).unwrap();
        let     repPlus = rPlus.Step( Arr::from( &fdX), Arr::from( &fdT), 1, None).unwrap();
        let     repMinus = rMinus.Step( Arr::from( &fdX), Arr::from( &fdT), 1, None).unwrap();
        let     fdGrad = ( repPlus.loss - repMinus.loss) / ( 2.0 * eps);
        jeeves_assert!( ctx, ApproxEq( fdRun.GradWeights()[wIdx], fdGrad, 1e-3, 1e-3));
    });

    USeg::FromLen( 2).Traverse( |bIdx| {
        let     mut bPlus = baseB;
        let     mut bMinus = baseB;
        bPlus[bIdx as usize] += eps;
        bMinus[bIdx as usize] -= eps;

        let     mut rPlus = fdModel.AllocRun( Arr::from( &baseW), Arr::from( &bPlus)).unwrap();
        let     mut rMinus = fdModel.AllocRun( Arr::from( &baseW), Arr::from( &bMinus)).unwrap();
        let     repPlus = rPlus.Step( Arr::from( &fdX), Arr::from( &fdT), 1, None).unwrap();
        let     repMinus = rMinus.Step( Arr::from( &fdX), Arr::from( &fdT), 1, None).unwrap();
        let     fdGrad = ( repPlus.loss - repMinus.loss) / ( 2.0 * eps);
        jeeves_assert!( ctx, ApproxEq( fdRun.GradBias()[bIdx], fdGrad, 1e-3, 1e-3));
    });
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Labyrinth, RejectInvalidDimensionsOverflowAndNonFinite, |ctx| {
    let     mut shape = TensorShape::Matrix( 2, 3).unwrap();
    shape.SetDim( 0, 0);
    jeeves_assert_eq!( ctx, TensorDesc::FromShape( shape).unwrap_err().Kind(), LabyrinthErrorKind::InvalidDimension);
    shape.SetDim( 0, u32::MAX);
    jeeves_assert_eq!( ctx, TensorDesc::FromShape( shape).unwrap_err().Kind(), LabyrinthErrorKind::ShapeOverflow);

    let     zeroBatch = PreparedAffineModel::Prepare( AffineConfig {
        batch_size:    0,
        in_dim:        2,
        out_dim:       1,
        learning_rate: 0.1,
    });
    jeeves_assert_eq!( ctx, zeroBatch.unwrap_err().Kind(), LabyrinthErrorKind::InvalidDimension);

    let     negLr = PreparedAffineModel::Prepare( AffineConfig {
        batch_size:    1,
        in_dim:        2,
        out_dim:       1,
        learning_rate: -0.1,
    });
    jeeves_assert_eq!( ctx, negLr.unwrap_err().Kind(), LabyrinthErrorKind::NonFiniteValue);

    let     nanLr = PreparedAffineModel::Prepare( AffineConfig {
        batch_size:    1,
        in_dim:        2,
        out_dim:       1,
        learning_rate: f32::NAN,
    });
    jeeves_assert_eq!( ctx, nanLr.unwrap_err().Kind(), LabyrinthErrorKind::NonFiniteValue);

    // Elements fit in u32 (2^30), but elements * 4 overflows u32 bytes.
    let     byteOverflow = PreparedAffineModel::Prepare( AffineConfig {
        batch_size:    65_536,
        in_dim:        1,
        out_dim:       16_384,
        learning_rate: 0.1,
    });
    jeeves_assert_eq!( ctx, byteOverflow.unwrap_err().Kind(), LabyrinthErrorKind::ByteSizeOverflow);

    let     model = PreparedAffineModel::Prepare( AffineConfig {
        batch_size:    1,
        in_dim:        2,
        out_dim:       1,
        learning_rate: 1.0,
    })
    .unwrap();
    let     mut run = model
        .AllocRun( Arr::from( &[3.0e38f32, 1.0f32]), Arr::from( &[0.0f32]))
        .unwrap();

    // Nonfinite input rejected before altering weights.
    let     nanErr = run.Step( Arr::from( &[f32::NAN, 1.0]), Arr::from( &[0.0]), 1, None);
    jeeves_assert_eq!( ctx, nanErr.unwrap_err().Kind(), LabyrinthErrorKind::NonFiniteValue);
    jeeves_assert_eq!( ctx, run.StepCount(), 0);
    jeeves_assert_eq!( ctx, run.Weights()[0], 3.0e38f32);

    // Negative pre-activation overflow must be rejected before ReLU can hide it.
    let     overflowErr = run.Step( Arr::from( &[-2.0f32, 0.0]), Arr::from( &[0.0]), 1, None);
    jeeves_assert_eq!( ctx, overflowErr.unwrap_err().Kind(), LabyrinthErrorKind::NonFiniteValue);
    jeeves_assert_eq!( ctx, run.StepCount(), 0);
    jeeves_assert_eq!( ctx, run.Revision(), 0);
    jeeves_assert_eq!( ctx, run.Weights()[0], 3.0e38f32);
    jeeves_assert_eq!( ctx, run.Weights()[1], 1.0f32);

    // The loss and gradient are finite here. Only the candidate update overflows.
    let     updateModel = PreparedAffineModel::Prepare( AffineConfig { learning_rate: f32::MAX, ..*model.Config() }).unwrap();
    let     mut updateRun = updateModel.AllocRun( Arr::from( &[2.0, 1.0]), Arr::from( &[0.0])).unwrap();
    let     updateErr = updateRun.Step( Arr::from( &[1.0, 0.0]), Arr::from( &[0.0]), 1, None).unwrap_err();
    jeeves_assert_eq!( ctx, updateErr.Kind(), LabyrinthErrorKind::NonFiniteValue);
    jeeves_assert!( ctx, updateErr.Message().contains( "candidate_weights"));
    jeeves_assert_eq!( ctx, updateRun.StepCount(), 0);
    jeeves_assert_eq!( ctx, updateRun.Weights()[0], 2.0);
    jeeves_assert_eq!( ctx, updateRun.Bias()[0], 0.0);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Labyrinth, DisjointPartitionGuardsAndUnevenWorkers, |ctx| {
    let     model = PreparedAffineModel::Prepare( AffineConfig {
        batch_size:    1,
        in_dim:        3,
        out_dim:       7,
        learning_rate: 0.1,
    })
    .unwrap();

    let     inputs = [1.0f32, -2.0f32, 0.5f32];
    let     weights = [
        1.0f32, 0.0f32, 0.0f32,
        0.0f32, 1.0f32, 0.0f32,
        0.0f32, 0.0f32, 1.0f32,
        1.0f32, 1.0f32, 1.0f32,
        -1.0f32, -1.0f32, 2.0f32,
        2.0f32, -0.5f32, 4.0f32,
        0.5f32, 0.5f32, -1.0f32,
    ];
    let     bias = [0.5f32, 0.0f32, 1.0f32, -0.5f32, 0.0f32, 0.0f32, 2.0f32];

    let     mut refRun = model.AllocRun( Arr::from( &weights), Arr::from( &bias)).unwrap();
    let     refOut = refRun.ForwardCpu( Arr::from( &inputs), 1).unwrap();

    // Carve out a 7-element active view surrounded by 2-element guard sentinels on each side.
    let     guardVal = -999.0f32;
    let     mut padded = Buff::FromDispenser( 11, |_| guardVal);
    {
        let     ( _leftGuard, rest) = padded.MutArr().SplitAt( 2);
        let     ( active, _rightGuard) = rest.SplitAt( 7);
        let     partition = CpuOutputPartition::New( 0, active);
        // 3 workers on 7 elements => uneven split (3, 2, 2).
        ForwardIntoPartition(
            &model,
            Arr::from( &inputs),
            Arr::from( &weights),
            Arr::from( &bias),
            partition,
            3,
        )
        .expect( "uneven scoped partition forward");
    }

    jeeves_assert_eq!( ctx, padded[0], guardVal);
    jeeves_assert_eq!( ctx, padded[1], guardVal);
    jeeves_assert_eq!( ctx, padded[9], guardVal);
    jeeves_assert_eq!( ctx, padded[10], guardVal);
    USeg::FromLen( 7).Traverse( |i| {
        jeeves_assert!( ctx, ApproxEq( padded[2 + i], refOut[i], 1e-6, 1e-6));
    });

    // Reject insufficient or out-of-range partition before writing.
    let     mut shortBuf = Buff::FromDispenser( 4, |_| guardVal);
    let     badPart = CpuOutputPartition::New( 5, shortBuf.MutArr());
    let     rangeErr = ForwardIntoPartition(
        &model,
        Arr::from( &inputs),
        Arr::from( &weights),
        Arr::from( &bias),
        badPart,
        2,
    );
    jeeves_assert_eq!( ctx, rangeErr.unwrap_err().Kind(), LabyrinthErrorKind::BufferTooSmall);
    USeg::FromLen( 4).Traverse( |i| {
        jeeves_assert_eq!( ctx, shortBuf[i], guardVal);
    });
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Labyrinth, CancelBeforePublicationAndRetry, |ctx| {
    let     model = PreparedAffineModel::Prepare( AffineConfig {
        batch_size:    1,
        in_dim:        2,
        out_dim:       1,
        learning_rate: 0.1,
    })
    .unwrap();
    let     mut run = model
        .AllocRun( Arr::from( &[1.0f32, -1.0f32]), Arr::from( &[0.0f32]))
        .unwrap();
    let     inputs = [2.0f32, 1.0f32];
    let     targets = [0.0f32];

    let     token = CancellationToken::New();
    let     stageStatus = run
        .StageStep( Arr::from( &inputs), Arr::from( &targets), 2, Some( &token))
        .unwrap();
    jeeves_assert_eq!( ctx, stageStatus, AffineStopReason::Completed);

    // Cancel after staging but before publication: accepted state must remain intact.
    token.Cancel();
    let     cancelReport = run.CommitStaged( Some( &token)).unwrap();
    jeeves_assert_eq!( ctx, cancelReport.stop_reason, AffineStopReason::Cancelled);
    jeeves_assert_eq!( ctx, cancelReport.step, 0);
    jeeves_assert_eq!( ctx, cancelReport.revision, 0);
    jeeves_assert_eq!( ctx, run.StepCount(), 0);
    jeeves_assert_eq!( ctx, run.Revision(), 0);
    jeeves_assert_eq!( ctx, run.Weights()[0], 1.0f32);
    jeeves_assert_eq!( ctx, run.Weights()[1], -1.0f32);
    jeeves_assert_eq!( ctx, run.Bias()[0], 0.0f32);

    // Retry from the exact same accepted state with a fresh token.
    let     retryToken = CancellationToken::New();
    let     retryReport = run
        .Step( Arr::from( &inputs), Arr::from( &targets), 2, Some( &retryToken))
        .unwrap();
    jeeves_assert_eq!( ctx, retryReport.stop_reason, AffineStopReason::Completed);
    jeeves_assert_eq!( ctx, retryReport.step, 1);
    jeeves_assert_eq!( ctx, retryReport.revision, 1);
    jeeves_assert_eq!( ctx, retryReport.adapter_name.as_str(), "CPU (workers=2)");
    jeeves_assert!( ctx, ApproxEq( retryReport.loss, 0.5, 1e-6, 1e-6));
    jeeves_assert!( ctx, ApproxEq( run.Weights()[0], 0.8, 1e-6, 1e-6));
    jeeves_assert!( ctx, ApproxEq( run.Weights()[1], -1.1, 1e-6, 1e-6));
    jeeves_assert!( ctx, ApproxEq( run.Bias()[0], -0.1, 1e-6, 1e-6));
});

//-------------------------------------------------------------------------------------------------

#[cfg(feature = "gpu-wgpu")]
jeeves_test!( Labyrinth, AffineWgslValidationAndGpuParity, |ctx| {
    let     module = wgpu::naga::front::wgsl::parse_str( K_AFFINE_RELU_WGSL)
        .unwrap_or_else( |err| panic!( "{}", err.emit_to_string( K_AFFINE_RELU_WGSL)));
    let     valid = wgpu::naga::valid::Validator::new(
        wgpu::naga::valid::ValidationFlags::all(),
        wgpu::naga::valid::Capabilities::all(),
    )
    .validate( &module);
    jeeves_assert!( ctx, valid.is_ok());

    if std::env::var( "TRELLIS_GPU_TEST").as_deref() != Ok( "1")
    {
        jeeves_println!(
            ctx,
            "Labyrinth GPU parity skipped; set TRELLIS_GPU_TEST=1 to exercise an adapter."
        );
        return;
    }

    let     engine = WgpuComputeEngine::New().expect( "WGPU adapter required when TRELLIS_GPU_TEST=1");
    let     model = PreparedAffineModel::Prepare( AffineConfig {
        batch_size:    2,
        in_dim:        3,
        out_dim:       4,
        learning_rate: 0.1,
    })
    .unwrap();
    let     inputs = [
        2.0f32, 1.0f32, -0.5f32,
        -1.0f32, 0.5f32, 3.0f32,
    ];
    let     weights = [
        1.0f32, -1.0f32, 0.5f32,
        -2.0f32, 1.0f32, 0.0f32,
        0.25f32, 0.75f32, -1.5f32,
        0.0f32, -1.0f32, 2.0f32,
    ];
    let     bias = [0.0f32, 0.5f32, -0.25f32, 1.0f32];

    let     mut cpuRun = model.AllocRun( Arr::from( &weights), Arr::from( &bias)).unwrap();
    let     cpuOut = cpuRun.ForwardCpu( Arr::from( &inputs), 2).unwrap();

    let     wrongWeights = WgpuAffineSession::Prepare( &engine, &model, Arr::from( &[0.0]), Arr::from( &bias));
    jeeves_assert_eq!( ctx, wrongWeights.err().unwrap().Kind(), LabyrinthErrorKind::ElementCountMismatch);

    let     mut session = WgpuAffineSession::Prepare(
        &engine,
        &model,
        Arr::from( &weights),
        Arr::from( &bias),
    )
    .expect( "prepare GPU affine session");
    let     mut gpuOut = Buff::FromDispenser( 8, |_| 0.0f32);
    let     gpuReport = session
        .Forward( Arr::from( &inputs), gpuOut.MutArr(), None)
        .expect( "GPU affine forward");

    jeeves_assert_eq!( ctx, gpuReport.stop_reason, AffineStopReason::Completed);
    jeeves_assert!( ctx, !gpuReport.adapter_name.is_empty());
    USeg::FromLen( 8).Traverse( |i| {
        jeeves_assert!( ctx, ApproxEq( gpuOut[i], cpuOut[i], 1e-5, 1e-5));
    });

    let     overflow = [f32::MAX, 0.0, 0.0, 0.0, 0.0, 0.0];
    let     firstOutput = gpuOut[0];
    let     gpuError = session.Forward( Arr::from( &overflow), gpuOut.MutArr(), None).unwrap_err();
    jeeves_assert_eq!( ctx, gpuError.Kind(), LabyrinthErrorKind::NonFiniteValue);
    jeeves_assert_eq!( ctx, gpuOut[0], firstOutput);

    let     zeros = [0.0; 6];
    session.Forward( Arr::from( &zeros), gpuOut.MutArr(), None).unwrap();
    gpuOut.USeg().Traverse( |i| {
        jeeves_assert!( ctx, ApproxEq( gpuOut[i], bias[( i % 4) as usize].max( 0.0), 1e-5, 1e-5));
    });

    let     cancel = CancellationToken::New();
    cancel.Cancel();
    let     cancelled = session.Forward( Arr::from( &inputs), gpuOut.MutArr(), Some( &cancel)).unwrap();
    jeeves_assert_eq!( ctx, cancelled.stop_reason, AffineStopReason::Cancelled);
    gpuOut.USeg().Traverse( |i| {
        jeeves_assert_eq!( ctx, gpuOut[i], bias[( i % 4) as usize].max( 0.0));
    });

    jeeves_println!(
        ctx,
        "Labyrinth GPU parity passed on adapter '{}'",
        gpuReport.adapter_name
    );
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Labyrinth, AffineCudaOxideParity, |ctx| {
    if std::env::var( "TRELLIS_CUDA_TEST").as_deref() != Ok( "1")
    {
        jeeves_println!(
            ctx,
            "Labyrinth CudaOxide parity skipped; set TRELLIS_CUDA_TEST=1 to exercise an NVIDIA adapter."
        );
        return;
    }

    let     engine = CudaOxideEngine::New().expect( "CUDA adapter required when TRELLIS_CUDA_TEST=1");
    let     model = PreparedAffineModel::Prepare( AffineConfig {
        batch_size:    2,
        in_dim:        3,
        out_dim:       4,
        learning_rate: 0.1,
    })
    .unwrap();
    let     inputs = [
        2.0f32, 1.0f32, -0.5f32,
        -1.0f32, 0.5f32, 3.0f32,
    ];
    let     weights = [
        1.0f32, -1.0f32, 0.5f32,
        -2.0f32, 1.0f32, 0.0f32,
        0.25f32, 0.75f32, -1.5f32,
        0.0f32, -1.0f32, 2.0f32,
    ];
    let     bias = [0.0f32, 0.5f32, -0.25f32, 1.0f32];

    let     mut cpuRun = model.AllocRun( Arr::from( &weights), Arr::from( &bias)).unwrap();
    let     cpuOut = cpuRun.ForwardCpu( Arr::from( &inputs), 2).unwrap();

    let     wrongWeights = CudaAffineSession::Prepare( &engine, &model, Arr::from( &[0.0]), Arr::from( &bias));
    jeeves_assert_eq!( ctx, wrongWeights.err().unwrap().Kind(), LabyrinthErrorKind::ElementCountMismatch);

    let     mut session = CudaAffineSession::Prepare(
        &engine,
        &model,
        Arr::from( &weights),
        Arr::from( &bias),
    )
    .expect( "prepare CudaOxide affine session");
    let     mut cudaOut = Buff::FromDispenser( 8, |_| 0.0f32);
    let     cudaReport = session
        .Forward( Arr::from( &inputs), cudaOut.MutArr(), None)
        .expect( "CudaOxide affine forward");

    jeeves_assert_eq!( ctx, cudaReport.stop_reason, AffineStopReason::Completed);
    jeeves_assert_eq!( ctx, cudaReport.backend_label, "CudaOxide");
    jeeves_assert!( ctx, !cudaReport.adapter_name.is_empty());
    USeg::FromLen( 8).Traverse( |i| {
        jeeves_assert!( ctx, ApproxEq( cudaOut[i], cpuOut[i], 1e-5, 1e-5));
    });

    let     overflow = [f32::MAX, 0.0, 0.0, 0.0, 0.0, 0.0];
    let     firstOutput = cudaOut[0];
    let     cudaError = session.Forward( Arr::from( &overflow), cudaOut.MutArr(), None).unwrap_err();
    jeeves_assert_eq!( ctx, cudaError.Kind(), LabyrinthErrorKind::NonFiniteValue);
    jeeves_assert_eq!( ctx, cudaOut[0], firstOutput);

    let     zeros = [0.0; 6];
    session.Forward( Arr::from( &zeros), cudaOut.MutArr(), None).unwrap();
    cudaOut.USeg().Traverse( |i| {
        jeeves_assert!( ctx, ApproxEq( cudaOut[i], bias[( i % 4) as usize].max( 0.0), 1e-5, 1e-5));
    });

    let     cancel = CancellationToken::New();
    cancel.Cancel();
    let     cancelled = session.Forward( Arr::from( &inputs), cudaOut.MutArr(), Some( &cancel)).unwrap();
    jeeves_assert_eq!( ctx, cancelled.stop_reason, AffineStopReason::Cancelled);
    cudaOut.USeg().Traverse( |i| {
        jeeves_assert_eq!( ctx, cudaOut[i], bias[( i % 4) as usize].max( 0.0));
    });

    jeeves_println!(
        ctx,
        "Labyrinth CudaOxide parity passed on adapter '{}'",
        cudaReport.adapter_name
    );
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Labyrinth, DecoderCorpusWindowsStayInDocument, |ctx| {
    let     shortTrain = [Arr::from( b"short" as &[u8])];
    let     shortVal = [Arr::from( b"tiny" as &[u8])];
    let     shortErr = ByteCorpus::FromDocuments( Arr::from( &shortTrain), Arr::from( &shortVal), 32);
    jeeves_assert_eq!( ctx, shortErr.err().unwrap().Kind(), LabyrinthErrorKind::InvalidDimension);

    let     corpus = ByteCorpus::DefaultFixture( 32).expect( "default byte corpus");
    jeeves_assert!( ctx, corpus.TrainDocCount() >= 8);
    jeeves_assert!( ctx, corpus.ValDocCount() >= 2);
    jeeves_assert!( ctx, corpus.TrainWindowCount() > 0);
    jeeves_assert!( ctx, corpus.ValWindowCount() > 0);

    let     mut winIn = Buff::FromDispenser( 32, |_| 0u32);
    let     mut winTgt = Buff::FromDispenser( 32, |_| 0u32);
    corpus.ReadWindow( false, 0, winIn.MutArr(), winTgt.MutArr()).unwrap();
    jeeves_assert_eq!( ctx, winIn[0], K_BOS_TOKEN);
    USeg::FromLen( 31).Traverse( |pos| {
        jeeves_assert_eq!( ctx, winTgt[pos], winIn[pos + 1]);
    });

    let     framed = EncodeFramedDocument( Arr::from( b"abc" as &[u8]));
    jeeves_assert_eq!( ctx, framed.Len(), 5);
    jeeves_assert_eq!( ctx, framed[0], K_BOS_TOKEN);
    jeeves_assert_eq!( ctx, framed[4], K_EOS_TOKEN);
    let     decoded = DecodeByteTokens( framed.Arr()).unwrap();
    jeeves_assert_eq!( ctx, <&[u8]>::from( decoded.Arr()), b"abc" as &[u8]);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Labyrinth, DecoderCausalMaskAndFiniteDiffGradients, |ctx| {
    let     badHeads = PreparedDecoderModel::Prepare( DecoderConfig {
        vocab_size:     16,
        context_len:    4,
        model_width:    5,
        num_heads:      2,
        num_layers:     1,
        ffn_width:      8,
        batch_size:     1,
        learning_rate:  0.1,
        layer_norm_eps: 1e-5,
    });
    jeeves_assert_eq!( ctx, badHeads.unwrap_err().Kind(), LabyrinthErrorKind::InvalidDimension);

    let     cfg = DecoderConfig {
        vocab_size:     6,
        context_len:    4,
        model_width:    4,
        num_heads:      2,
        num_layers:     1,
        ffn_width:      8,
        batch_size:     2,
        learning_rate:  0.05,
        layer_norm_eps: 1e-5,
    };
    let     model = PreparedDecoderModel::Prepare( cfg).expect( "prepare tiny decoder");
    let     mut run = model.AllocInit( 42).expect( "init tiny decoder");

    let     seqA = [0u32, 1, 2, 3];
    let     seqB = [0u32, 1, 5, 4];
    let     logitsA = Buff::FromArr( run.ForwardLogits( Arr::from( &seqA), 1, 4).unwrap());
    let     logitsB = Buff::FromArr( run.ForwardLogits( Arr::from( &seqB), 1, 4).unwrap());

    // Mutating token index 2 must leave logits for positions 0 and 1 identical.
    USeg::FromLen( 2 * cfg.vocab_size).Traverse( |i| {
        jeeves_assert_eq!( ctx, logitsA[i], logitsB[i]);
    });
    let     mut changedFuture = false;
    USeg::FromLen( cfg.vocab_size).Traverse( |v| {
        if logitsA[2 * cfg.vocab_size + v] != logitsB[2 * cfg.vocab_size + v]
        {
            changedFuture = true;
        }
    });
    jeeves_assert!( ctx, changedFuture);

    // Central finite difference check across representative indices in every parameter tensor.
    let     batchIn = [0u32, 1, 2, 3, 4, 2, 1, 5];
    let     batchTgt = [1u32, 2, 3, 4, 2, 1, 5, K_IGNORE_TARGET];
    run.StageStep( Arr::from( &batchIn), Arr::from( &batchTgt), 1, None).unwrap();

    let     baseParams = Buff::FromArr( run.Params());
    let     analyticGrad = Buff::FromArr( run.Grad());
    let     eps = 5e-4f32;
    let     regions = model.ParamRegions();

    USeg::FromLen( regions.Len()).Traverse( |rIdx| {
        let     region = &regions[rIdx];
        let     sampleIdx = if region.name == "tok_emb" || region.name == "vocab.w"
        {
            region.offset + 2 * cfg.model_width + 1
        }
        else
        {
            region.offset + ( region.len / 2)
        };

        let     mut pPlus = Buff::FromArr( baseParams.Arr());
        let     mut pMinus = Buff::FromArr( baseParams.Arr());
        pPlus[sampleIdx] += eps;
        pMinus[sampleIdx] -= eps;

        let     mut rPlus = model.AllocWithParams( pPlus.Arr(), 0, 0, 0, 1).unwrap();
        let     mut rMinus = model.AllocWithParams( pMinus.Arr(), 0, 0, 0, 1).unwrap();
        let     ( lPlus, validPlus) = rPlus.EvaluateLoss( Arr::from( &batchIn), Arr::from( &batchTgt), 2, 4).unwrap();
        let     ( lMinus, validMinus) = rMinus.EvaluateLoss( Arr::from( &batchIn), Arr::from( &batchTgt), 2, 4).unwrap();
        jeeves_assert_eq!( ctx, validPlus, 7);
        jeeves_assert_eq!( ctx, validMinus, 7);

        let     fd = ( lPlus - lMinus) / ( 2.0 * eps);
        jeeves_assert!( ctx, ApproxEq( analyticGrad[sampleIdx], fd, 5e-3, 5e-2));
    });

    // Cancellation before commit leaves live parameters and step count untouched.
    let     cancel = CancellationToken::New();
    cancel.Cancel();
    let     cancelRep = run.CommitStaged( Some( &cancel)).unwrap();
    jeeves_assert_eq!( ctx, cancelRep.stop_reason, DecoderStopReason::Cancelled);
    jeeves_assert_eq!( ctx, run.StepCount(), 0);
    jeeves_assert_eq!( ctx, <&[f32]>::from( run.Params()), <&[f32]>::from( baseParams.Arr()));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Labyrinth, DecoderNumericAndAllocationBoundaries, |ctx| {
    let     mut gradient = [0.0; 2];
    let     (loss, _) = crate::labyrinth::decoder::CrossEntropyLossAndGrad(
        Arr::from( &[1e20, 1e20]), Arr::from( &[0]), (&mut gradient).into(), 1, 2,
    ).unwrap();
    jeeves_assert!( ctx, ApproxEq( loss, 2.0f32.ln(), 1e-6, 1e-6));
    jeeves_assert_eq!( ctx, gradient, [-0.5, 0.5]);
    jeeves_assert!( ctx, DecodeByteTokens( Arr::from( &[65, u32::MAX, 66])).is_err());

    let     config = DecoderConfig {
        context_len: 2, model_width: 2, num_heads: 1, ffn_width: 2, ..DecoderConfig::FixtureDefault( 1, 0.1)
    };
    let     overBudget = DecoderConfig { context_len: 16_384, model_width: 1, ..config };
    let     tooLarge = PreparedDecoderModel::Prepare( overBudget).err().unwrap();
    jeeves_assert!( ctx, tooLarge.Message().contains( "working storage"));
    let     tooManyLayers = PreparedDecoderModel::Prepare( DecoderConfig { num_layers: u32::MAX, ..config });
    jeeves_assert_eq!( ctx, tooManyLayers.err().unwrap().Kind(), LabyrinthErrorKind::ShapeOverflow);

    let     model = PreparedDecoderModel::Prepare( config).unwrap();
    let     initial = model.AllocInit( 42).unwrap();
    let     exhausted = model.AllocWithParams( initial.Params(), 0, u64::MAX, 0, 42).unwrap();
    let     checkpoint = crate::labyrinth::checkpoint::EncodeTrainingCheckpoint( &exhausted, "fixture").unwrap();
    let     mut restored = DecodeTrainingCheckpoint( checkpoint.Arr(), Some( "fixture"), FluxReadLimits::default()).unwrap();
    let     update = restored.StepBatch( Arr::from( &[65, 66]), Arr::from( &[66, 67]), 1, None).unwrap_err();
    jeeves_assert_eq!( ctx, update.Kind(), LabyrinthErrorKind::ShapeOverflow);
    jeeves_assert_eq!( ctx, restored.Revision(), u64::MAX);
    jeeves_assert_eq!( ctx, restored.StepCount(), 0);
    jeeves_assert_eq!( ctx, restored.Cursor(), 0);
    jeeves_assert_eq!( ctx, <&[f32]>::from( restored.Params()), <&[f32]>::from( initial.Params()));
});

jeeves_test!( Labyrinth, DecoderTrainsBelowUniformAndCheckpointsReplay, XplrExample, |ctx| {
    let     corpus = ByteCorpus::DefaultFixture( 32).expect( "fixture corpus");
    let     config = DecoderConfig::FixtureDefault( 4, 0.25);
    let     model = PreparedDecoderModel::Prepare( config).expect( "prepare fixture decoder");

    let     uniformLoss = ( K_BYTE_VOCAB_SIZE as f32).ln();
    let     mut fullRun = model.AllocInit( 1337).expect( "init full run");
    let     initialValLoss = fullRun.EvaluateCorpus( &corpus, true).unwrap();
    jeeves_assert!( ctx, initialValLoss.is_finite());

    let     halfReport = fullRun.TrainCorpus( &corpus, 60, None).unwrap();
    jeeves_assert_eq!( ctx, halfReport.stop_reason, DecoderStopReason::BudgetReached);
    jeeves_assert_eq!( ctx, fullRun.StepCount(), 60);

    // Save both model artifact and training checkpoint at step 60.
    let     tempDir = std::env::temp_dir();
    let     nonce = std::process::id();
    let     modelPath = tempDir.join( format!( "labyrinth_m2_model_{}.flx", nonce));
    let     ckptPath = tempDir.join( format!( "labyrinth_m2_ckpt_{}.flx", nonce));
    SaveModelArtifact( &fullRun, &modelPath).expect( "save Flux model artifact");
    SaveTrainingCheckpoint( &fullRun, "byte_fixture_v1", &ckptPath).expect( "save Flux checkpoint");

    // Verify model artifact load (from both artifact and checkpoint) matches logits.
    let     mut loadedModel = LoadModelArtifact( &modelPath).expect( "load model artifact");
    let     mut loadedWeightsFromCkpt = LoadModelArtifact( &ckptPath).expect( "load weights from checkpoint");
    let     probe = [crate::labyrinth::corpus::K_BOS_TOKEN, b't' as u32, b'r' as u32, b'e' as u32];
    let     logitsA = Buff::FromArr( fullRun.ForwardLogits( Arr::from( &probe), 1, 4).unwrap());
    let     logitsB = Buff::FromArr( loadedModel.ForwardLogits( Arr::from( &probe), 1, 4).unwrap());
    let     logitsC = Buff::FromArr( loadedWeightsFromCkpt.ForwardLogits( Arr::from( &probe), 1, 4).unwrap());
    jeeves_assert_eq!( ctx, <&[f32]>::from( logitsA.Arr()), <&[f32]>::from( logitsB.Arr()));
    jeeves_assert_eq!( ctx, <&[f32]>::from( logitsA.Arr()), <&[f32]>::from( logitsC.Arr()));

    let     mut live = fullRun.AllocInference( 16).unwrap();
    let     mut saved = crate::labyrinth::LoadDecoderInference( &modelPath, 16).unwrap();
    let     mut checkpoint = crate::labyrinth::LoadDecoderInference( &ckptPath, 16).unwrap();
    let     request = GenerationRequest { request_id: 60, max_new_tokens: 8, context_limit: 16 };
    live.Prefill( Arr::from( &probe), None).unwrap();
    saved.Prefill( Arr::from( &probe), None).unwrap();
    checkpoint.Prefill( Arr::from( &probe), None).unwrap();
    let     generated = live.Generate( request, None).unwrap();
    let     savedReport = saved.Generate( request, None).unwrap();
    let     checkpointReport = checkpoint.Generate( request, None).unwrap();
    jeeves_assert_eq!( ctx, generated.revision, 60);
    jeeves_assert_eq!( ctx, savedReport.revision, generated.revision);
    jeeves_assert_eq!( ctx, checkpointReport.revision, generated.revision);
    jeeves_assert_eq!( ctx, savedReport.stop_reason, generated.stop_reason);
    jeeves_assert_eq!( ctx, checkpointReport.stop_reason, generated.stop_reason);
    jeeves_assert!( ctx, !live.GeneratedTokens().IsEmpty());
    jeeves_assert_eq!( ctx, <&[u32]>::from( live.GeneratedTokens()), <&[u32]>::from( saved.GeneratedTokens()));
    jeeves_assert_eq!( ctx, <&[u32]>::from( live.GeneratedTokens()), <&[u32]>::from( checkpoint.GeneratedTokens()));
    let     continuation = DecodeByteTokens( live.GeneratedTokens()).unwrap();
    let     continuation = String::from_utf8_lossy( continuation.Arr().into());

    // Continue full run for another 60 steps and compare bit-for-bit against resumed checkpoint.
    let     finalReport = fullRun.TrainCorpus( &corpus, 60, None).unwrap();
    let     finalValLoss = fullRun.EvaluateCorpus( &corpus, true).unwrap();
    jeeves_assert_eq!( ctx, finalReport.step, 120);
    jeeves_assert!( ctx, finalValLoss < uniformLoss - 0.5);

    let     mut resumedRun = LoadTrainingCheckpoint( &ckptPath, Some( "byte_fixture_v1"))
        .expect( "load training checkpoint");
    jeeves_assert_eq!( ctx, resumedRun.StepCount(), 60);
    let     different = Arr::from( &b"This is another corpus with a matching context length"[..]);
    let     differentCorpus = ByteCorpus::FromDocuments(
        Arr::from( &[different]), Arr::from( &[different]), 32,
    ).unwrap();
    let     mismatch = resumedRun.TrainCorpus( &differentCorpus, 1, None).unwrap_err();
    jeeves_assert_eq!( ctx, mismatch.Kind(), LabyrinthErrorKind::InvalidDimension);
    jeeves_assert_eq!( ctx, resumedRun.StepCount(), 60);
    let     resumedReport = resumedRun.TrainCorpus( &corpus, 60, None).unwrap();
    jeeves_assert_eq!( ctx, resumedReport.step, 120);
    jeeves_assert_eq!( ctx, resumedRun.StepCount(), fullRun.StepCount());
    jeeves_assert_eq!( ctx, resumedRun.Revision(), fullRun.Revision());
    jeeves_assert_eq!( ctx, resumedRun.Cursor(), fullRun.Cursor());
    jeeves_assert_eq!( ctx, resumedRun.RngState(), fullRun.RngState());
    jeeves_assert_eq!( ctx, resumedRun.LastLoss(), fullRun.LastLoss());
    jeeves_assert_eq!( ctx, <&[f32]>::from( resumedRun.Params()), <&[f32]>::from( fullRun.Params()));

    // Reject malformed Flux checkpoint without corrupting existing run.
    let     wrongDataset = LoadTrainingCheckpoint( &ckptPath, Some( "wrong_corpus"));
    jeeves_assert_eq!( ctx, wrongDataset.err().unwrap().Kind(), LabyrinthErrorKind::InvalidDimension);

    let     goodFlux = BuildTrainingCheckpointFile( &resumedRun, "byte_fixture_v1").unwrap();
    let     mut badPayload = goodFlux.Payload().clone();
    if let crate::flux::FluxValue::Object( ref mut fields) = badPayload
    {
        USeg::FromLen( fields.Len()).Traverse( |i| {
            if fields[i].0 == "Tensors"
                && let crate::flux::FluxValue::Array( ref mut tensors) = fields[i].1
                && let crate::flux::FluxValue::Object( ref mut tFields) = tensors[0]
            {
                USeg::FromLen( tFields.Len()).Traverse( |j| {
                    if tFields[j].0 == "Values"
                        && let crate::flux::FluxValue::Array( ref mut vals) = tFields[j].1
                    {
                        vals[0] = crate::flux::FluxValue::F64( f64::NAN);
                    }
                });
            }
        });
    }
    let     badFlux = crate::flux::FluxFile::New(
        K_TRAINING_CHECKPOINT_SCHEMA,
        1,
        badPayload,
    )
    .unwrap();
    let     badBytes = badFlux.Encode( crate::flux::FluxFileFormat::Binary).unwrap();
    let     badRestore = DecodeTrainingCheckpoint( badBytes.Arr(), Some( "byte_fixture_v1"), FluxReadLimits::default());
    jeeves_assert_eq!( ctx, badRestore.err().unwrap().Kind(), LabyrinthErrorKind::NonFiniteValue);

    let _ = std::fs::remove_file( &modelPath);
    let _ = std::fs::remove_file( &ckptPath);

    jeeves_println!(
        ctx,
        "Labyrinth Milestone 2 decoder: init_val_loss={:.4}, final_val_loss={:.4} (uniform={:.4}), replay exact=true",
        initialValLoss,
        finalValLoss,
        uniformLoss
    );
    return Ok( Box::new( crate::fenst::example::ExampleText::New(
        "Train and resume a byte decoder", "example://Labyrinth/DecoderTrainsBelowUniformAndCheckpointsReplay", "txt",
        format!( "Initial validation loss: {initialValLoss:.4}\nFinal validation loss: {finalValLoss:.4}\nUniform baseline: {uniformLoss:.4}\nRestored at step 60 and replayed to step {} with identical parameters.\nPrompt: tre\nGenerated bytes as text: {continuation:?}\nGeneration stopped at {:?}",
            resumedRun.StepCount(), generated.stop_reason),
    )));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Labyrinth, CachedDecoderMatchesFullPrefixes, |ctx| {
    use crate::labyrinth::checkpoint::{ DecodeDecoderInference, EncodeModelArtifact };

    let     config = DecoderConfig {
        context_len: 6, model_width: 6, num_heads: 3, num_layers: 2, ffn_width: 9,
        ..DecoderConfig::FixtureDefault( 2, 0.1)
    };
    let     model = PreparedDecoderModel::Prepare( config).unwrap();
    let     initial = model.AllocInit( 123).unwrap();
    let     mut params = Buff::FromArr( initial.Params());
    model.ParamRegions().Traverse( |region| {
        if region.name == "vocab.b"
        {
            params[region.offset + crate::labyrinth::K_EOS_TOKEN] = -100.0;
        }
    });
    let     mut reference = model.AllocWithParams( params.Arr(), 0, 27, 0, 0).unwrap();
    let     artifact = EncodeModelArtifact( &reference).unwrap();
    let     limits = FluxReadLimits::default();
    let     mut session = DecodeDecoderInference( artifact.Arr(), config.context_len, limits).unwrap();
    let     prompt = [K_BOS_TOKEN, u32::from( b'a'), u32::from( b'b')];
    session.Prefill( Arr::from( &prompt), None).unwrap();
    let     request = GenerationRequest { request_id: 8, max_new_tokens: 1, context_limit: config.context_len };
    let     mut position = prompt.len() as u32;
    while position <= config.context_len
    {
        jeeves_assert_eq!( ctx, session.Position(), position);
        let     logits = reference.ForwardLogits( session.Tokens(), 1, position).unwrap();
        let     full = logits.Slice( (position - 1) * config.vocab_size, config.vocab_size);
        let     cached = session.Scores();
        let     mut best = 0;
        full.USeg().Traverse( |index| {
            jeeves_assert!( ctx, ApproxEq( full[index], cached[index], 1e-6, 1e-5));
            if full[index] > full[best]
            {
                best = index;
            }
        });
        let     report = session.Generate( request, None).unwrap();
        jeeves_assert_eq!( ctx, report.request_id, request.request_id);
        jeeves_assert_eq!( ctx, report.revision, 27);
        jeeves_assert_eq!( ctx, report.backend_label, "cpu");
        if position < config.context_len
        {
            jeeves_assert_eq!( ctx, report.generated, 1);
            jeeves_assert_eq!( ctx, session.Tokens()[position], best);
        }
        else
        {
            jeeves_assert_eq!( ctx, report.generated, 0);
            jeeves_assert_eq!( ctx, report.stop_reason, GenerationStopReason::ContextLimit);
        }
        position += 1;
    }

    let     mut snapshot = reference.AllocInference( 6).unwrap();
    let     training = [K_BOS_TOKEN; 12];
    let     targets = [10; 12];
    reference.StepBatch( Arr::from( &training), Arr::from( &targets), 0, None).unwrap();
    snapshot.Prefill( Arr::from( &prompt), None).unwrap();
    let     report = snapshot.Generate( GenerationRequest { max_new_tokens: 6, ..request }, None).unwrap();
    jeeves_assert_eq!( ctx, report.revision, 27);
    jeeves_assert_eq!( ctx, reference.Revision(), 28);
    jeeves_assert_eq!( ctx, <&[u32]>::from( snapshot.Tokens()), <&[u32]>::from( session.Tokens()));
    jeeves_assert_eq!( ctx, <&[f32]>::from( snapshot.Scores()), <&[f32]>::from( session.Scores()));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Labyrinth, CachedDecoderPublishesOnlyAcceptedTokens, |ctx| {
    use crate::labyrinth::K_EOS_TOKEN;

    let     config = DecoderConfig {
        context_len: 3, model_width: 2, num_heads: 1, ffn_width: 2,
        ..DecoderConfig::FixtureDefault( 1, 0.1)
    };
    let     model = PreparedDecoderModel::Prepare( config).unwrap();
    let     mut params = Buff::FromDispenser( model.TotalParams(), |_| 0.0);
    let     run = model.AllocWithParams( params.Arr(), 0, 0, 0, 0).unwrap();
    jeeves_assert!( ctx, run.AllocInference( 0).is_err());
    jeeves_assert!( ctx, run.AllocInference( 4).is_err());
    let     mut session = run.AllocInference( 3).unwrap();
    let     request = GenerationRequest { request_id: 1, max_new_tokens: 1, context_limit: 3 };
    let     cancelled = CancellationToken::New();
    cancelled.Cancel();
    jeeves_assert!( ctx, session.Generate( request, None).is_err());
    jeeves_assert!( ctx, session.Prefill( Arr::from( &[K_BOS_TOKEN; 4]), None).is_err());
    jeeves_assert!( ctx, session.Prefill( Arr::from( &[u32::MAX]), None).is_err());
    let     error = session.Prefill( Arr::default(), Some( &cancelled)).unwrap_err();
    jeeves_assert_eq!( ctx, error.Kind(), LabyrinthErrorKind::Cancelled);
    jeeves_assert!( ctx, session.Tokens().IsEmpty());
    jeeves_assert!( ctx, session.Scores().IsEmpty());

    session.Prefill( Arr::default(), None).unwrap();
    jeeves_assert_eq!( ctx, <&[u32]>::from( session.Tokens()), &[K_BOS_TOKEN]);
    jeeves_assert!( ctx, session.Prefill( Arr::default(), None).is_err());
    let     noWork = session.Generate( GenerationRequest { max_new_tokens: 0, ..request }, None).unwrap();
    jeeves_assert_eq!( ctx, noWork.stop_reason, GenerationStopReason::BudgetReached);
    let     stopped = session.Generate( request, Some( &cancelled)).unwrap();
    jeeves_assert_eq!( ctx, stopped.stop_reason, GenerationStopReason::Cancelled);
    jeeves_assert_eq!( ctx, stopped.generated, 0);
    let     retried = session.Generate( request, None).unwrap();
    jeeves_assert_eq!( ctx, retried.stop_reason, GenerationStopReason::BudgetReached);
    jeeves_assert_eq!( ctx, <&[u32]>::from( session.GeneratedTokens()), &[0]);
    jeeves_assert!( ctx, session.Generate( GenerationRequest { context_limit: 1, ..request }, None).is_err());
    let     last = session.Generate( request, None).unwrap();
    jeeves_assert_eq!( ctx, last.generated, 1);
    jeeves_assert_eq!( ctx, last.stop_reason, GenerationStopReason::ContextLimit);

    model.ParamRegions().Traverse( |region| {
        if region.name == "vocab.b"
        {
            params[region.offset + K_EOS_TOKEN] = 1.0;
        }
    });
    let     run = model.AllocWithParams( params.Arr(), 0, 4, 0, 0).unwrap();
    let     mut session = run.AllocInference( 2).unwrap();
    session.Prefill( Arr::default(), None).unwrap();
    let     request = GenerationRequest { context_limit: 2, ..request };
    let     eos = session.Generate( request, None).unwrap();
    jeeves_assert_eq!( ctx, eos.stop_reason, GenerationStopReason::EndMarker);
    jeeves_assert_eq!( ctx, eos.generated, 1);
    jeeves_assert_eq!( ctx, <&[u32]>::from( session.GeneratedTokens()), &[K_EOS_TOKEN]);
    jeeves_assert_eq!( ctx, session.Generate( request, None).unwrap().generated, 0);

    model.ParamRegions().Traverse( |region| {
        match region.name.as_str()
        {
            "vocab.b" => params[region.offset + K_EOS_TOKEN] = 0.0,
            "tok_emb" => params[region.offset] = f32::MAX,
            "pos_emb" => params[region.offset + config.model_width] = f32::MAX,
            _ => {}
        }
    });
    let     run = model.AllocWithParams( params.Arr(), 0, 0, 0, 0).unwrap();
    let     mut session = run.AllocInference( 2).unwrap();
    let     error = session.Prefill( Arr::from( &[K_BOS_TOKEN, 0]), None).unwrap_err();
    jeeves_assert_eq!( ctx, error.Kind(), LabyrinthErrorKind::NonFiniteValue);
    jeeves_assert!( ctx, session.Tokens().IsEmpty());
    jeeves_assert!( ctx, session.Scores().IsEmpty());
    session.Prefill( Arr::default(), None).unwrap();
    let     accepted = Buff::FromArr( session.Scores());
    USeg::FromLen( 2).Traverse( |_| {
        let     error = session.Generate( request, None).unwrap_err();
        jeeves_assert_eq!( ctx, error.Kind(), LabyrinthErrorKind::NonFiniteValue);
        jeeves_assert_eq!( ctx, <&[u32]>::from( session.Tokens()), &[K_BOS_TOKEN]);
        jeeves_assert_eq!( ctx, <&[f32]>::from( session.Scores()), <&[f32]>::from( accepted.Arr()));
    });
});

//-------------------------------------------------------------------------------------------------

// Projection fixture
fn  ProjectionFixture() -> crate::labyrinth::DecoderRun
{
    let     config = DecoderConfig::FixtureDefault( 1, 0.1);
    let     model = PreparedDecoderModel::Prepare( config).unwrap();
    let     base = model.AllocInit( 1729).unwrap();
    let     mut params = Buff::FromArr( base.Params());
    model.ParamRegions().Traverse( |region| {
        if region.name == "vocab.b"
        {
            // Keep the fixture going for the complete request budget.
            params[region.offset + crate::labyrinth::K_EOS_TOKEN] = -10.0;
        }
    });
    return model.AllocWithParams( params.Arr(), 0, 3, 0, 0).unwrap();
}

// Decoder projection command
fn  DecoderProjectionCommand( attempt: u32, budget: u32) -> crate::labyrinth::DecoderCommand
{
    use crate::labyrinth::{ CommandId, DecoderCommand };

    let     run = ProjectionFixture();
    let     id = CommandId { run: 18, revision: 3, step: 0, attempt };
    let     request = GenerationRequest { request_id: 29, max_new_tokens: budget, context_limit: 12 };
    return DecoderCommand::Prepare(
        id, run.AllocInference( 12).unwrap(), Arr::from( &[K_BOS_TOKEN, u32::from( b't')]), request,
    ).unwrap();
}

jeeves_test!( Labyrinth, DecoderProjectionRubeReplay, |ctx| {
    use crate::labyrinth::{ CommandExecution, CommandOutcome };

    let     token = CancellationToken::New();
    let     budget = Duration::from_secs( 10);
    let     cpu = DecoderProjectionCommand( 1, 3).Run( CommandExecution::Cpu, 0, budget, &token);
    let     replay = DecoderProjectionCommand( 1, 3).Run( CommandExecution::RubeCpu, 5, budget, &token);
    let     (CommandOutcome::Completed( reference), CommandOutcome::Completed( simulated)) = (&cpu.outcome, &replay.outcome)
    else
    {
        panic!( "CPU decoder and Rube replay must publish scores");
    };
    jeeves_assert_eq!( ctx, replay.command, cpu.command);
    jeeves_assert_eq!( ctx, replay.accepted_commands, 1);
    jeeves_assert_eq!( ctx, replay.device_submissions, 0);
    jeeves_assert_eq!( ctx, replay.matched_completions, 1);
    jeeves_assert_eq!( ctx, replay.published_results, 1);
    jeeves_assert_eq!( ctx, replay.simulated_ticks, 5);
    jeeves_assert!( ctx, replay.waveform.contains( "result_transfer"));
    jeeves_assert_eq!( ctx, simulated.generation.request_id, 29);
    jeeves_assert_eq!( ctx, simulated.generation.revision, 3);
    jeeves_assert_eq!( ctx, <&[u32]>::from( reference.generated_tokens.Arr()), <&[u32]>::from( simulated.generated_tokens.Arr()));
    jeeves_assert_eq!( ctx, <&[f32]>::from( reference.scores.Arr()), <&[f32]>::from( simulated.scores.Arr()));

    let     blocked = DecoderProjectionCommand( 2, 3).Run( CommandExecution::RubeCpu, 4, budget, &token);
    jeeves_assert!( ctx, matches!( blocked.outcome, CommandOutcome::BudgetReached));
    jeeves_assert_eq!( ctx, blocked.matched_completions, 1);
    jeeves_assert_eq!( ctx, blocked.published_results, 0);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Labyrinth, DecoderVocabularyProjectionCudaParity, |ctx| {
    use crate::labyrinth::{ CommandExecution, CommandOutcome };

    if std::env::var( "TRELLIS_CUDA_TEST").as_deref() != Ok( "1")
    {
        jeeves_println!( ctx, "Set TRELLIS_CUDA_TEST=1 to check the CUDA decoder projection.");
        return;
    }

    let     token = CancellationToken::New();
    let     budget = Duration::from_secs( 10);
    let     cpu = DecoderProjectionCommand( 10, 3).Run( CommandExecution::Cpu, 0, budget, &token);
    let     CommandOutcome::Completed( reference) = cpu.outcome else { panic!( "CPU decoder command failed"); };
    jeeves_assert_eq!( ctx, reference.generation.generated, 3);
    jeeves_assert!( ctx, !reference.scores.Arr().USeg().Span( |index| reference.scores[index] >= 0.0));
    [CommandExecution::HeistCuda, CommandExecution::RubeCuda].iter().copied().for_each( |execution| {
        let     report = DecoderProjectionCommand( 10, 3).Run( execution, 5, budget, &token);
        let     output = match report.outcome {
            CommandOutcome::Completed( output) => output,
            CommandOutcome::Failed( error) => panic!( "CUDA decoder command failed: {error}"),
            _ => panic!( "CUDA decoder command stopped before publication"),
        };
        jeeves_assert_eq!( ctx, report.command, cpu.command);
        jeeves_assert_eq!( ctx, report.accepted_commands, 1);
        jeeves_assert_eq!( ctx, report.device_submissions, 1);
        jeeves_assert_eq!( ctx, report.matched_completions, 1);
        jeeves_assert_eq!( ctx, report.published_results, 1);
        if execution == CommandExecution::RubeCuda
        {
            jeeves_assert_eq!( ctx, report.simulated_ticks, 5);
            jeeves_assert!( ctx, report.waveform.contains( "result_transfer"));
        }
        jeeves_assert_eq!( ctx, output.generation.backend_label, "cuda-vocab-projection");
        jeeves_assert_eq!( ctx, output.generation.stop_reason, reference.generation.stop_reason);
        jeeves_assert_eq!( ctx, <&[u32]>::from( output.generated_tokens.Arr()), <&[u32]>::from( reference.generated_tokens.Arr()));
        jeeves_assert_eq!( ctx, output.scores.Len(), reference.scores.Len());
        output.scores.Arr().USeg().Traverse( |index| {
            jeeves_assert!( ctx, ApproxEq( output.scores[index], reference.scores[index], 1e-6, 1e-5));
        });
        let     metrics = output.projection.unwrap();
        let     rowBytes = 32 * 4;
        let     scoreBytes = u64::from( K_BYTE_VOCAB_SIZE) * 4;
        jeeves_assert_eq!( ctx, metrics.launches, 5);
        jeeves_assert_eq!( ctx, metrics.weight_upload_bytes, scoreBytes * 33);
        jeeves_assert_eq!( ctx, metrics.input_upload_bytes, rowBytes * 5);
        jeeves_assert_eq!( ctx, metrics.score_readback_bytes, scoreBytes * 5);
        jeeves_assert_eq!( ctx, metrics.device_buffer_bytes, metrics.weight_upload_bytes + rowBytes + scoreBytes);
        jeeves_assert_eq!( ctx, metrics.pinned_host_bytes, rowBytes + scoreBytes);
        jeeves_println!( ctx, "Decoder {execution:?}: CPU {:?}, CUDA command {:?}, preparation {:?}, {metrics:?}",
            cpu.elapsed, report.elapsed, metrics.preparation_elapsed);
    });

    let     cancelled = CancellationToken::New();
    let     stopped = DecoderProjectionCommand( 11, 3).RunAndCancelAfterSubmit( &cancelled);
    jeeves_assert!( ctx, matches!( stopped.outcome, CommandOutcome::Cancelled));
    jeeves_assert_eq!( ctx, stopped.device_submissions, 1);
    jeeves_assert_eq!( ctx, stopped.published_results, 0);
    let     retry = DecoderProjectionCommand( 12, 3).Run( CommandExecution::RubeCuda, 5, budget, &token);
    jeeves_assert!( ctx, matches!( retry.outcome, CommandOutcome::Completed( _)));
    let     blocked = DecoderProjectionCommand( 13, 3).Run( CommandExecution::RubeCuda, 4, budget, &token);
    jeeves_assert!( ctx, matches!( blocked.outcome, CommandOutcome::BudgetReached));
    jeeves_assert_eq!( ctx, blocked.device_submissions, 1);
    jeeves_assert_eq!( ctx, blocked.matched_completions, 1);
    jeeves_assert_eq!( ctx, blocked.published_results, 0);
});

//-------------------------------------------------------------------------------------------------

// Remote read fabric
fn  RemoteReadFabric() -> crate::karst::KarstFabric
{
    let     mut fabric = crate::karst::KarstFabric::new();
    fabric.PostHostWrite( 0, 0x1000, 0xCAFE_1234);
    fabric.Advance( 30);
    SeedCrossDieRead( &mut fabric, 0x1000);
    fabric.EnableCycleTrace( true);
    fabric.PostHostRead( 0, 0x1000);
    return fabric;
}

// Inject the host 1 read at die 0 so it must cross the inter-die link to die 1.
fn  SeedCrossDieRead( fabric: &mut crate::karst::KarstFabric, address: u32)
{
    use crate::karst::{ KarstFlit, K_KL_PORTS_PER_HIND };

    let     mut valid = [false; K_KL_PORTS_PER_HIND];
    let     mut data = [0; K_KL_PORTS_PER_HIND];
    valid[1] = true;
    data[1] = KarstFlit::Pack( address, 0, 1, false);
    fabric.FabricNodeMut( 0).step( &valid, &data, &[true; K_KL_PORTS_PER_HIND]);
}

jeeves_test!( Labyrinth, SharedCycleDecoderAndKarstReplay, |ctx| {
    use crate::karst::{ HostResponse, K_INTERDIE_PORT_BASE, K_KL_PORTS_PER_HIND };
    use crate::labyrinth::DecoderTokenSlot;
    use crate::rube::{ CycleEvent, CycleInput, CycleRunner, IStagedWork, RunStop };

    let     model = ProjectionFixture();
    let     prompt = [K_BOS_TOKEN, u32::from( b't')];
    let     session = || {
        let     mut session = model.AllocInference( 12).unwrap();
        session.Prefill( Arr::from( &prompt), None).unwrap();
        return session;
    };
    let     budget = Duration::from_secs( 10);
    let     accept = CycleInput { offer: true, ..CycleInput::default() };
    let     complete = CycleInput { completion_visible: true, ..CycleInput::default() };
    let     transfer = CycleInput { result_ready: true, ..complete };
    let     mut reference = session();
    let     request = GenerationRequest { request_id: 8, max_new_tokens: 1, context_limit: 12 };
    reference.Generate( request, None).unwrap();

    let     mut active = session();
    let     engine = (std::env::var( "TRELLIS_CUDA_TEST").as_deref() == Ok( "1"))
        .then( || crate::swarm::CudaOxideEngine::New().unwrap());
    let     slot = if let Some( engine) = &engine
    {
        DecoderTokenSlot::Cuda( &mut active, engine).unwrap()
    }
    else
    {
        DecoderTokenSlot::Cpu( &mut active)
    };
    let     mut runner = CycleRunner::New( slot, RemoteReadFabric());
    let     event = runner.Step( accept).unwrap();
    jeeves_assert_eq!( ctx, event, CycleEvent::Accepted);
    let     mut response = HostResponse::default();
    let     mut received = false;
    let     mut direct = RemoteReadFabric();
    direct.Advance( 1);
    USeg::FromLen( 30).Traverse( |_| {
        let     before = runner.Model().LinkStats();
        let     event = runner.Step( accept).unwrap();
        jeeves_assert_eq!( ctx, event, CycleEvent::Waiting);
        direct.Advance( 1);
        let     after = runner.Model().LinkStats();
        let     trace = runner.Model().CycleTrace();
        let     edge = &trace[trace.Len() - 1];
        jeeves_assert_eq!( ctx, *edge, direct.CycleTrace()[trace.Len() - 1]);
        USeg::FromLen( 2).Traverse( |die| {
            let     die = die as usize;
            USeg::FromLen( K_KL_PORTS_PER_HIND as u32).Traverse( |port| {
                let     mask = 1u16 << port;
                let     valid = edge._EgressValid[die] & mask != 0;
                let     ready = edge._EgressReady[die] & mask != 0;
                let     port = port as usize;
                jeeves_assert_eq!( ctx, after._EgressAccepted[die][port] - before._EgressAccepted[die][port], u64::from( valid && ready));
                jeeves_assert_eq!( ctx, after._EgressStalled[die][port] - before._EgressStalled[die][port], u64::from( valid && !ready));
            });
        });
        received |= runner.ModelMut().PopHostResponse( 0, &mut response);
    });
    jeeves_assert!( ctx, received);
    jeeves_assert_eq!( ctx, response._Addr, 0x1000);
    jeeves_assert_eq!( ctx, response.Data(), Ok( 0xCAFE_1234));
    let     crossed = runner.ModelMut().PopHostResponse( 1, &mut response);
    jeeves_assert!( ctx, crossed);
    jeeves_assert_eq!( ctx, response._Addr, 0x1000);
    jeeves_assert_eq!( ctx, response.Data(), Ok( 0xCAFE_1234));
    jeeves_assert_eq!( ctx, runner.Model().LinkStats()._EgressAccepted[0][K_INTERDIE_PORT_BASE], 1);
    jeeves_assert_eq!( ctx, runner.Work().Session().Position(), 2);
    let     report = runner.RunUntil( 100_000, budget, |_| complete, |_, event| event == CycleEvent::Completed).unwrap();
    jeeves_assert_eq!( ctx, report.stop, RunStop::Condition);
    let     completionEdge = runner.Tick();
    let     event = runner.Step( complete).unwrap();
    jeeves_assert_eq!( ctx, event, CycleEvent::Waiting);
    let     event = runner.Step( transfer).unwrap();
    jeeves_assert_eq!( ctx, event, CycleEvent::Published);

    let     mut replay = session();
    let     mut replay = CycleRunner::New( DecoderTokenSlot::Cpu( &mut replay), RemoteReadFabric());
    let     report = replay.RunUntil( u32::try_from( completionEdge + 2).unwrap(), budget, |edge| CycleInput {
        offer: edge == 1, completion_visible: edge >= completionEdge, result_ready: edge >= completionEdge + 2,
        reset: false,
    }, |_, event| event == CycleEvent::Published).unwrap();
    jeeves_assert_eq!( ctx, report.stop, RunStop::Condition);
    jeeves_assert_eq!( ctx, replay.Tick(), runner.Tick());
    jeeves_assert_eq!( ctx, <&[_]>::from( replay.Work().Session().Scores()), <&[_]>::from( reference.Scores()));
    let     fabric = replay.IntoModel();
    jeeves_assert_eq!( ctx, <&[_]>::from( fabric.CycleTrace()), <&[_]>::from( runner.Model().CycleTrace()));
    jeeves_assert_eq!( ctx, <&[_]>::from( runner.Work().Session().Tokens()), <&[_]>::from( reference.Tokens()));
    reference.Scores().USeg().Traverse( |i| {
        jeeves_assert!( ctx, ApproxEq( runner.Work().Session().Scores()[i], reference.Scores()[i], 1e-6, 1e-5));
    });

    // Retire a second submission, drain it with admission held high, then retry the same token.
    let     event = runner.Step( accept).unwrap();
    jeeves_assert_eq!( ctx, event, CycleEvent::Accepted);
    let     event = runner.Step( CycleInput { reset: true, ..transfer }).unwrap();
    jeeves_assert_eq!( ctx, event, CycleEvent::Reset);
    let     report = runner.RunUntil( 100_000, budget, |_| accept, |_, event| event == CycleEvent::Drained).unwrap();
    jeeves_assert_eq!( ctx, report.stop, RunStop::Condition);
    jeeves_assert_eq!( ctx, <&[_]>::from( runner.Work().Session().Tokens()), <&[_]>::from( reference.Tokens()));
    let     event = runner.Step( accept).unwrap();
    jeeves_assert_eq!( ctx, event, CycleEvent::Accepted);
    let     report = runner.RunUntil( 100_000, budget, |_| transfer, |_, event| event == CycleEvent::Published).unwrap();
    jeeves_assert_eq!( ctx, report.stop, RunStop::Condition);
    reference.Generate( request, None).unwrap();
    jeeves_assert_eq!( ctx, <&[_]>::from( runner.Work().Session().Tokens()), <&[_]>::from( reference.Tokens()));
    reference.Scores().USeg().Traverse( |i| {
        jeeves_assert!( ctx, ApproxEq( runner.Work().Session().Scores()[i], reference.Scores()[i], 1e-6, 1e-5));
    });
    if let Some( engine) = &engine
    {
        let     mut discarded = session();
        {
            let     mut slot = DecoderTokenSlot::Cuda( &mut discarded, engine).unwrap();
            slot.Submit().unwrap();
            slot.Discard();
            jeeves_assert!( ctx, slot.CanSubmit());
            slot.Submit().unwrap();
        }
        jeeves_assert_eq!( ctx, discarded.Position(), 2);
    }
});

jeeves_test!( Labyrinth, SharedCycleTrainingCommit, |ctx| {
    use crate::labyrinth::DecoderBatchSlot;
    use crate::rube::{ CycleEvent, CycleInput, CycleRunner, RunStop };

    let     mut direct = ProjectionFixture();
    let     mut stepped = ProjectionFixture();
    let     cfg = *direct.Model().Config();
    let     inputs = Buff::FromDispenser( cfg.batch_size * cfg.context_len, |i| i % 16);
    let     targets = Buff::FromDispenser( inputs.Len(), |i| (i + 1) % 16);
    let     expected = direct.StepBatch( inputs.Arr(), targets.Arr(), 9, None).unwrap();
    let     ready = CycleInput { offer: true, completion_visible: true, result_ready: true, reset: false };
    let     budget = Duration::from_secs( 10);
    {
        let     slot = DecoderBatchSlot::New( &mut stepped, inputs.Arr(), targets.Arr(), 9);
        let     mut runner = CycleRunner::New( slot, || {});
        let     wall = runner.RunUntil( 1, Duration::ZERO, |_| ready, |_, _| false).unwrap();
        jeeves_assert_eq!( ctx, wall.stop, RunStop::WallDeadline);
        jeeves_assert_eq!( ctx, wall.edges, 0);
        let     ticks = runner.RunUntil( 2, budget, |_| ready, |_, _| false).unwrap();
        jeeves_assert_eq!( ctx, ticks.stop, RunStop::TickBudget);
        jeeves_assert_eq!( ctx, ticks.edges, 2);
        jeeves_assert!( ctx, runner.Work().Report().is_none());
        let     event = runner.Step( CycleInput { reset: true, ..ready }).unwrap();
        jeeves_assert_eq!( ctx, event, CycleEvent::Reset);
        let     result = runner.RunUntil( 3, budget, |_| ready, |_, event| event == CycleEvent::Published).unwrap();
        jeeves_assert_eq!( ctx, result.stop, RunStop::Condition);
        jeeves_assert_eq!( ctx, result.edges, 3);
        jeeves_assert_eq!( ctx, runner.Work().Report(), Some( &expected));
        let     event = runner.Step( ready).unwrap();
        jeeves_assert_eq!( ctx, event, CycleEvent::Idle);
    }
    jeeves_assert_eq!( ctx, <&[_]>::from( stepped.Params()), <&[_]>::from( direct.Params()));
    jeeves_assert_eq!( ctx, stepped.Cursor(), direct.Cursor());
    jeeves_assert_eq!( ctx, stepped.RngState(), direct.RngState());
});

jeeves_test!( Labyrinth, SharedCycleKarstReadGatesDecoder, |ctx| {
    use crate::karst::HostResponse;
    use crate::rube::{ CycleEvent, CycleInput, CycleRunner };

    let     model = ProjectionFixture();
    let     mut session = model.AllocInference( 6).unwrap();
    session.Prefill( Arr::from( &[K_BOS_TOKEN]), None).unwrap();
    let     slot = crate::labyrinth::DecoderTokenSlot::Cpu( &mut session);
    let     mut runner = CycleRunner::WithBudget( slot, RemoteReadFabric(), 64, false);
    let     mut response = HostResponse::default();
    let     stillWaiting = USeg::FromLen( 60).Span( |_| {
        let     event = runner.Step( CycleInput::default()).unwrap();
        jeeves_assert_eq!( ctx, event, CycleEvent::Idle);
        return !runner.ModelMut().PopHostResponse( 1, &mut response);
    });
    jeeves_assert!( ctx, !stillWaiting);
    jeeves_assert_eq!( ctx, runner.AcceptedCount(), 0);
    jeeves_assert_eq!( ctx, response._Addr, 0x1000);
    jeeves_assert_eq!( ctx, response.Data(), Ok( 0xCAFE_1234));

    let     usable = response._Addr == 0x1000 && response.Data() == Ok( 0xCAFE_1234);
    let     drive = CycleInput { offer: usable, completion_visible: true, result_ready: true, reset: false };
    jeeves_assert_eq!( ctx, runner.Step( drive).unwrap(), CycleEvent::Accepted);
    jeeves_assert_eq!( ctx, runner.Step( drive).unwrap(), CycleEvent::Completed);
    jeeves_assert_eq!( ctx, runner.Work().Session().Position(), 1);
    jeeves_assert_eq!( ctx, runner.Step( drive).unwrap(), CycleEvent::Published);
    jeeves_assert_eq!( ctx, runner.Work().Session().Position(), 2);
});

jeeves_test!( Labyrinth, SharedCycleKarstTokenPrefetch, |ctx| {
    use crate::karst::{ HostResponse, KarstFabric };
    use crate::labyrinth::DecoderTokenSlot;
    use crate::rube::{ CycleEvent, CycleInput, CycleRunner };

    let     model = ProjectionFixture();
    let     words = [u32::from( b't'), u32::from( b'r')];
    let     addresses = [0x1000, 0x1004];
    let     mut reference = model.AllocInference( 3).unwrap();
    reference.Prefill( Arr::from( &[K_BOS_TOKEN, words[0], words[1]]), None).unwrap();
    let     mut run = |prefetch: bool| {
        let     mut fabric = KarstFabric::new();
        Arr::from( &words).USeg().Traverse( |i| fabric.PostHostWrite( 0, addresses[i as usize], words[i as usize]));
        fabric.Advance( 30);
        SeedCrossDieRead( &mut fabric, addresses[0]);
        let     mut session = model.AllocInference( 3).unwrap();
        session.Prefill( Arr::from( &[K_BOS_TOKEN]), None).unwrap();
        let     slot = DecoderTokenSlot::Cpu( &mut session).WithExternalInput();
        let     mut runner = CycleRunner::WithBudget( slot, fabric, 100, false);
        let     drive = CycleInput { offer: true, completion_visible: true, result_ready: true, reset: false };
        Arr::from( &words).USeg().Traverse( |i| {
            let     mut response = HostResponse::default();
            while !runner.ModelMut().PopHostResponse( 1, &mut response)
            {
                let     event = runner.Step( drive).unwrap();
                jeeves_assert_eq!( ctx, event, CycleEvent::Idle);
            }
            let     supplied = crate::labyrinth::cosim::TrySupplyKarstToken(
                runner.WorkMut(), i + 1, addresses[i as usize], &response,
            ).unwrap();
            jeeves_assert!( ctx, supplied);
            let     admitted = runner.Step( drive).unwrap();
            jeeves_assert_eq!( ctx, admitted, CycleEvent::Accepted);
            if i == 0 && prefetch { runner.ModelMut().PostHostRead( 1, addresses[1]); }
            let     completed = runner.Step( drive).unwrap();
            jeeves_assert_eq!( ctx, completed, CycleEvent::Completed);
            jeeves_assert_eq!( ctx, runner.Work().Session().Position(), i + 1);
            let     transferred = runner.Step( drive).unwrap();
            jeeves_assert_eq!( ctx, transferred, CycleEvent::Published);
            if i == 0 && !prefetch { runner.ModelMut().PostHostRead( 1, addresses[1]); }
        });
        jeeves_assert_eq!( ctx, <&[_]>::from( runner.Work().Session().Tokens()), <&[_]>::from( reference.Tokens()));
        jeeves_assert_eq!( ctx, <&[_]>::from( runner.Work().Session().Scores()), <&[_]>::from( reference.Scores()));
        return runner.Tick();
    };
    let     serialEdges = run( false);
    let     prefetchedEdges = run( true);
    jeeves_assert!( ctx, prefetchedEdges < serialEdges);
    jeeves_println!( ctx, "Two token transfers took {serialEdges} serial edges and {prefetchedEdges} with prefetch.");
});

jeeves_test!( Labyrinth, SharedCycleExternalTokenRetry, |ctx| {
    use crate::karst::{ HostResponse, KarstFlit, MemoryFault };
    use crate::labyrinth::DecoderTokenSlot;
    use crate::labyrinth::cosim::TrySupplyKarstToken;
    use crate::rube::{ CycleEvent, CycleInput, CycleRunner };

    let     model = ProjectionFixture();
    let     mut session = model.AllocInference( 4).unwrap();
    session.Prefill( Arr::from( &[K_BOS_TOKEN]), None).unwrap();
    let     engine = (std::env::var( "TRELLIS_CUDA_TEST").as_deref() == Ok( "1"))
        .then( || CudaOxideEngine::New().unwrap());
    let     slot = match &engine
    {
        Some( engine) => DecoderTokenSlot::Cuda( &mut session, engine).unwrap(),
        None => DecoderTokenSlot::Cpu( &mut session),
    };
    let     mut runner = CycleRunner::New( slot.WithExternalInput(), || {});
    let     drive = CycleInput { offer: true, completion_visible: true, result_ready: true, reset: false };
    let     fault = KarstFlit::PackFaultResponse( 0x1004, 1, MemoryFault::ReadFailed);
    let     response = HostResponse::FromFlit( KarstFlit::Unpack( fault));
    let     matched = TrySupplyKarstToken( runner.WorkMut(), 1, 0x1000, &response).unwrap();
    jeeves_assert!( ctx, !matched);
    let     error = TrySupplyKarstToken( runner.WorkMut(), 1, 0x1004, &response).unwrap_err();
    jeeves_assert_eq!( ctx, error.Message(), MemoryFault::ReadFailed.Message());
    let     invalid = runner.WorkMut().TrySupplyToken( 1, u32::MAX).unwrap_err();
    jeeves_assert_eq!( ctx, invalid.Kind(), LabyrinthErrorKind::InvalidDimension);
    jeeves_assert!( ctx, !runner.WorkMut().TrySupplyToken( 0, 12).unwrap());
    jeeves_assert!( ctx, runner.WorkMut().TrySupplyToken( 1, 12).unwrap());
    jeeves_assert!( ctx, !runner.WorkMut().TrySupplyToken( 1, 13).unwrap());
    jeeves_assert_eq!( ctx, runner.Step( drive).unwrap(), CycleEvent::Accepted);
    jeeves_assert!( ctx, !runner.WorkMut().TrySupplyToken( 2, 13).unwrap());
    jeeves_assert_eq!( ctx, runner.Reset().unwrap(), CycleEvent::Reset);
    let     budget = Duration::from_secs( 5);
    let     drained = runner.RunUntil( 100_000, budget, |_| drive, |_, e| e == CycleEvent::Drained).unwrap();
    jeeves_assert_eq!( ctx, drained.stop, crate::rube::RunStop::Condition);
    jeeves_assert_eq!( ctx, runner.Step( drive).unwrap(), CycleEvent::Idle);
    jeeves_assert_eq!( ctx, runner.Work().Session().Position(), 1);
    jeeves_assert!( ctx, runner.WorkMut().TrySupplyToken( 1, K_EOS_TOKEN).unwrap());
    let     published = runner.RunUntil( 100_000, budget, |_| drive, |_, e| e == CycleEvent::Published).unwrap();
    jeeves_assert_eq!( ctx, published.stop, crate::rube::RunStop::Condition);
    jeeves_assert!( ctx, !runner.WorkMut().TrySupplyToken( 2, 13).unwrap());
    let     mut reference = model.AllocInference( 4).unwrap();
    reference.Prefill( Arr::from( &[K_BOS_TOKEN, K_EOS_TOKEN]), None).unwrap();
    jeeves_assert_eq!( ctx, <&[_]>::from( runner.Work().Session().Tokens()), <&[_]>::from( reference.Tokens()));
    reference.Scores().USeg().Traverse( |i| {
        jeeves_assert!( ctx, ApproxEq( runner.Work().Session().Scores()[i], reference.Scores()[i], 1e-6, 1e-5));
    });
});

//-------------------------------------------------------------------------------------------------

/// Work-slot fixture that can refuse admission and later accept the same request.
struct RetryableMockWork
{
    _ShouldFailFirst: bool,
    _Attempt:         u32,
    _Pending:         bool,
    _ReadyOk:         bool,
    _Published:       u32,
    _Discards:        u32,
}

impl crate::rube::IStagedWork for RetryableMockWork
{
    type Error = &'static str;

    fn  CanSubmit( &self) -> bool { return !self._Pending && !self._ReadyOk; }

    // Submit the prepared work
    fn  Submit( &mut self) -> Result< (), &'static str>
    {
        self._Attempt += 1;
        self._Pending = true;
        return Ok(());
    }

    // Poll for work completion
    fn  Poll( &mut self) -> crate::rube::PollStatus< &'static str>
    {
        if !self._Pending
        {
            return crate::rube::PollStatus::Pending;
        }
        self._Pending = false;
        if self._ShouldFailFirst && self._Attempt == 1
        {
            return crate::rube::PollStatus::CompletedErr( "injected slot failure");
        }
        self._ReadyOk = true;
        return crate::rube::PollStatus::CompletedOk;
    }

    // Publish the staged result
    fn  Publish( &mut self) -> Result< (), &'static str>
    {
        self._ReadyOk = false;
        self._Published += 1;
        return Ok(());
    }

    // Discard the staged result
    fn  Discard( &mut self)
    {
        self._Pending = false;
        self._ReadyOk = false;
        self._Discards += 1;
    }
}

jeeves_test!( Labyrinth, SharedCycleFailureTagsAndTrace, |ctx| {
    use crate::labyrinth::{ DecoderBatchSlot, DecoderTokenSlot };
    use crate::rube::{ CycleEvent, CycleInput, CycleRunner, IStagedWork, RunStop };

    let     work = RetryableMockWork {
        _ShouldFailFirst: true,
        _Attempt:         0,
        _Pending:         false,
        _ReadyOk:         false,
        _Published:       0,
        _Discards:        0,
    };
    let     mut runner = CycleRunner::WithTrace( work, || {});
    let     ready = CycleInput { offer: true, completion_visible: true, result_ready: true, reset: false };
    jeeves_assert_eq!( ctx, runner.NextTag(), 1);
    jeeves_assert_eq!( ctx, runner.Step( ready).unwrap(), CycleEvent::Accepted);
    jeeves_assert_eq!( ctx, runner.ActiveTag(), 1);
    jeeves_assert_eq!( ctx, runner.NextTag(), 2);
    jeeves_assert_eq!( ctx, runner.Step( ready).unwrap(), CycleEvent::Failed);
    jeeves_assert_eq!( ctx, runner.Step( ready).unwrap(), CycleEvent::Rejected);
    jeeves_assert_eq!( ctx, runner.RejectedCount(), 1);
    jeeves_assert_eq!( ctx, runner.PublishedCount(), 0);
    jeeves_assert_eq!( ctx, runner.TakeLastError(), Some( "injected slot failure"));
    jeeves_assert_eq!( ctx, runner.Work()._Discards, 1);

    // Retry with the same CycleRunner and verify tag increments and VCD records transfer.
    let     budget = Duration::from_secs( 5);
    let     report = runner.RunUntil( 4, budget, |_| ready, |_, ev| ev == CycleEvent::Published).unwrap();
    jeeves_assert_eq!( ctx, report.stop, RunStop::Condition);
    jeeves_assert_eq!( ctx, runner.AcceptedCount(), 2);
    jeeves_assert_eq!( ctx, runner.PublishedCount(), 1);
    jeeves_assert_eq!( ctx, runner.NextTag(), 3);
    jeeves_assert!( ctx, runner.Waveform().contains( "done_ok"));
    jeeves_assert!( ctx, runner.Waveform().contains( "result_transfer"));

    // RunUntilWithCancel honors CancellationToken immediately before advancing edges.
    let     cancel = CancellationToken::New();
    cancel.Cancel();
    let     stopped = runner.RunUntilWithCancel( 4, budget, Some( &cancel), |_| ready, |_, _| false).unwrap();
    jeeves_assert_eq!( ctx, stopped.stop, RunStop::Cancelled);
    jeeves_assert_eq!( ctx, stopped.edges, 0);

    // Dropping/discarding pending DecoderTokenSlot and cancelled DecoderBatchSlot preserves live state.
    let     mut run = ProjectionFixture();
    let     mut session = run.AllocInference( 6).unwrap();
    session.Prefill( Arr::from( &[K_BOS_TOKEN]), None).unwrap();
    {
        let     mut slot = DecoderTokenSlot::Cpu( &mut session);
        slot.Submit().unwrap();
        slot.Discard();
        jeeves_assert!( ctx, slot.CanSubmit());
    }
    jeeves_assert_eq!( ctx, session.Position(), 1);

    let     cfg = *run.Model().Config();
    let     inputs = Buff::FromDispenser( cfg.batch_size * cfg.context_len, |i| i % 16);
    let     targets = Buff::FromDispenser( inputs.Len(), |i| ( i + 1) % 16);
    {
        let     mut batch = DecoderBatchSlot::WithCancel( &mut run, inputs.Arr(), targets.Arr(), 3, &cancel);
        jeeves_assert_eq!( ctx, batch.Submit().unwrap_err().Kind(), LabyrinthErrorKind::Cancelled);
    }
    jeeves_assert!( ctx, !run.HasStaged());
});

jeeves_test!( Labyrinth, SharedCycleBudgetAndCancellationLeaveCompletionPending, |ctx| {
    use crate::rube::{ CycleError, CycleEvent, CycleInput, CycleRunner, RunStop };

    let     work = RetryableMockWork {
        _ShouldFailFirst: true,
        _Attempt:         0,
        _Pending:         false,
        _ReadyOk:         false,
        _Published:       0,
        _Discards:        0,
    };
    let     mut runner = CycleRunner::WithBudget( work, || {}, 1, true);
    let     drive = CycleInput { offer: true, completion_visible: true, result_ready: true, reset: false };
    jeeves_assert_eq!( ctx, runner.Step( drive), Ok( CycleEvent::Accepted));
    jeeves_assert!( ctx, !runner.SetNextTag( 9));

    let     cancel = CancellationToken::New();
    let     report = runner.RunUntilWithCancel( 1, Duration::from_secs( 5), Some( &cancel), |_| {
        cancel.Cancel();
        return drive;
    }, |_, _| false).unwrap();
    jeeves_assert_eq!( ctx, report.stop, RunStop::Cancelled);
    jeeves_assert_eq!( ctx, report.edges, 0);
    jeeves_assert_eq!( ctx, runner.Step( drive), Err( CycleError::BudgetReached));
    jeeves_assert!( ctx, runner.Work()._Pending);
    jeeves_assert_eq!( ctx, runner.LastError(), None);
    jeeves_assert_eq!( ctx, runner.Tick(), 1);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Labyrinth, PipelineFailureWhileDownstreamStalled, |ctx| {
    use crate::rube::{ CycleEvent, PipelineInput, PipelineRunner };

    let     work = |fail| RetryableMockWork {
        _ShouldFailFirst: fail,
        _Attempt:         0,
        _Pending:         false,
        _ReadyOk:         false,
        _Published:       0,
        _Discards:        0,
    };
    let     mut pipe = PipelineRunner::New( work( true), work( false), || {});
    let     input = PipelineInput { offer_upstream: true, upstream_visible: true, ..PipelineInput::default() };
    let     noHandoff = |_: &mut RetryableMockWork, _: &mut RetryableMockWork| Err( "unexpected handoff");
    let     admitted = pipe.Step( input, noHandoff).unwrap();
    let     failed = pipe.Step( input, noHandoff).unwrap();
    let     diagnostic = pipe.TakeUpstreamError();
    let     retired = pipe.Step( input, noHandoff).unwrap();
    jeeves_assert_eq!( ctx, admitted.downstream, CycleEvent::Accepted);
    jeeves_assert_eq!( ctx, failed.upstream, CycleEvent::Failed);
    jeeves_assert_eq!( ctx, diagnostic, Some( "injected slot failure"));
    jeeves_assert_eq!( ctx, retired.upstream, CycleEvent::Rejected);
    jeeves_assert_eq!( ctx, retired.downstream, CycleEvent::Waiting);
    jeeves_assert_eq!( ctx, pipe.UpstreamRejected(), 1);
    jeeves_assert_eq!( ctx, pipe.Upstream()._Discards, 1);
});

jeeves_test!( Labyrinth, PipelineKarstDecoderOverlapAndBackpressure, |ctx| {
    use crate::karst::KarstFabric;
    use crate::labyrinth::{ DecoderTokenSlot, KarstReadSlot };
    use crate::rube::{ CycleEvent, IStagedWork, PipelineInput, PipelineRunner, RunStop };

    let     model = ProjectionFixture();
    let     words = [u32::from( b't'), u32::from( b'r'), u32::from( b'e')];
    let     addresses = [0x1000u32, 0x1004, 0x1008];
    let     mut reference = model.AllocInference( 6).unwrap();
    reference.Prefill( Arr::from( &[K_BOS_TOKEN, words[0], words[1], words[2]]), None).unwrap();

    let     handoff = |upSlot: &mut KarstReadSlot< '_>, downSlot: &mut DecoderTokenSlot< '_>| {
        if let Some( ( pos, token)) = upSlot.TakePublished()
        {
            let     accepted = downSlot.TrySupplyToken( pos, token)?;
            if !accepted
            {
                return Err( crate::labyrinth::error::LabyrinthError::New(
                    LabyrinthErrorKind::BackendExecution,
                    "Downstream token slot rejected published Karst token",
                ));
            }
        }
        return Ok(());
    };

    let     runPipeline = |overlapped: bool, engine: Option< &CudaOxideEngine>| -> ( u64, Buff< u32>, Buff< f32>, String, String) {
        let     mut fabric = KarstFabric::new();
        Arr::from( &words).USeg().Traverse( |i| {
            fabric.PostHostWrite( 0, addresses[i as usize], words[i as usize]);
        });
        fabric.Advance( 30);

        let     mut session = model.AllocInference( 6).unwrap();
        session.Prefill( Arr::from( &[K_BOS_TOKEN]), None).unwrap();
        let     up = KarstReadSlot::New( &mut fabric, 1, 1, Arr::from( &addresses));
        let     down = match engine
        {
            Some( dev) => DecoderTokenSlot::Cuda( &mut session, dev).unwrap().WithExternalInput(),
            None => DecoderTokenSlot::Cpu( &mut session).WithExternalInput(),
        };
        let     mut pipe = PipelineRunner::WithBudget( up, down, || {}, 512, true);
        let     budget = Duration::from_secs( 10);
        if overlapped
        {
            let     report = pipe.RunUntil(
                512,
                budget,
                None,
                |_| PipelineInput {
                    offer_upstream:          true,
                    upstream_visible:        true,
                    downstream_visible:      true,
                    downstream_result_ready: true,
                    reset:                   false,
                },
                handoff,
                |state, _| state.DownstreamPublished() == words.len() as u32,
            ).unwrap();
            assert_eq!( report.stop, RunStop::Condition);
        }
        else
        {
            while pipe.DownstreamPublished() < words.len() as u32
            {
                let     allowUp = pipe.UpstreamPublished() == pipe.DownstreamPublished()
                    && !pipe.Downstream().CanSubmit();
                pipe.Step(
                    PipelineInput {
                        offer_upstream:          allowUp,
                        upstream_visible:        true,
                        downstream_visible:      true,
                        downstream_result_ready: true,
                        reset:                   false,
                    },
                    handoff,
                ).unwrap();
            }
        }
        let     ticks = pipe.Tick();
        let     upVcd = pipe.UpstreamWaveform().to_string();
        let     downVcd = pipe.DownstreamWaveform().to_string();
        let     tokens = Buff::FromArr( pipe.Downstream().Session().Tokens());
        let     scores = Buff::FromArr( pipe.Downstream().Session().Scores());
        return ( ticks, tokens, scores, upVcd, downVcd);
    };

    let     ( serialTicks, serialToks, serialScores, _, _) = runPipeline( false, None);
    let     ( overlapTicks, overlapToks, overlapScores, upVcd, downVcd) = runPipeline( true, None);
    jeeves_assert!( ctx, overlapTicks < serialTicks);
    jeeves_assert_eq!( ctx, <&[_]>::from( overlapToks.Arr()), <&[_]>::from( reference.Tokens()));
    jeeves_assert_eq!( ctx, <&[_]>::from( serialToks.Arr()), <&[_]>::from( reference.Tokens()));
    jeeves_assert_eq!( ctx, <&[_]>::from( overlapScores.Arr()), <&[_]>::from( serialScores.Arr()));
    reference.Scores().USeg().Traverse( |i| {
        jeeves_assert!( ctx, ApproxEq( overlapScores[i], reference.Scores()[i], 1e-6, 1e-5));
    });
    jeeves_assert!( ctx, crate::rube::vcdio::ParseVcd( &upVcd).is_ok());
    jeeves_assert!( ctx, crate::rube::vcdio::ParseVcd( &downVcd).is_ok());

    if std::env::var( "TRELLIS_CUDA_TEST").as_deref() == Ok( "1")
    {
        let     engine = CudaOxideEngine::New().unwrap();
        let     ( cudaTicks, cudaToks, cudaScores, _, _) = runPipeline( true, Some( &engine));
        jeeves_assert!( ctx, cudaTicks > 0);
        jeeves_assert_eq!( ctx, <&[_]>::from( cudaToks.Arr()), <&[_]>::from( reference.Tokens()));
        reference.Scores().USeg().Traverse( |i| {
            jeeves_assert!( ctx, ApproxEq( cudaScores[i], reference.Scores()[i], 1e-6, 1e-5));
        });
    }

    // Exercise backpressure + dual-slot Reset/Drain without corrupting the last accepted prefix.
    let     mut fabric = KarstFabric::new();
    Arr::from( &words).USeg().Traverse( |i| {
        fabric.PostHostWrite( 0, addresses[i as usize], words[i as usize]);
    });
    fabric.Advance( 30);
    let     mut session = model.AllocInference( 6).unwrap();
    session.Prefill( Arr::from( &[K_BOS_TOKEN]), None).unwrap();
    let     up = KarstReadSlot::New( &mut fabric, 1, 1, Arr::from( &addresses));
    let     down = DecoderTokenSlot::Cpu( &mut session).WithExternalInput();
    let     mut pipe = PipelineRunner::New( up, down, || {});
    let     flow = PipelineInput {
        offer_upstream:          true,
        upstream_visible:        true,
        downstream_visible:      true,
        downstream_result_ready: true,
        reset:                   false,
    };
    // Reset on the edge after handoff, before the decoder admits the supplied token.
    let     handed = pipe.RunUntil( 128, Duration::from_secs( 5), None, |_| flow, handoff,
                                   |_, ev| ev.upstream == CycleEvent::Published).unwrap();
    jeeves_assert_eq!( ctx, handed.stop, RunStop::Condition);
    jeeves_assert_eq!( ctx, pipe.DownstreamAccepted(), 0);
    jeeves_assert!( ctx, pipe.Downstream().CanSubmit());
    pipe.Reset().unwrap();
    let     idle = pipe.Step( PipelineInput::default(), handoff).unwrap();
    jeeves_assert_eq!( ctx, idle.downstream, CycleEvent::Idle);
    jeeves_assert_eq!( ctx, pipe.DownstreamAccepted(), 0);
    jeeves_assert_eq!( ctx, pipe.Downstream().Session().Position(), 1);
    let     rewound = pipe.UpstreamMut().SeekCursor( 0);
    jeeves_assert!( ctx, rewound);

    // Run until token 0 is downstream Pending and token 1 stalls Upstream in Ready (backpressure).
    let     holdDown = PipelineInput { downstream_visible: false, downstream_result_ready: false, ..flow };
    let     bp = pipe.RunUntil( 128, Duration::from_secs( 5), None, |_| holdDown, handoff, |s, _| {
        s.UpstreamIsStalledReady() && s.DownstreamAccepted() == 1 && s.DownstreamPublished() == 0
    }).unwrap();
    jeeves_assert_eq!( ctx, bp.stop, RunStop::Condition);
    jeeves_assert_eq!( ctx, pipe.Downstream().Session().Position(), 1);

    // Reset while downstream is Pending and upstream holds stalled token 1 -> drains both cleanly.
    let     resetStep = pipe.Reset().unwrap();
    jeeves_assert_eq!( ctx, resetStep.downstream, CycleEvent::Reset);
    let     drained = pipe.RunUntil( 128, Duration::from_secs( 5), None, |_| {
        PipelineInput { offer_upstream: false, ..flow }
    }, |_, _| Ok(()), |_, ev| ev.downstream == CycleEvent::Drained).unwrap();
    jeeves_assert_eq!( ctx, drained.stop, RunStop::Condition);
    // Rewind upstream read cursor to the downstream session's last accepted token before retrying.
    let     acceptedPos = pipe.Downstream().Session().Position();
    jeeves_assert_eq!( ctx, acceptedPos, 1);
    let     rewound = pipe.UpstreamMut().SeekCursor( acceptedPos - 1);
    jeeves_assert!( ctx, rewound);
    let     finish = pipe.RunUntil( 256, Duration::from_secs( 5), None, |_| flow, handoff, |s, _| {
        s.Downstream().Session().Position() == 4
    }).unwrap();
    jeeves_assert_eq!( ctx, finish.stop, RunStop::Condition);
    jeeves_assert_eq!( ctx, <&[_]>::from( pipe.Downstream().Session().Tokens()), <&[_]>::from( reference.Tokens()));
    jeeves_assert_eq!( ctx, <&[_]>::from( pipe.Downstream().Session().Scores()), <&[_]>::from( serialScores.Arr()));
    jeeves_println!( ctx, "Karst+Decoder pipeline edges: serial={serialTicks}, overlapped={overlapTicks}");
});

jeeves_test!( Labyrinth, PipelineHeistBatchPrepOverlap, |ctx| {
    use crate::labyrinth::{
        CorpusBatchPrepSlot, DecoderBatchSlot, DecoderPreparedBatchSlot,
    };
    use crate::rube::{ CycleEvent, CycleInput, CycleRunner, PipelineInput, PipelineRunner, RunStop };

    let     corpus = ByteCorpus::DefaultFixture( 32).expect( "fixture corpus");
    let     config = DecoderConfig::FixtureDefault( 4, 0.25);
    let     model = PreparedDecoderModel::Prepare( config).expect( "prepare decoder");
    let     batches = 8u32;
    let     budget = Duration::from_secs( 10);

    // Baseline single-slot serial run via CycleRunner<DecoderBatchSlot>.
    let     mut serialRun = model.AllocInit( 1337).unwrap();
    let     serialStart = std::time::Instant::now();
    let     mut serialCursor = 0u32;
    let     mut batchIn = Buff::FromDispenser( config.batch_size * config.context_len, |_| 0u32);
    let     mut batchTgt = Buff::FromDispenser( config.batch_size * config.context_len, |_| 0u32);
    let     mut serialTicks = 0u64;
    let     readySingle = CycleInput { offer: true, completion_visible: true, result_ready: true, reset: false };
    USeg::FromLen( batches).Traverse( |_| {
        serialCursor = corpus.FillOrderedBatch( false, serialCursor, config.batch_size, batchIn.MutArr(), batchTgt.MutArr()).unwrap();
        let     slot = DecoderBatchSlot::New( &mut serialRun, batchIn.Arr(), batchTgt.Arr(), serialCursor);
        let     mut runner = CycleRunner::New( slot, || {});
        runner.RunUntil( 8, budget, |_| readySingle, |_, ev| ev == CycleEvent::Published).unwrap();
        serialTicks += runner.Tick();
    });
    let     serialElapsed = serialStart.elapsed();

    // Overlapped two-slot run: Upstream Heist worker prepares batch N+1 while Downstream executes batch N.
    let     mut pipeRun = model.AllocInit( 1337).unwrap();
    let     prepSlot = CorpusBatchPrepSlot::New( corpus.clone(), config.batch_size, 0, batches).unwrap();
    let     execBuf = CorpusBatchPrepSlot::MakeExecuteBuffer( &corpus, config.batch_size).unwrap();
    let     mut execSlot = DecoderPreparedBatchSlot::New( &mut pipeRun, execBuf);

    // Verify out-of-order batch rejection on Downstream without corrupting state.
    let     outOfOrder = CorpusBatchPrepSlot::MakeExecuteBuffer( &corpus, config.batch_size)
        .unwrap()
        .WithSeqForTest( 3);
    jeeves_assert_eq!( ctx, execSlot.AcceptBatch( outOfOrder).unwrap_err().Kind(), LabyrinthErrorKind::InvalidDimension);
    jeeves_assert_eq!( ctx, execSlot.ExpectedSeq(), 0);
    let     mut pipe = PipelineRunner::New( prepSlot, execSlot, || {});

    let     pipeStart = std::time::Instant::now();
    let     handoff = |up: &mut CorpusBatchPrepSlot, down: &mut DecoderPreparedBatchSlot< '_>| {
        if let Some( spare) = down.TakeRecycled()
        {
            up.RecycleSpare( spare);
        }
        if let Some( batch) = up.TakePublished()
        {
            down.AcceptBatch( batch)?;
        }
        return Ok(());
    };
    let     flow = PipelineInput {
        offer_upstream:          true,
        upstream_visible:        true,
        downstream_visible:      true,
        downstream_result_ready: true,
        reset:                   false,
    };

    // First run 4 batches cleanly, explicitly exercising backpressure stall before completing batch 4.
    let     holdExec = PipelineInput { downstream_result_ready: false, ..flow };
    let     stalled = pipe.RunUntil( 256, budget, None, |_| holdExec, handoff, |s, _| {
        s.UpstreamIsStalledReady() && s.DownstreamPublished() == 0 && s.Downstream().LastReport().is_none()
    }).unwrap();
    jeeves_assert_eq!( ctx, stalled.stop, RunStop::Condition);

    // Release backpressure, then exercise a mid-run Reset while upstream prepares batch 4 and retry.
    let     half = pipe.RunUntil( 256, budget, None, |_| flow, handoff, |s, _| s.DownstreamPublished() == 4).unwrap();
    jeeves_assert_eq!( ctx, half.stop, RunStop::Condition);
    let     resEv = pipe.Reset().unwrap();
    jeeves_assert_eq!( ctx, resEv.upstream, CycleEvent::Reset);
    let     _ = pipe.RunUntil( 128, budget, None, |_| PipelineInput {
        offer_upstream:          false,
        upstream_visible:        true,
        downstream_visible:      true,
        downstream_result_ready: false,
        reset:                   false,
    }, |_, _| Ok(()), |_, ev| ev.upstream == CycleEvent::Drained || ev.upstream == CycleEvent::Idle).unwrap();
    let     seq = pipe.Downstream().ExpectedSeq();
    let     cur = pipe.Downstream().CommittedCursor();
    jeeves_assert!( ctx, pipe.UpstreamMut().RewindTo( seq, cur));
    let     done = pipe.RunUntil( 512, budget, None, |_| flow, handoff, |s, _| s.DownstreamPublished() == batches).unwrap();
    jeeves_assert_eq!( ctx, done.stop, RunStop::Condition);
    let     pipeElapsed = pipeStart.elapsed();
    let     pipeTicks = pipe.Tick();
    drop( pipe);

    jeeves_assert_eq!( ctx, pipeRun.StepCount(), serialRun.StepCount());
    jeeves_assert_eq!( ctx, pipeRun.Revision(), serialRun.Revision());
    jeeves_assert_eq!( ctx, pipeRun.Cursor(), serialRun.Cursor());
    jeeves_assert_eq!( ctx, pipeRun.RngState(), serialRun.RngState());
    jeeves_assert_eq!( ctx, pipeRun.LastLoss(), serialRun.LastLoss());
    jeeves_assert_eq!( ctx, <&[_]>::from( pipeRun.Params()), <&[_]>::from( serialRun.Params()));
    jeeves_println!(
        ctx,
        "Eight batches: serial {} ticks ({:?}), pipeline with stall and reset {} ticks ({:?})",
        serialTicks,
        serialElapsed,
        pipeTicks,
        pipeElapsed
    );

    // Compare uninterrupted schedules with the same initial model and ordered corpus windows.
    // Both timers include their batch buffers. The pipeline timer includes worker startup and join.
    let     mut cleanRun = model.AllocInit( 1337).unwrap();
    let     cleanStart = std::time::Instant::now();
    let     spare = CorpusBatchPrepSlot::MakeExecuteBuffer( &corpus, config.batch_size).unwrap();
    let     prep = CorpusBatchPrepSlot::New( corpus, config.batch_size, 0, batches).unwrap();
    let     exec = DecoderPreparedBatchSlot::New( &mut cleanRun, spare);
    let     mut clean = PipelineRunner::New( prep, exec, || {});
    let     finished = clean.RunUntil( 100_000, budget, None, |_| flow, handoff,
                                      |r, _| r.DownstreamPublished() == batches).unwrap();
    let     cleanTicks = clean.Tick();
    drop( clean);
    let     cleanElapsed = cleanStart.elapsed();
    jeeves_assert_eq!( ctx, finished.stop, RunStop::Condition);
    jeeves_assert_eq!( ctx, cleanRun.StepCount(), serialRun.StepCount());
    jeeves_assert_eq!( ctx, cleanRun.Cursor(), serialRun.Cursor());
    jeeves_assert_eq!( ctx, cleanRun.RngState(), serialRun.RngState());
    jeeves_assert_eq!( ctx, cleanRun.LastLoss(), serialRun.LastLoss());
    jeeves_assert_eq!( ctx, <&[_]>::from( cleanRun.Params()), <&[_]>::from( serialRun.Params()));
    jeeves_println!( ctx, "Uninterrupted eight-batch schedules: serial {:?}, pipeline {:?} ({} ticks)",
                     serialElapsed, cleanElapsed, cleanTicks);
});

// Compute the largest elementwise absolute difference
fn  MaxAbsDiffArr( a: Arr< '_, f32>, b: Arr< '_, f32>) -> f32
{
    let     mut maxDiff = 0.0f32;
    USeg::FromLen( a.Len()).Traverse( |i| {
        let     diff = ( a[i] - b[i]).abs();
        if diff.is_nan() || diff > maxDiff
        {
            maxDiff = diff;
        }
    });
    return maxDiff;
}

#[cfg(feature = "gpu-wgpu")]
jeeves_test!( Labyrinth, GpuDecoderKernelParityCudaAndWgpu, |ctx| {
    use crate::labyrinth::{ CudaDecoderTrainingSession, WgpuDecoderTrainingSession };

    let     corpus = ByteCorpus::DefaultFixture( 16).expect( "fixture corpus");
    let     config = DecoderConfig {
        vocab_size:     K_BYTE_VOCAB_SIZE,
        context_len:    16,
        model_width:    32,
        num_heads:      2,
        num_layers:     2,
        ffn_width:      128,
        batch_size:     2,
        learning_rate:  0.15,
        layer_norm_eps: crate::labyrinth::K_DEFAULT_LAYER_NORM_EPS,
    };
    let     model = PreparedDecoderModel::Prepare( config).expect( "prepare 2-layer decoder");
    let     mut cpuRun = model.AllocInit( 2026).expect( "alloc cpu decoder");

    let     totalToks = config.batch_size * config.context_len;
    let     mut tok0 = Buff::FromDispenser( totalToks, |_| 0u32);
    let     mut tgt0 = Buff::FromDispenser( totalToks, |_| 0u32);
    let     c0 = corpus.FillOrderedBatch( false, 0, config.batch_size, tok0.MutArr(), tgt0.MutArr()).unwrap();
    let     mut tok1 = Buff::FromDispenser( totalToks, |_| 0u32);
    let     mut tgt1 = Buff::FromDispenser( totalToks, |_| 0u32);
    let     c1 = corpus.FillOrderedBatch( false, c0, config.batch_size, tok1.MutArr(), tgt1.MutArr()).unwrap();

    let     cpuLogitsInit = Buff::FromArr(
        cpuRun.ForwardLogits( tok0.Arr(), config.batch_size, config.context_len).unwrap(),
    );

    let     cpuRef = {
        let     mut r = model.AllocInit( 2026).unwrap();
        let     rep0 = r.StepBatch( tok0.Arr(), tgt0.Arr(), c0, None).unwrap();
        let     grad0 = Buff::FromArr( r.Grad());
        let     rep1 = r.StepBatch( tok1.Arr(), tgt1.Arr(), c1, None).unwrap();
        ( rep0, grad0, rep1, Buff::FromArr( r.Params()))
    };

    if std::env::var( "TRELLIS_CUDA_TEST").as_deref() == Ok( "1")
    {
        let     engine = CudaOxideEngine::New().expect( "CUDA required when TRELLIS_CUDA_TEST=1");
        let     mut cuda = CudaDecoderTrainingSession::NewFromRun( &engine, &cpuRun).unwrap();

        let     cudaLogits = cuda.ForwardLogits( tok0.Arr(), config.batch_size, config.context_len).unwrap();
        let     logitDiff = MaxAbsDiffArr( cudaLogits.Arr(), cpuLogitsInit.Arr());
        jeeves_assert!( ctx, logitDiff < 2.0e-4, "CUDA forward logits max diff={logitDiff}");

        let     rep0 = cuda.TrainStep( tok0.Arr(), tgt0.Arr(), config.batch_size, config.context_len, c0, None).unwrap();
        let     cudaGrad0 = cuda.ExportGrad().unwrap();
        let     gradDiff = MaxAbsDiffArr( cudaGrad0.Arr(), cpuRef.1.Arr());
        let     lossDiff0 = ( rep0.loss - cpuRef.0.loss).abs();
        jeeves_assert!( ctx, gradDiff < 2.0e-4, "CUDA step-0 grad max diff={gradDiff}");
        jeeves_assert!( ctx, lossDiff0 < 2.0e-4, "CUDA step-0 loss diff={lossDiff0}");
        jeeves_assert_eq!( ctx, rep0.valid_tokens, cpuRef.0.valid_tokens);

        let     rep1 = cuda.TrainStep( tok1.Arr(), tgt1.Arr(), config.batch_size, config.context_len, c1, None).unwrap();
        let     lossDiff1 = ( rep1.loss - cpuRef.2.loss).abs();
        let     cudaParams = cuda.ExportParams().unwrap();
        let     paramDiff = MaxAbsDiffArr( cudaParams.Arr(), cpuRef.3.Arr());
        jeeves_assert!( ctx, lossDiff1 < 2.0e-4, "CUDA step-1 loss diff={lossDiff1}");
        jeeves_assert!( ctx, paramDiff < 2.0e-4, "CUDA 2-step param max diff={paramDiff}");

        // Device-side non-finite gradient detection must reject candidate update and preserve live params.
        let     nonFinite = cuda.ProbeDeviceNonFiniteSgdRejectsCandidate();
        jeeves_assert_eq!( ctx, nonFinite.unwrap_err().Kind(), LabyrinthErrorKind::NonFiniteValue);
        let     afterOverflow = cuda.ExportParams().unwrap();
        jeeves_assert_eq!( ctx, <&[_]>::from( afterOverflow.Arr()), <&[_]>::from( cudaParams.Arr()));
        jeeves_assert_eq!( ctx, cuda.Telemetry().step_count, 2);
        jeeves_println!( ctx, "CUDA decoder parity OK: logitsDiff={logitDiff:.2e}, gradDiff={gradDiff:.2e}, paramDiff={paramDiff:.2e}");
    }

    if std::env::var( "TRELLIS_GPU_TEST").as_deref() == Ok( "1")
    {
        let     engine = WgpuComputeEngine::New().expect( "WGPU required when TRELLIS_GPU_TEST=1");
        let     mut wgpuSess = WgpuDecoderTrainingSession::NewFromRun( &engine, &cpuRun).unwrap();

        let     wgpuLogits = wgpuSess.ForwardLogits( tok0.Arr(), config.batch_size, config.context_len).unwrap();
        let     logitDiff = MaxAbsDiffArr( wgpuLogits.Arr(), cpuLogitsInit.Arr());
        jeeves_assert!( ctx, logitDiff < 2.0e-4, "WGPU forward logits max diff={logitDiff}");

        let     rep0 = wgpuSess.TrainStep( tok0.Arr(), tgt0.Arr(), config.batch_size, config.context_len, c0, None).unwrap();
        let     wgpuGrad0 = wgpuSess.ExportGrad().unwrap();
        let     gradDiff = MaxAbsDiffArr( wgpuGrad0.Arr(), cpuRef.1.Arr());
        let     lossDiff0 = ( rep0.loss - cpuRef.0.loss).abs();
        jeeves_assert!( ctx, gradDiff < 2.0e-4, "WGPU step-0 grad max diff={gradDiff}");
        jeeves_assert!( ctx, lossDiff0 < 2.0e-4, "WGPU step-0 loss diff={lossDiff0}");

        let     rep1 = wgpuSess.TrainStep( tok1.Arr(), tgt1.Arr(), config.batch_size, config.context_len, c1, None).unwrap();
        let     lossDiff1 = ( rep1.loss - cpuRef.2.loss).abs();
        let     wgpuParams = wgpuSess.ExportParams().unwrap();
        let     paramDiff = MaxAbsDiffArr( wgpuParams.Arr(), cpuRef.3.Arr());
        jeeves_assert!( ctx, lossDiff1 < 2.0e-4, "WGPU step-1 loss diff={lossDiff1}");
        jeeves_assert!( ctx, paramDiff < 2.0e-4, "WGPU 2-step param max diff={paramDiff}");

        let     nonFinite = wgpuSess.ProbeDeviceNonFiniteSgdRejectsCandidate();
        jeeves_assert_eq!( ctx, nonFinite.unwrap_err().Kind(), LabyrinthErrorKind::NonFiniteValue);
        let     afterOverflow = wgpuSess.ExportParams().unwrap();
        jeeves_assert_eq!( ctx, <&[_]>::from( afterOverflow.Arr()), <&[_]>::from( wgpuParams.Arr()));
        jeeves_assert_eq!( ctx, wgpuSess.Telemetry().step_count, 2);
        jeeves_println!( ctx, "WGPU decoder parity OK: logitsDiff={logitDiff:.2e}, gradDiff={gradDiff:.2e}, paramDiff={paramDiff:.2e}");
    }
});

#[cfg(feature = "gpu-wgpu")]
jeeves_test!( Labyrinth, GpuDecoderKvCacheParityCudaAndWgpu, |ctx| {
    use crate::labyrinth::{
        CudaDecoderInferenceSession, WgpuDecoderInferenceSession,
    };

    let     config = DecoderConfig {
        vocab_size:     K_BYTE_VOCAB_SIZE,
        context_len:    24,
        model_width:    32,
        num_heads:      2,
        num_layers:     2,
        ffn_width:      128,
        batch_size:     1,
        learning_rate:  0.1,
        layer_norm_eps: crate::labyrinth::K_DEFAULT_LAYER_NORM_EPS,
    };
    let     model = PreparedDecoderModel::Prepare( config).unwrap();
    let     run = model.AllocInit( 9001).unwrap();
    let     prompt = [K_BOS_TOKEN, b'T' as u32, b'r' as u32, b'e' as u32, b'l' as u32];
    let     genSteps = 6u32;

    let     mut cpuInf = run.AllocInference( 24).unwrap();
    cpuInf.Prefill( Arr::from( &prompt), None).unwrap();
    let     _ = cpuInf.Generate( GenerationRequest {
        request_id:     1,
        max_new_tokens: genSteps,
        context_limit:  24,
    }, None).unwrap();

    let     mut checkRun = model.AllocInit( 9001).unwrap();
    let     cpuAllLogits = Buff::FromArr(
        checkRun.ForwardLogits( cpuInf.Tokens(), 1, cpuInf.Tokens().Len()).unwrap(),
    );
    let     v = config.vocab_size;
    let     lastRowStart = ( cpuInf.Tokens().Len() - 1) * v;
    let     cpuLastLogits = cpuAllLogits.Arr().Slice( lastRowStart, v);

    if std::env::var( "TRELLIS_CUDA_TEST").as_deref() == Ok( "1")
    {
        let     engine = CudaOxideEngine::New().expect( "CUDA required");
        let     mut cudaInf = CudaDecoderInferenceSession::NewFromRun( &engine, &run).unwrap();
        let     mut next = cudaInf.PrefillSync( Arr::from( &prompt)).unwrap();
        USeg::FromLen( genSteps).Traverse( |_| {
            next = cudaInf.StepTokenSync( next).unwrap();
        });
        let     logitsDiff = MaxAbsDiffArr( cudaInf.LastLogits(), cpuLastLogits);
        jeeves_assert_eq!( ctx, cudaInf.CommittedLen(), cpuInf.Tokens().Len());
        jeeves_assert_eq!( ctx, <&[_]>::from( cudaInf.Tokens()), <&[_]>::from( cpuInf.Tokens()));
        jeeves_assert!( ctx, logitsDiff < 2.0e-4, "CUDA KV logits diff={logitsDiff}");
        jeeves_println!( ctx, "CUDA KV-cache inference parity OK ({} tokens, logitsDiff={logitsDiff:.2e})", cudaInf.CommittedLen());
    }

    if std::env::var( "TRELLIS_GPU_TEST").as_deref() == Ok( "1")
    {
        let     engine = WgpuComputeEngine::New().expect( "WGPU required");
        let     mut wgpuInf = WgpuDecoderInferenceSession::NewFromRun( &engine, &run).unwrap();
        let     mut next = wgpuInf.PrefillSync( Arr::from( &prompt)).unwrap();
        USeg::FromLen( genSteps).Traverse( |_| {
            next = wgpuInf.StepTokenSync( next).unwrap();
        });
        let     logitsDiff = MaxAbsDiffArr( wgpuInf.LastLogits(), cpuLastLogits);
        jeeves_assert_eq!( ctx, wgpuInf.CommittedLen(), cpuInf.Tokens().Len());
        jeeves_assert_eq!( ctx, <&[_]>::from( wgpuInf.Tokens()), <&[_]>::from( cpuInf.Tokens()));
        jeeves_assert!( ctx, logitsDiff < 2.0e-4, "WGPU KV logits diff={logitsDiff}");
        jeeves_println!( ctx, "WGPU KV-cache inference parity OK ({} tokens, logitsDiff={logitsDiff:.2e})", wgpuInf.CommittedLen());
    }
});

/// Work-slot fixture that reports failure after command admission.
#[cfg(feature = "gpu-wgpu")]
struct FailAfterAdmission
{
    _Clocked: bool,
}

#[cfg(feature = "gpu-wgpu")]
impl crate::rube::ICycleModel for FailAfterAdmission
{
    type Error = &'static str;

    // Advance the model by one simulation cycle
    fn  AdvanceCycle( &mut self) -> Result< (), Self::Error>
    {
        if self._Clocked { return Err( "companion stopped"); }
        self._Clocked = true;
        return Ok(());
    }
}

// Fault pending decoder work
#[cfg(feature = "gpu-wgpu")]
fn  FaultPendingDecoderWork< W: crate::rube::IStagedWork>( slot: W) -> bool
{
    use crate::rube::{ CycleError, CycleEvent, CycleInput, CycleRunner };

    let     mut runner = CycleRunner::New( slot, FailAfterAdmission { _Clocked: false });
    let     offer = CycleInput { offer: true, ..CycleInput::default() };
    let     admitted = runner.Step( offer);
    let     fault = runner.Step( CycleInput::default());
    let     stopped = runner.Step( offer);
    return matches!( admitted, Ok( CycleEvent::Accepted))
        && matches!( fault, Err( CycleError::Model( "companion stopped")))
        && matches!( stopped, Err( CycleError::Faulted))
        && runner.PublishedCount() == 0 && runner.Work().CanSubmit();
}

#[cfg(feature = "gpu-wgpu")]
jeeves_test!( Labyrinth, GpuDecoderCycleRunnerAndCancellation, |ctx| {
    use crate::labyrinth::{
        CudaDecoderBatchSlot, CudaDecoderInferenceSession, CudaDecoderTokenSlot,
        CudaDecoderTrainingSession, WgpuDecoderBatchSlot, WgpuDecoderInferenceSession,
        WgpuDecoderTokenSlot, WgpuDecoderTrainingSession,
    };
    use crate::rube::{ CycleEvent, CycleInput, CycleRunner, RunStop };

    let     corpus = ByteCorpus::DefaultFixture( 32).unwrap();
    let     config = DecoderConfig::FixtureDefault( 2, 0.2);
    let     model = PreparedDecoderModel::Prepare( config).unwrap();
    let     run = model.AllocInit( 777).unwrap();
    let     totalToks = config.batch_size * config.context_len;
    let     mut tok = Buff::FromDispenser( totalToks, |_| 0u32);
    let     mut tgt = Buff::FromDispenser( totalToks, |_| 0u32);
    let     c1 = corpus.FillOrderedBatch( false, 0, config.batch_size, tok.MutArr(), tgt.MutArr()).unwrap();
    let     budget = Duration::from_secs( 10);
    let     ready = CycleInput { offer: true, completion_visible: true, result_ready: true, reset: false };
    let     drainReady = |_| {
        std::thread::sleep( Duration::from_micros( 250));
        return CycleInput {
            offer: false, completion_visible: true, result_ready: false, reset: false,
        };
    };
    let     pacedReady = |tick| {
        if tick > 0
        {
            std::thread::sleep( Duration::from_micros( 250));
        }
        return ready;
    };

    if std::env::var( "TRELLIS_CUDA_TEST").as_deref() == Ok( "1")
    {
        let     engine = CudaOxideEngine::New().unwrap();
        let     mut sess = CudaDecoderTrainingSession::NewFromRun( &engine, &run).unwrap();
        let     initParams = sess.ExportParams().unwrap();

        // 1. Mid-flight Reset while Pending preserves live GPU params cleanly.
        let     slot = CudaDecoderBatchSlot::New( &mut sess, tok.Arr(), tgt.Arr(), c1);
        let     mut runner = CycleRunner::New( slot, || {});
        let     held = runner.RunUntil( 8, budget, |_| CycleInput {
            offer: true, completion_visible: false, result_ready: true, reset: false,
        }, |_, ev| ev == CycleEvent::Accepted).unwrap();
        jeeves_assert_eq!( ctx, held.stop, RunStop::Condition);
        runner.Reset().unwrap();
        let     drained = runner.RunUntil( 4000, budget, drainReady, |_, ev| ev == CycleEvent::Drained || ev == CycleEvent::Idle).unwrap();
        jeeves_assert_eq!( ctx, drained.stop, RunStop::Condition);
        drop( runner);
        jeeves_assert_eq!( ctx, sess.Telemetry().step_count, 0);
        let     faulted = FaultPendingDecoderWork( CudaDecoderBatchSlot::New( &mut sess, tok.Arr(), tgt.Arr(), c1));
        jeeves_assert!( ctx, faulted);
        jeeves_assert_eq!( ctx, sess.Telemetry().step_count, 0);
        let     afterParams = sess.ExportParams().unwrap();
        jeeves_assert_eq!( ctx, <&[_]>::from( afterParams.Arr()), <&[_]>::from( initParams.Arr()));

        // 2. Clean CycleRunner step commits on device.
        let     slot2 = CudaDecoderBatchSlot::New( &mut sess, tok.Arr(), tgt.Arr(), c1);
        let     mut runner2 = CycleRunner::New( slot2, || {});
        let     done = runner2.RunUntil( 4000, budget, pacedReady, |_, ev| ev == CycleEvent::Published).unwrap();
        jeeves_assert_eq!( ctx, done.stop, RunStop::Condition);
        drop( runner2);
        jeeves_assert_eq!( ctx, sess.Telemetry().step_count, 1);

        // 3. Token slot cancellation + publish on CycleRunner.
        let     mut inf = CudaDecoderInferenceSession::NewFromRun( &engine, &run).unwrap();
        let     _ = inf.StepTokenSync( K_BOS_TOKEN).unwrap();
        let     tokSlot = CudaDecoderTokenSlot::New( &mut inf, b'A' as u32);
        let     mut tokRunner = CycleRunner::New( tokSlot, || {});
        tokRunner.RunUntil( 8, budget, |_| CycleInput {
            offer: true, completion_visible: false, result_ready: true, reset: false,
        }, |_, ev| ev == CycleEvent::Accepted).unwrap();
        tokRunner.Reset().unwrap();
        tokRunner.RunUntil( 4000, budget, drainReady, |_, ev| ev == CycleEvent::Drained || ev == CycleEvent::Idle).unwrap();
        drop( tokRunner);
        jeeves_assert_eq!( ctx, inf.CommittedLen(), 1);
        let     faulted = FaultPendingDecoderWork( CudaDecoderTokenSlot::New( &mut inf, u32::from( b'A')));
        jeeves_assert!( ctx, faulted);
        jeeves_assert_eq!( ctx, inf.CommittedLen(), 1);
        inf.StepTokenSync( u32::from( b'B')).unwrap();
        jeeves_assert_eq!( ctx, <&[_]>::from( inf.Tokens()), &[K_BOS_TOKEN, u32::from( b'B')]);
    }

    if std::env::var( "TRELLIS_GPU_TEST").as_deref() == Ok( "1")
    {
        let     engine = WgpuComputeEngine::New().unwrap();
        let     mut sess = WgpuDecoderTrainingSession::NewFromRun( &engine, &run).unwrap();
        let     initParams = sess.ExportParams().unwrap();

        let     slot = WgpuDecoderBatchSlot::New( &mut sess, tok.Arr(), tgt.Arr(), c1);
        let     mut runner = CycleRunner::New( slot, || {});
        runner.RunUntil( 8, budget, |_| CycleInput {
            offer: true, completion_visible: false, result_ready: true, reset: false,
        }, |_, ev| ev == CycleEvent::Accepted).unwrap();
        runner.Reset().unwrap();
        let     drained = runner.RunUntil( 4000, budget, drainReady, |_, ev| ev == CycleEvent::Drained || ev == CycleEvent::Idle).unwrap();
        jeeves_assert_eq!( ctx, drained.stop, RunStop::Condition);
        drop( runner);
        jeeves_assert_eq!( ctx, sess.Telemetry().step_count, 0);
        let     faulted = FaultPendingDecoderWork( WgpuDecoderBatchSlot::New( &mut sess, tok.Arr(), tgt.Arr(), c1));
        jeeves_assert!( ctx, faulted);
        jeeves_assert!( ctx, engine.Device().poll( wgpu::PollType::Poll).unwrap().is_queue_empty());
        jeeves_assert_eq!( ctx, sess.Telemetry().step_count, 0);
        let     afterWgpu = sess.ExportParams().unwrap();
        jeeves_assert_eq!( ctx, <&[_]>::from( afterWgpu.Arr()), <&[_]>::from( initParams.Arr()));

        let     slot2 = WgpuDecoderBatchSlot::New( &mut sess, tok.Arr(), tgt.Arr(), c1);
        let     mut runner2 = CycleRunner::New( slot2, || {});
        let     done = runner2.RunUntil( 4000, budget, pacedReady, |_, ev| ev == CycleEvent::Published).unwrap();
        jeeves_assert_eq!( ctx, done.stop, RunStop::Condition);
        drop( runner2);
        jeeves_assert_eq!( ctx, sess.Telemetry().step_count, 1);

        let     mut inf = WgpuDecoderInferenceSession::NewFromRun( &engine, &run).unwrap();
        let     _ = inf.StepTokenSync( K_BOS_TOKEN).unwrap();
        let     tokSlot = WgpuDecoderTokenSlot::New( &mut inf, b'B' as u32);
        let     mut tokRunner = CycleRunner::New( tokSlot, || {});
        tokRunner.RunUntil( 8, budget, |_| CycleInput {
            offer: true, completion_visible: false, result_ready: true, reset: false,
        }, |_, ev| ev == CycleEvent::Accepted).unwrap();
        tokRunner.Reset().unwrap();
        tokRunner.RunUntil( 4000, budget, drainReady, |_, ev| ev == CycleEvent::Drained || ev == CycleEvent::Idle).unwrap();
        drop( tokRunner);
        jeeves_assert_eq!( ctx, inf.CommittedLen(), 1);
        let     faulted = FaultPendingDecoderWork( WgpuDecoderTokenSlot::New( &mut inf, u32::from( b'B')));
        jeeves_assert!( ctx, faulted);
        jeeves_assert_eq!( ctx, inf.CommittedLen(), 1);
        inf.StepTokenSync( u32::from( b'A')).unwrap();
        jeeves_assert_eq!( ctx, <&[_]>::from( inf.Tokens()), &[K_BOS_TOKEN, u32::from( b'A')]);
    }
});

#[cfg(feature = "gpu-wgpu")]
jeeves_test!( Labyrinth, GpuDecoderThroughputAndTelemetry, |ctx| {
    use crate::labyrinth::{ CudaDecoderTrainingSession, WgpuDecoderTrainingSession };

    let     corpus = ByteCorpus::DefaultFixture( 32).unwrap();
    let     config = DecoderConfig {
        vocab_size:     K_BYTE_VOCAB_SIZE,
        context_len:    32,
        model_width:    64,
        num_heads:      4,
        num_layers:     2,
        ffn_width:      256,
        batch_size:     8,
        learning_rate:  0.1,
        layer_norm_eps: crate::labyrinth::K_DEFAULT_LAYER_NORM_EPS,
    };
    let     model = PreparedDecoderModel::Prepare( config).unwrap();
    let     steps = 4u32;
    let     totalToks = config.batch_size * config.context_len;
    let     mut inputs = Buff::FromDispenser( steps * totalToks, |_| 0u32);
    let     mut targets = Buff::FromDispenser( steps * totalToks, |_| 0u32);
    let     mut cur = 0u32;
    USeg::FromLen( steps).Traverse( |s| {
        let     off = s * totalToks;
        let     mut iMut = inputs.MutArr();
        let     mut tMut = targets.MutArr();
        cur = corpus.FillOrderedBatch( false, cur, config.batch_size, iMut.Slice( off, totalToks), tMut.Slice( off, totalToks)).unwrap();
    });

    let     mut cpuRun = model.AllocInit( 42).unwrap();
    let     cpuStart = std::time::Instant::now();
    let     mut cpuLoss = 0.0f32;
    USeg::FromLen( steps).Traverse( |s| {
        let     off = s * totalToks;
        let     rep = cpuRun.StepBatch( inputs.Arr().Slice( off, totalToks), targets.Arr().Slice( off, totalToks), cur, None).unwrap();
        cpuLoss = rep.loss;
    });
    let     cpuElapsed = cpuStart.elapsed();

    let     initRun = model.AllocInit( 42).unwrap();
    let     mut summary = format!(
        "Decoder benchmark (B={}, T={}, D={}, L={}, steps={}): CPU={:.2} ms (loss={:.4})",
        config.batch_size, config.context_len, config.model_width, config.num_layers, steps,
        cpuElapsed.as_secs_f64() * 1000.0, cpuLoss
    );

    if std::env::var( "TRELLIS_GPU_TEST").as_deref() == Ok( "1")
    {
        let     engine = WgpuComputeEngine::New().unwrap();
        let     mut sess = WgpuDecoderTrainingSession::NewFromRun( &engine, &initRun).unwrap();
        let     t0 = sess.Telemetry();
        let     start = std::time::Instant::now();
        let     mut loss = 0.0f32;
        USeg::FromLen( steps).Traverse( |s| {
            let     off = s * totalToks;
            let     rep = sess.TrainStep(
                inputs.Arr().Slice( off, totalToks),
                targets.Arr().Slice( off, totalToks),
                config.batch_size,
                config.context_len,
                cur,
                None,
            ).unwrap();
            loss = rep.loss;
        });
        let     elapsed = start.elapsed();
        let     t1 = sess.Telemetry();
        let     perStepDtoH = ( t1.device_to_host_bytes - t0.device_to_host_bytes) / ( steps as u64);
        jeeves_assert_eq!( ctx, perStepDtoH, 16);
        jeeves_assert!( ctx, ( loss - cpuLoss).abs() < 5.0e-4, "WGPU bench loss {loss} vs CPU {cpuLoss}");
        summary.push_str( &format!(
            " | WGPU={:.2} ms (loss={:.4}, res={} KB, DtoH/step={} B)",
            elapsed.as_secs_f64() * 1000.0,
            loss,
            t1.resident_device_bytes / 1024,
            perStepDtoH
        ));
    }

    if std::env::var( "TRELLIS_CUDA_TEST").as_deref() == Ok( "1")
    {
        let     engine = CudaOxideEngine::New().unwrap();
        let     mut sess = CudaDecoderTrainingSession::NewFromRun( &engine, &initRun).unwrap();
        let     t0 = sess.Telemetry();
        let     start = std::time::Instant::now();
        let     mut loss = 0.0f32;
        USeg::FromLen( steps).Traverse( |s| {
            let     off = s * totalToks;
            let     rep = sess.TrainStep(
                inputs.Arr().Slice( off, totalToks),
                targets.Arr().Slice( off, totalToks),
                config.batch_size,
                config.context_len,
                cur,
                None,
            ).unwrap();
            loss = rep.loss;
        });
        let     elapsed = start.elapsed();
        let     t1 = sess.Telemetry();
        let     perStepDtoH = ( t1.device_to_host_bytes - t0.device_to_host_bytes) / ( steps as u64);
        jeeves_assert_eq!( ctx, perStepDtoH, 16);
        jeeves_assert!( ctx, ( loss - cpuLoss).abs() < 5.0e-4, "CUDA bench loss {loss} vs CPU {cpuLoss}");
        summary.push_str( &format!(
            " | CUDA={:.2} ms (loss={:.4}, res={} KB, DtoH/step={} B)",
            elapsed.as_secs_f64() * 1000.0,
            loss,
            t1.resident_device_bytes / 1024,
            perStepDtoH
        ));
    }

    jeeves_println!( ctx, "{}", summary);
});

#[cfg(feature = "gpu-wgpu")]
jeeves_test!( Labyrinth, PipelineHeistGpuTrainingOverlap, |ctx| {
    use crate::labyrinth::{
        CorpusBatchPrepSlot, CudaDecoderPreparedBatchSlot, CudaDecoderTrainingSession,
        WgpuDecoderPreparedBatchSlot, WgpuDecoderTrainingSession,
    };
    use crate::rube::{ CycleEvent, PipelineInput, PipelineRunner, RunStop };

    let     corpus = ByteCorpus::DefaultFixture( 32).unwrap();
    let     config = DecoderConfig::FixtureDefault( 4, 0.2);
    let     model = PreparedDecoderModel::Prepare( config).unwrap();
    let     batches = 8u32;
    let     budget = Duration::from_secs( 15);
    let     flow = PipelineInput {
        offer_upstream:          true,
        upstream_visible:        true,
        downstream_visible:      true,
        downstream_result_ready: true,
        reset:                   false,
    };

    // CPU serial reference for exact 8-batch parity.
    let     mut cpuRefRun = model.AllocInit( 1337).unwrap();
    let     mut batchIn = Buff::FromDispenser( config.batch_size * config.context_len, |_| 0u32);
    let     mut batchTgt = Buff::FromDispenser( config.batch_size * config.context_len, |_| 0u32);
    let     mut refCursor = 0u32;
    USeg::FromLen( batches).Traverse( |_| {
        refCursor = corpus.FillOrderedBatch( false, refCursor, config.batch_size, batchIn.MutArr(), batchTgt.MutArr()).unwrap();
        let     _ = cpuRefRun.StepBatch( batchIn.Arr(), batchTgt.Arr(), refCursor, None).unwrap();
    });

    let     handoffCuda = |up: &mut CorpusBatchPrepSlot, down: &mut CudaDecoderPreparedBatchSlot< '_, '_>| {
        if let Some( spare) = down.TakeRecycled()
        {
            up.RecycleSpare( spare);
        }
        if let Some( batch) = up.TakePublished()
        {
            down.AcceptBatch( batch)?;
        }
        return Ok( ());
    };

    if std::env::var( "TRELLIS_CUDA_TEST").as_deref() == Ok( "1")
    {
        let     engine = CudaOxideEngine::New().unwrap();
        let     initRun = model.AllocInit( 1337).unwrap();
        let     mut sess = CudaDecoderTrainingSession::NewFromRun( &engine, &initRun).unwrap();
        let     prepSlot = CorpusBatchPrepSlot::New( corpus.clone(), config.batch_size, 0, batches).unwrap();
        let     execBuf = CorpusBatchPrepSlot::MakeExecuteBuffer( &corpus, config.batch_size).unwrap();
        let     execSlot = CudaDecoderPreparedBatchSlot::New( &mut sess, execBuf);
        let     mut pipe = PipelineRunner::New( prepSlot, execSlot, || {});

        let     hold = PipelineInput { downstream_result_ready: false, ..flow };
        let     stalled = pipe.RunUntil( 4096, budget, None, |t| {
            if t > 0 { std::thread::sleep( Duration::from_micros( 100)); }
            return hold;
        }, handoffCuda, |s, _| s.UpstreamIsStalledReady() && s.DownstreamPublished() == 0).unwrap();
        jeeves_assert_eq!( ctx, stalled.stop, RunStop::Condition);

        let     half = pipe.RunUntil( 4096, budget, None, |t| {
            if t > 0 { std::thread::sleep( Duration::from_micros( 100)); }
            return flow;
        }, handoffCuda, |s, _| s.DownstreamPublished() == 4).unwrap();
        jeeves_assert_eq!( ctx, half.stop, RunStop::Condition);
        let     _ = pipe.Reset().unwrap();
        let     drainIn = PipelineInput {
            offer_upstream:          false,
            upstream_visible:        true,
            downstream_visible:      true,
            downstream_result_ready: false,
            reset:                   false,
        };
        let     _ = pipe.RunUntil( 4096, budget, None, |t| {
            if t > 0 { std::thread::sleep( Duration::from_micros( 100)); }
            return drainIn;
        }, |_, _| Ok( ()), |_, ev| ev.upstream == CycleEvent::Drained || ev.upstream == CycleEvent::Idle).unwrap();
        let     seq = pipe.Downstream().ExpectedSeq();
        let     cur = pipe.Downstream().CommittedCursor();
        jeeves_assert!( ctx, pipe.UpstreamMut().RewindTo( seq, cur));

        let     done = pipe.RunUntil( 8192, budget, None, |t| {
            if t > 0 { std::thread::sleep( Duration::from_micros( 100)); }
            return flow;
        }, handoffCuda, |s, _| s.DownstreamPublished() == batches).unwrap();
        jeeves_assert_eq!( ctx, done.stop, RunStop::Condition);
        drop( pipe);

        let     tel = sess.Telemetry();
        let     cudaParams = sess.ExportParams().unwrap();
        let     paramDiff = MaxAbsDiffArr( cudaParams.Arr(), cpuRefRun.Params());
        jeeves_assert_eq!( ctx, tel.step_count, batches as u64);
        jeeves_assert_eq!( ctx, tel.cursor, cpuRefRun.Cursor());
        jeeves_assert!( ctx, ( tel.last_loss - cpuRefRun.LastLoss()).abs() < 2.0e-4);
        jeeves_assert!( ctx, paramDiff < 2.0e-4, "CUDA Heist pipeline paramDiff={paramDiff}");
        jeeves_println!( ctx, "Heist+CUDA 8-batch pipeline parity OK: loss={:.4}, paramDiff={paramDiff:.2e}", tel.last_loss);
    }

    let     handoffWgpu = |up: &mut CorpusBatchPrepSlot, down: &mut WgpuDecoderPreparedBatchSlot< '_, '_>| {
        if let Some( spare) = down.TakeRecycled()
        {
            up.RecycleSpare( spare);
        }
        if let Some( batch) = up.TakePublished()
        {
            down.AcceptBatch( batch)?;
        }
        return Ok( ());
    };

    if std::env::var( "TRELLIS_GPU_TEST").as_deref() == Ok( "1")
    {
        let     engine = WgpuComputeEngine::New().unwrap();
        let     initRun = model.AllocInit( 1337).unwrap();
        let     mut sess = WgpuDecoderTrainingSession::NewFromRun( &engine, &initRun).unwrap();
        let     prepSlot = CorpusBatchPrepSlot::New( corpus.clone(), config.batch_size, 0, batches).unwrap();
        let     execBuf = CorpusBatchPrepSlot::MakeExecuteBuffer( &corpus, config.batch_size).unwrap();
        let     execSlot = WgpuDecoderPreparedBatchSlot::New( &mut sess, execBuf);
        let     mut pipe = PipelineRunner::New( prepSlot, execSlot, || {});

        let     half = pipe.RunUntil( 8192, budget, None, |t| {
            if t > 0 { std::thread::sleep( Duration::from_micros( 200)); }
            return flow;
        }, handoffWgpu, |s, _| s.DownstreamPublished() == 4).unwrap();
        jeeves_assert_eq!( ctx, half.stop, RunStop::Condition);
        let     _ = pipe.Reset().unwrap();
        let     drainIn = PipelineInput {
            offer_upstream:          false,
            upstream_visible:        true,
            downstream_visible:      true,
            downstream_result_ready: false,
            reset:                   false,
        };
        let     _ = pipe.RunUntil( 8192, budget, None, |t| {
            if t > 0 { std::thread::sleep( Duration::from_micros( 200)); }
            return drainIn;
        }, |_, _| Ok( ()), |_, ev| ev.upstream == CycleEvent::Drained || ev.upstream == CycleEvent::Idle).unwrap();
        let     seq = pipe.Downstream().ExpectedSeq();
        let     cur = pipe.Downstream().CommittedCursor();
        jeeves_assert!( ctx, pipe.UpstreamMut().RewindTo( seq, cur));

        let     done = pipe.RunUntil( 16384, budget, None, |t| {
            if t > 0 { std::thread::sleep( Duration::from_micros( 200)); }
            return flow;
        }, handoffWgpu, |s, _| s.DownstreamPublished() == batches).unwrap();
        jeeves_assert_eq!( ctx, done.stop, RunStop::Condition);
        drop( pipe);

        let     tel = sess.Telemetry();
        let     wgpuParams = sess.ExportParams().unwrap();
        let     paramDiff = MaxAbsDiffArr( wgpuParams.Arr(), cpuRefRun.Params());
        jeeves_assert_eq!( ctx, tel.step_count, batches as u64);
        jeeves_assert_eq!( ctx, tel.cursor, cpuRefRun.Cursor());
        jeeves_assert!( ctx, ( tel.last_loss - cpuRefRun.LastLoss()).abs() < 2.0e-4);
        jeeves_assert!( ctx, paramDiff < 2.0e-4, "WGPU Heist pipeline paramDiff={paramDiff}");
        jeeves_println!( ctx, "Heist+WGPU 8-batch pipeline parity OK: loss={:.4}, paramDiff={paramDiff:.2e}", tel.last_loss);
    }

});

//-------------------------------------------------------------------------------------------------

#[cfg(feature = "gpu-wgpu")]
jeeves_test!( Labyrinth, KarstMultiLayerDecoderCoSimulation, |ctx| {
    use crate::karst::KarstFabric;
    use crate::labyrinth::{
        CudaDecoderInferenceSession, CudaDecoderTokenSlot, DecoderTokenSlot, KarstReadSlot,
        WgpuDecoderInferenceSession, WgpuDecoderTokenSlot,
    };
    use crate::rube::{ PipelineInput, PipelineRunner, RunStop };

    let     config = DecoderConfig {
        vocab_size:     K_BYTE_VOCAB_SIZE,
        context_len:    16,
        model_width:    64,
        num_heads:      4,
        num_layers:     2,
        ffn_width:      128,
        batch_size:     1,
        learning_rate:  0.1,
        layer_norm_eps: crate::labyrinth::K_DEFAULT_LAYER_NORM_EPS,
    };
    let     model = PreparedDecoderModel::Prepare( config).unwrap();
    let     run = model.AllocInit( 2026).unwrap();
    let     words = [u32::from( b'k'), u32::from( b'a'), u32::from( b'r'), u32::from( b's'), u32::from( b't')];
    let     addresses = [0x1000u32, 0x1004, 0x1008, 0x100C, 0x1010];

    let     mut reference = run.AllocInference( 8).unwrap();
    reference.Prefill( Arr::from( &[K_BOS_TOKEN, words[0], words[1], words[2], words[3], words[4]]), None).unwrap();

    let     prepareFabric = || {
        let     mut fabric = KarstFabric::new();
        Arr::from( &words).USeg().Traverse( |i| {
            fabric.PostHostWrite( 0, addresses[i as usize], words[i as usize]);
        });
        fabric.Advance( 40);
        fabric.EnableCycleTrace( true);
        return fabric;
    };

    let     flow = PipelineInput {
        offer_upstream:          true,
        upstream_visible:        true,
        downstream_visible:      true,
        downstream_result_ready: true,
        reset:                   false,
    };

    // 1. CPU 2-layer Karst-fed pipeline
    let     mut cpuFabric = prepareFabric();
    let     cpuFabricStartCycles = cpuFabric.Stats()._CycleCount;
    let     mut cpuSess = run.AllocInference( 8).unwrap();
    cpuSess.Prefill( Arr::from( &[K_BOS_TOKEN]), None).unwrap();
    let     cpuStart = std::time::Instant::now();
    let     up = KarstReadSlot::New( &mut cpuFabric, 1, 1, Arr::from( &addresses));
    let     down = DecoderTokenSlot::Cpu( &mut cpuSess).WithExternalInput();
    let     mut pipe = PipelineRunner::New( up, down, || {});
    let     rep = pipe.RunUntil(
        1024,
        Duration::from_secs( 10),
        None,
        |_| flow,
        |u, d| {
            if let Some( ( pos, tok)) = u.TakePublished()
            {
                let _ = d.TrySupplyToken( pos, tok)?;
            }
            return Ok( ());
        },
        |s, _| s.DownstreamPublished() == words.len() as u32,
    ).unwrap();
    drop( pipe);
    let     cpuElapsed = cpuStart.elapsed();
    let     cpuFabricCycles = cpuFabric.Stats()._CycleCount - cpuFabricStartCycles;
    jeeves_assert_eq!( ctx, rep.stop, RunStop::Condition);
    jeeves_assert!( ctx, cpuFabric.CycleTrace().Len() > 0);
    jeeves_assert_eq!( ctx, <&[u32]>::from( cpuSess.Tokens()), <&[u32]>::from( reference.Tokens()));
    jeeves_assert!( ctx, MaxAbsDiffArr( cpuSess.Scores(), reference.Scores()) < 1.0e-6);

    let     mut msg = format!(
        "Karst 2-layer co-sim: fabricCycles={cpuFabricCycles}, hostRx={}, cpuDecodeMs={:.2}",
        cpuFabric.Stats()._TotalRxCount,
        cpuElapsed.as_secs_f64() * 1000.0,
    );

    if std::env::var( "TRELLIS_CUDA_TEST").as_deref() == Ok( "1")
    {
        let     engine = CudaOxideEngine::New().unwrap();
        let     mut fabric = prepareFabric();
        let     f0 = fabric.Stats()._CycleCount;
        let     mut sess = CudaDecoderInferenceSession::NewFromRun( &engine, &run).unwrap();
        sess.PrefillSync( Arr::from( &[K_BOS_TOKEN])).unwrap();
        let     t0 = std::time::Instant::now();
        let     up = KarstReadSlot::New( &mut fabric, 1, 1, Arr::from( &addresses));
        let     down = CudaDecoderTokenSlot::New( &mut sess, 0).WithExternalInput();
        let     mut pipe = PipelineRunner::New( up, down, || {});
        let     repCuda = pipe.RunUntil(
            4096,
            Duration::from_secs( 10),
            None,
            |_| flow,
            |u, d| {
                if let Some( ( pos, tok)) = u.TakePublished()
                {
                    let _ = d.TrySupplyToken( pos, tok)?;
                }
                return Ok( ());
            },
            |s, _| s.DownstreamPublished() == words.len() as u32,
        ).unwrap();
        drop( pipe);
        let     dt = t0.elapsed();
        let     fc = fabric.Stats()._CycleCount - f0;
        jeeves_assert_eq!( ctx, repCuda.stop, RunStop::Condition);
        jeeves_assert_eq!( ctx, <&[u32]>::from( sess.Tokens()), <&[u32]>::from( reference.Tokens()));
        let     diff = MaxAbsDiffArr( sess.LastLogits(), reference.Scores());
        jeeves_assert!( ctx, diff < 5.0e-6, "Karst+CUDA 2-layer logitDiff={diff}");
        msg.push_str( &format!(
            " | cudaFabricCycles={fc}, cudaMs={:.2}, logitDiff={diff:.2e}",
            dt.as_secs_f64() * 1000.0,
        ));
    }

    if std::env::var( "TRELLIS_GPU_TEST").as_deref() == Ok( "1")
    {
        let     engine = WgpuComputeEngine::New().unwrap();
        let     mut fabric = prepareFabric();
        let     f0 = fabric.Stats()._CycleCount;
        let     mut sess = WgpuDecoderInferenceSession::NewFromRun( &engine, &run).unwrap();
        sess.PrefillSync( Arr::from( &[K_BOS_TOKEN])).unwrap();
        let     t0 = std::time::Instant::now();
        let     up = KarstReadSlot::New( &mut fabric, 1, 1, Arr::from( &addresses));
        let     down = WgpuDecoderTokenSlot::New( &mut sess, 0).WithExternalInput();
        let     mut pipe = PipelineRunner::New( up, down, || {});
        let     repWgpu = pipe.RunUntil(
            4096,
            Duration::from_secs( 10),
            None,
            |_| flow,
            |u, d| {
                if let Some( ( pos, tok)) = u.TakePublished()
                {
                    let _ = d.TrySupplyToken( pos, tok)?;
                }
                return Ok( ());
            },
            |s, _| s.DownstreamPublished() == words.len() as u32,
        ).unwrap();
        drop( pipe);
        let     dt = t0.elapsed();
        let     fc = fabric.Stats()._CycleCount - f0;
        jeeves_assert_eq!( ctx, repWgpu.stop, RunStop::Condition);
        jeeves_assert_eq!( ctx, <&[u32]>::from( sess.Tokens()), <&[u32]>::from( reference.Tokens()));
        let     diff = MaxAbsDiffArr( sess.LastLogits(), reference.Scores());
        jeeves_assert!( ctx, diff < 5.0e-6, "Karst+WGPU 2-layer logitDiff={diff}");
        msg.push_str( &format!(
            " | wgpuFabricCycles={fc}, wgpuMs={:.2}, logitDiff={diff:.2e}",
            dt.as_secs_f64() * 1000.0,
        ));
    }

    jeeves_println!( ctx, "{msg}");
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Labyrinth, DecoderScopedCpuParity, |ctx| {
    let     corpus = ByteCorpus::DefaultFixture( 32).unwrap();
    let     config = DecoderConfig::FixtureDefault( 4, 0.25);
    let     model = PreparedDecoderModel::Prepare( config).unwrap();
    let     totalToks = model.BatchTokenDesc().ElementCount();
    let     mut inputs = Buff::FromDispenser( totalToks, |_| 0u32);
    let     mut targets = Buff::FromDispenser( totalToks, |_| 0u32);
    let     nextCursor = corpus.FillOrderedBatch( false, 0, 4, inputs.MutArr(), targets.MutArr()).unwrap();

    let     mut serialRun = model.AllocInit( 17).unwrap();
    let     mut scopedRun = model.AllocInit( 17).unwrap();

    let     serialRep = serialRun.StepBatch( inputs.Arr(), targets.Arr(), nextCursor, None).unwrap();
    let     scopedRep = scopedRun.StepBatchWithWorkers( inputs.Arr(), targets.Arr(), nextCursor, 4, None).unwrap();
    jeeves_assert!( ctx, ( serialRep.loss - scopedRep.loss).abs() < 1.0e-6);
    jeeves_assert_eq!( ctx, serialRep.valid_tokens, scopedRep.valid_tokens);
    let     paramDiff = MaxAbsDiffArr( serialRun.Params(), scopedRun.Params());
    jeeves_assert!( ctx, paramDiff < 1.0e-6, "Scoped CPU partition paramDiff={paramDiff}");
    let     gradDiff = MaxAbsDiffArr( serialRun.Grad(), scopedRun.Grad());
    jeeves_assert!( ctx, gradDiff < 1.0e-6, "Scoped CPU partition gradDiff={gradDiff}");
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Labyrinth, DecoderPackedDocumentMaskingParity, |ctx| {
    use crate::labyrinth::EncodeFramedDocument;

    let     docA = b"first short doc!";
    let     docB = b"second doc";
    let     framedA = EncodeFramedDocument( Arr::from( docA.as_slice()));
    let     framedB = EncodeFramedDocument( Arr::from( docB.as_slice()));
    let     ctxLen = framedA.Len() + framedB.Len() + 4;
    let     config = DecoderConfig {
        vocab_size:     K_BYTE_VOCAB_SIZE,
        context_len:    ctxLen,
        model_width:    32,
        num_heads:      2,
        num_layers:     1,
        ffn_width:      64,
        batch_size:     1,
        learning_rate:  0.1,
        layer_norm_eps: crate::labyrinth::K_DEFAULT_LAYER_NORM_EPS,
    };
    let     model = PreparedDecoderModel::Prepare( config).unwrap();
    let     mut run = model.AllocInit( 55).unwrap();

    // Standalone forward logits for docA and docB.
    let     logitsA = Buff::FromArr( run.ForwardLogits( framedA.Arr(), 1, framedA.Len()).unwrap());
    let     logitsB = Buff::FromArr( run.ForwardLogits( framedB.Arr(), 1, framedB.Len()).unwrap());

    // Pack [docA, docB, padding] into one window with position resets & doc boundary masks.
    let     mut packedIn = Buff::FromDispenser( ctxLen, |_| 0u32);
    let     mut packedTgt = Buff::FromDispenser( ctxLen, |_| 0u32);
    let     mut packedPos = Buff::FromDispenser( ctxLen, |_| 0u32);
    let     mut packedDoc = Buff::FromDispenser( ctxLen, |_| 0u32);
    let     validTargets = ByteCorpus::FillPackedDocuments(
        Arr::from( &[Arr::from( docA.as_slice()), Arr::from( docB.as_slice())]),
        1,
        ctxLen,
        packedIn.MutArr(),
        packedTgt.MutArr(),
        packedPos.MutArr(),
        packedDoc.MutArr(),
    ).unwrap();
    jeeves_assert_eq!( ctx, validTargets, ( framedA.Len() - 1) + ( framedB.Len() - 1));
    jeeves_assert_eq!( ctx, packedTgt[framedA.Len() - 1], K_IGNORE_TARGET);
    jeeves_assert_eq!( ctx, packedPos[framedA.Len()], 0);

    let     v = config.vocab_size;
    let     packedLogits = Buff::FromArr( run.ForwardLogitsPacked(
        packedIn.Arr(), packedPos.Arr(), packedDoc.Arr(), 1, ctxLen,
    ).unwrap());
    let     diffA = MaxAbsDiffArr(
        packedLogits.Arr().Slice( 0, framedA.Len() * v),
        logitsA.Arr(),
    );
    let     diffB = MaxAbsDiffArr(
        packedLogits.Arr().Slice( framedA.Len() * v, framedB.Len() * v),
        logitsB.Arr(),
    );
    jeeves_assert!( ctx, diffA < 1.0e-6, "Packed docA logit diff={diffA}");
    jeeves_assert!( ctx, diffB < 1.0e-6, "Packed docB logit diff={diffB}");

    // Packed step commits cleanly; all-ignored batch rejects cleanly without changing step/revision.
    let     rep = run.StepBatchPacked(
        packedIn.Arr(), packedTgt.Arr(), packedPos.Arr(), packedDoc.Arr(), 0, None,
    ).unwrap();
    jeeves_assert_eq!( ctx, rep.valid_tokens, validTargets);
    let     allIgnored = Buff::FromDispenser( ctxLen, |_| K_IGNORE_TARGET);
    let     err = run.StepBatchPacked(
        packedIn.Arr(), allIgnored.Arr(), packedPos.Arr(), packedDoc.Arr(), 0, None,
    ).unwrap_err();
    jeeves_assert_eq!( ctx, err.Kind(), LabyrinthErrorKind::InvalidDimension);
    jeeves_assert_eq!( ctx, run.StepCount(), 1);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Labyrinth, DecoderAdamCheckpointReplay, |ctx| {
    use crate::labyrinth::OptimizerKind;

    let     corpus = ByteCorpus::DefaultFixture( 32).unwrap();
    let     config = DecoderConfig::FixtureDefault( 4, 0.01);
    let     model = PreparedDecoderModel::Prepare( config).unwrap();
    let     adam = OptimizerKind::DefaultAdam();

    let     mut fullRun = model.AllocInitWithOptimizer( 77, adam).unwrap();
    let     initLoss = fullRun.EvaluateCorpus( &corpus, true).unwrap();
    let     mid = fullRun.TrainCorpus( &corpus, 6, None).unwrap();
    jeeves_assert_eq!( ctx, mid.step, 6);

    let     raw = crate::labyrinth::checkpoint::EncodeTrainingCheckpoint( &fullRun, "adam_v1").unwrap();
    let     mut resumed = DecodeTrainingCheckpoint( raw.Arr(), Some( "adam_v1"), FluxReadLimits::default()).unwrap();
    jeeves_assert_eq!( ctx, resumed.Optimizer(), adam);
    jeeves_assert_eq!( ctx, <&[f32]>::from( resumed.Moment1()), <&[f32]>::from( fullRun.Moment1()));
    jeeves_assert_eq!( ctx, <&[f32]>::from( resumed.Moment2()), <&[f32]>::from( fullRun.Moment2()));

    let     repFull = fullRun.TrainCorpus( &corpus, 6, None).unwrap();
    let     repResumed = resumed.TrainCorpus( &corpus, 6, None).unwrap();
    let     finalLoss = fullRun.EvaluateCorpus( &corpus, true).unwrap();
    jeeves_assert!( ctx, finalLoss < initLoss);
    jeeves_assert_eq!( ctx, repFull.step, repResumed.step);
    jeeves_assert_eq!( ctx, repFull.loss, repResumed.loss);
    jeeves_assert_eq!( ctx, <&[f32]>::from( fullRun.Params()), <&[f32]>::from( resumed.Params()));
    jeeves_assert_eq!( ctx, <&[f32]>::from( fullRun.Moment1()), <&[f32]>::from( resumed.Moment1()));
});

//-------------------------------------------------------------------------------------------------

#[cfg(feature = "gpu-wgpu")]
jeeves_test!( Labyrinth, GpuDecoderArgmax4ByteParity, |ctx| {
    use crate::labyrinth::{ CudaDecoderInferenceSession, WgpuDecoderInferenceSession };

    let     config = DecoderConfig {
        vocab_size:     K_BYTE_VOCAB_SIZE,
        context_len:    16,
        model_width:    64,
        num_heads:      4,
        num_layers:     2,
        ffn_width:      128,
        batch_size:     1,
        learning_rate:  0.1,
        layer_norm_eps: crate::labyrinth::K_DEFAULT_LAYER_NORM_EPS,
    };
    let     model = PreparedDecoderModel::Prepare( config).unwrap();
    let     run = model.AllocInit( 314).unwrap();
    let     prompt = [K_BOS_TOKEN, u32::from( b't'), u32::from( b'r'), u32::from( b'e')];

    if std::env::var( "TRELLIS_CUDA_TEST").as_deref() == Ok( "1")
    {
        let     engine = CudaOxideEngine::New().unwrap();
        let     mut refSess = CudaDecoderInferenceSession::NewFromRun( &engine, &run).unwrap();
        let     mut fastSess = CudaDecoderInferenceSession::NewFromRun( &engine, &run).unwrap();
        let     mut refNext = refSess.PrefillSync( Arr::from( &prompt)).unwrap();
        let     mut fastNext = fastSess.PrefillFastSync( Arr::from( &prompt)).unwrap();
        jeeves_assert_eq!( ctx, fastNext, refNext);
        let     dtohBefore = fastSess.DeviceToHostBytes();
        USeg::FromLen( 6).Traverse( |_| {
            refNext = refSess.StepTokenSync( refNext).unwrap();
            fastNext = fastSess.StepTokenFastSync( fastNext).unwrap();
            assert_eq!( fastNext, refNext);
        });
        let     bytesPerTok = ( fastSess.DeviceToHostBytes() - dtohBefore) / 6;
        jeeves_assert_eq!( ctx, bytesPerTok, 4);
        jeeves_assert_eq!( ctx, <&[u32]>::from( fastSess.Tokens()), <&[u32]>::from( refSess.Tokens()));
    }

    if std::env::var( "TRELLIS_GPU_TEST").as_deref() == Ok( "1")
    {
        let     engine = WgpuComputeEngine::New().unwrap();
        let     mut refSess = WgpuDecoderInferenceSession::NewFromRun( &engine, &run).unwrap();
        let     mut fastSess = WgpuDecoderInferenceSession::NewFromRun( &engine, &run).unwrap();
        let     mut refNext = refSess.PrefillSync( Arr::from( &prompt)).unwrap();
        let     mut fastNext = fastSess.PrefillFastSync( Arr::from( &prompt)).unwrap();
        jeeves_assert_eq!( ctx, fastNext, refNext);
        let     dtohBefore = fastSess.DeviceToHostBytes();
        USeg::FromLen( 6).Traverse( |_| {
            refNext = refSess.StepTokenSync( refNext).unwrap();
            fastNext = fastSess.StepTokenFastSync( fastNext).unwrap();
            assert_eq!( fastNext, refNext);
        });
        let     bytesPerTok = ( fastSess.DeviceToHostBytes() - dtohBefore) / 6;
        jeeves_assert_eq!( ctx, bytesPerTok, 4);
        jeeves_assert_eq!( ctx, <&[u32]>::from( fastSess.Tokens()), <&[u32]>::from( refSess.Tokens()));
    }
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Labyrinth, RubeFixedPointMacMatchesLabyrinthAffine, |ctx| {
    use crate::labyrinth::{ AffineConfig, PreparedAffineModel };
    use crate::rube::{ FixedPointMacTile, FloatToQ16, Layout, Q16ToFloat, SimEngine };

    let     model = PreparedAffineModel::Prepare( AffineConfig {
        batch_size: 1, in_dim: 2, out_dim: 1, learning_rate: 0.1,
    }).unwrap();
    let     mut affine = model
        .AllocRun( Arr::from( &[1.0f32, -1.0]), Arr::from( &[0.0f32]))
        .unwrap();
    let     inputs = [2.0f32, 1.0f32];
    let     targets = [0.0f32];
    let     step1 = affine.Step( Arr::from( &inputs), Arr::from( &targets), 1, None).unwrap();

    let     mut layout = Layout::New();
    let     mac = FixedPointMacTile::New( &mut layout, "AffineMacQ16");
    layout.Freeze();
    let     mut engine = SimEngine::Create( &layout);

    let     evalMac = |eng: &mut SimEngine, w: [f32; 2], b: f32| -> ( f32, f32) {
        mac.DriveBias( eng, FloatToQ16( b));
        eng.StepCycle();
        mac.DriveMac( eng, FloatToQ16( inputs[0]), FloatToQ16( w[0]), None);
        eng.StepCycle();
        mac.DriveMac( eng, FloatToQ16( inputs[1]), FloatToQ16( w[1]), None);
        eng.StepCycle();
        let     acc = Q16ToFloat( mac.ReadAccQ16( eng));
        let     relu = Q16ToFloat( mac.ReadReluQ16( eng));
        return ( acc, relu);
    };

    // 1. Walkthrough step 1: [2, 1] · [1, -1] + 0 = 1.0
    let     ( acc1, relu1) = evalMac( &mut engine, [1.0, -1.0], 0.0);
    jeeves_assert!( ctx, ( acc1 - 1.0).abs() < 1.0e-4);
    jeeves_assert!( ctx, ( relu1 - 1.0).abs() < 1.0e-4);
    jeeves_assert!( ctx, ( step1.loss - 0.5).abs() < 1.0e-5);

    // 2. Post-update step 2: [2, 1] · [0.8, -1.1] - 0.1 = 0.4
    let     w2 = [affine.Weights()[0], affine.Weights()[1]];
    let     b2 = affine.Bias()[0];
    let     ( _, relu2) = evalMac( &mut engine, w2, b2);
    let     step2 = affine.Step( Arr::from( &inputs), Arr::from( &targets), 1, None).unwrap();
    jeeves_assert!( ctx, ( relu2 - 0.4).abs() < 1.0e-4, "Q16 MAC relu2={relu2}");
    jeeves_assert!( ctx, ( step2.loss - 0.08).abs() < 1.0e-4);

    // 3. Negative pre-activation clamps ReLU to 0.0 while preserving raw accumulator.
    let     ( accNeg, reluNeg) = evalMac( &mut engine, [-1.0, -1.0], 0.0);
    jeeves_assert!( ctx, ( accNeg + 3.0).abs() < 1.0e-4);
    jeeves_assert_eq!( ctx, reluNeg, 0.0);
});

//-------------------------------------------------------------------------------------------------
