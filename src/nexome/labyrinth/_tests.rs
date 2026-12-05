// _tests.rs --------------------------------------------------------------------------------------
use crate::flock::CpuOutputPartition;
use crate::fresco::{ CompileLimits, CompiledProgram, ExprRepos, TensorShape };
use crate::heist::token::CancellationToken;
use crate::labyrinth::affine::{
    AffineConfig, AffineStopReason, ForwardIntoPartition, PreparedAffineModel,
};
use crate::labyrinth::cosim::{
    AffineCommand, AffineCommandId, AffineController, AffineExecution, AffineOutcome, ControllerDrive, DeviceReply,
};
use crate::labyrinth::error::LabyrinthErrorKind;
use crate::labyrinth::gpu::{ CudaAffineSession, K_AFFINE_RELU_WGSL, WgpuAffineSession };
use crate::labyrinth::tensor::TensorDesc;
use crate::silo::{ Arr, Buff, USeg };
use crate::swarm::cuda_engine::CudaOxideEngine;
use crate::swarm::wgpu_engine::WgpuComputeEngine;
use crate::{ jeeves_assert, jeeves_assert_eq, jeeves_println, jeeves_test };
use std::time::Duration;

//-------------------------------------------------------------------------------------------------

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

jeeves_test!( Labyrinth, AffineRubeReplayAndPublicationBudget, |ctx| {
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
});

jeeves_test!( Labyrinth, AffineRubeResetAndBackpressure, |ctx| {
    let     mut controller = AffineController::New( 10);
    let     offer = |tag| ControllerDrive { command: tag, slot_available: true, ..ControllerDrive::default() };
    let     complete = |tag| ControllerDrive { completion: tag, completion_ok: true, ..ControllerDrive::default() };
    let     blocked = controller.Tick( ControllerDrive { command: 4, ..ControllerDrive::default() }).unwrap();
    jeeves_assert!( ctx, !blocked.command_ready);
    jeeves_assert_eq!( ctx, blocked.accepted, u32::MAX);
    jeeves_assert_eq!( ctx, controller.Tick( offer( 4)).unwrap().accepted, 4);
    jeeves_assert_eq!( ctx, controller.Tick( offer( 5)).unwrap().accepted, u32::MAX);
    controller.Tick( ControllerDrive { reset: true, ..ControllerDrive::default() }).unwrap();
    jeeves_assert_eq!( ctx, controller.Tick( offer( 5)).unwrap().accepted, 5);
    controller.Tick( complete( 4)).unwrap();
    jeeves_assert_eq!( ctx, controller.Tick( complete( 5)).unwrap().result, u32::MAX);
    let     held = controller.Tick( complete( 5)).unwrap();
    jeeves_assert_eq!( ctx, held.result, 5);
    jeeves_assert!( ctx, !held.transferred);
    let     transferred = controller.Tick( ControllerDrive { result_ready: true, ..ControllerDrive::default() }).unwrap();
    jeeves_assert_eq!( ctx, transferred.result, 5);
    jeeves_assert!( ctx, transferred.transferred);
    jeeves_assert_eq!( ctx, controller.Tick( complete( 5)).unwrap().result, u32::MAX);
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

fn  ApproxEq( a: f32, b: f32, absTol: f32, relTol: f32) -> bool
{
    let     diff = ( a - b).abs();
    let     scale = a.abs().max( b.abs());
    return diff <= absTol + relTol * scale;
}

//-------------------------------------------------------------------------------------------------

jeeves_test!( Labyrinth, AffineStepWalkthrough, Example, |ctx| {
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
