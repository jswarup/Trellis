// cuda_slots.rs ----------------------------------------------------------------------------------
//! `IStagedWork` cycle slots for CUDA decoder training batches and token inference.

use std::time::Instant;

use super::common::*;
use super::cuda_session::{ CudaDecoderInferenceSession, CudaDecoderTrainingSession };
use crate::heist::CancellationToken;
use crate::labyrinth::decoder::{
    DecoderStepReport, DecoderStopReason, MapHandoffError, PreparedBatch,
};
use crate::labyrinth::error::{ LabyrinthError, LabyrinthErrorKind };
use crate::labyrinth::tensor::ValidateFiniteF32;
use crate::rube::{ IStagedWork, OrderedHandoffQueue, PollStatus };
use crate::silo::{ Arr, Buff };

/// Exclusively borrows a CUDA training session and owns the staged token and target batches.
pub struct CudaDecoderBatchSlot< 'a, 'b>
{
    _Session:         &'b mut CudaDecoderTrainingSession< 'a>,
    _Tokens:          Buff< u32>,
    _Targets:         Buff< u32>,
    _BatchSize:       u32,
    _SeqLen:          u32,
    _NextCursor:      u32,
    _LearningRate:    Option< f32>,
    _Cancel:          Option< &'b CancellationToken>,
    _State:           SlotState,
    _CancelRequested: bool,
    _StagedLoss:      f32,
    _StagedValid:     u32,
    _Start:           Instant,
}

impl< 'a, 'b> CudaDecoderBatchSlot< 'a, 'b>
{
    // Construct CudaDecoderBatchSlot
    pub fn  New(
        session: &'b mut CudaDecoderTrainingSession< 'a>,
        tokens: Arr< '_, u32>,
        targets: Arr< '_, u32>,
        nextCursor: u32,
    ) -> Self
    {
        let     cfg = *session.Model().Config();
        return Self {
            _Session:         session,
            _Tokens:          Buff::FromArr( tokens),
            _Targets:         Buff::FromArr( targets),
            _BatchSize:       cfg.batch_size,
            _SeqLen:          cfg.context_len,
            _NextCursor:      nextCursor,
            _LearningRate:    None,
            _Cancel:          None,
            _State:           SlotState::Idle,
            _CancelRequested: false,
            _StagedLoss:      0.0,
            _StagedValid:     0,
            _Start:           Instant::now(),
        };
    }

    // Construct with cancel
    pub fn  WithCancel( mut self, token: &'b CancellationToken) -> Self
    {
        self._Cancel = Some( token);
        return self;
    }

    // Construct with learning rate
    pub fn  WithLearningRate( mut self, lr: f32) -> Self
    {
        self._LearningRate = Some( lr);
        return self;
    }

    pub fn  Session( &self) -> &CudaDecoderTrainingSession< 'a>
    {
        return self._Session;
    }

    pub fn  LastReport( &self) -> Option< DecoderStepReport>
    {
        if self._State != SlotState::Idle
        {
            return None;
        }
        return Some( DecoderStepReport {
            revision:      self._Session._Revision,
            step:          self._Session._Step,
            loss:          self._Session._LastLoss,
            valid_tokens:  self._StagedValid,
            cursor:        self._Session._Cursor,
            rng_state:     self._Session._RngState,
            stop_reason:   DecoderStopReason::Completed,
            backend_label: "CudaOxide",
        });
    }
}

impl IStagedWork for CudaDecoderBatchSlot< '_, '_>
{
    type Error = LabyrinthError;

    fn  CanSubmit( &self) -> bool
    {
        return self._State == SlotState::Idle;
    }

    // Submit the prepared work
    fn  Submit( &mut self) -> Result< (), LabyrinthError>
    {
        if self._State != SlotState::Idle
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "CudaDecoderBatchSlot can only submit when Idle",
            ));
        }
        if self._Cancel.is_some_and( |token| token.IsCancelled())
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::Cancelled,
                "CUDA batch cancelled before submit",
            ));
        }
        self._CancelRequested = false;
        self._Start = Instant::now();
        self._Session.SubmitStep(
            self._Tokens.Arr(),
            self._Targets.Arr(),
            self._BatchSize,
            self._SeqLen,
            self._LearningRate,
        )?;
        self._State = SlotState::Pending;
        return Ok( ());
    }

    // Poll for work completion
    fn  Poll( &mut self) -> PollStatus< LabyrinthError>
    {
        if self._State != SlotState::Pending
        {
            return PollStatus::CompletedErr( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "CudaDecoderBatchSlot polled when not Pending",
            ));
        }
        let     cancelled = self._CancelRequested
            || self._Cancel.is_some_and( |c| c.IsCancelled());
        return match self._Session.PollDecoded( cancelled)
        {
            PollStatus::Pending => PollStatus::Pending,
            PollStatus::CompletedErr( Ok( ( loss, valid))) => {
                self._StagedLoss = loss;
                self._StagedValid = valid;
                self._State = SlotState::Ready;
                PollStatus::CompletedOk
            }
            PollStatus::CompletedErr( Err( err)) => {
                self._State = SlotState::Failed;
                PollStatus::CompletedErr( err)
            }
            PollStatus::CompletedOk => unreachable!(),
        };
    }

    // Request cancellation of pending work
    fn  CancelPending( &mut self)
    {
        if self._State == SlotState::Pending
        {
            self._CancelRequested = true;
        }
    }

    // Publish the staged result
    fn  Publish( &mut self) -> Result< (), LabyrinthError>
    {
        if self._State != SlotState::Ready
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "CudaDecoderBatchSlot cannot publish before Ready",
            ));
        }
        if self._CancelRequested || self._Cancel.is_some_and( |c| c.IsCancelled())
        {
            self.Discard();
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::Cancelled,
                "CUDA batch cancelled before publish",
            ));
        }
        let     rng = self._Session._RngState;
        self._Session.CommitCandidate( self._StagedLoss, self._NextCursor, rng);
        self._Session._LastStepNanos = self._Start.elapsed().as_nanos() as u64;
        self._State = SlotState::Idle;
        return Ok( ());
    }

    // Discard the staged result
    fn  Discard( &mut self)
    {
        self._State.DiscardCuda( &self._Session._Stream);
        self._CancelRequested = false;
    }
}

impl Drop for CudaDecoderBatchSlot< '_, '_>
{
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self) { self.Discard(); }
}

//-------------------------------------------------------------------------------------------------
// Shared GPU Pipeline PreparedBatch Adapters

/// Downstream CUDA decoder training slot consuming `PreparedBatch` buffers in strict sequence order.
pub struct CudaDecoderPreparedBatchSlot< 'a, 'b>
{
    _Session:         &'b mut CudaDecoderTrainingSession< 'a>,
    _Queue:           OrderedHandoffQueue< PreparedBatch>,
    _LastReport:      Option< DecoderStepReport>,
    _LearningRate:    Option< f32>,
    _State:           SlotState,
    _CancelRequested: bool,
    _StagedLoss:      f32,
    _StagedValid:     u32,
    _Start:           Instant,
}

impl< 'a, 'b> CudaDecoderPreparedBatchSlot< 'a, 'b>
{
    // Construct CudaDecoderPreparedBatchSlot
    pub fn  New( session: &'b mut CudaDecoderTrainingSession< 'a>, recycleInit: PreparedBatch) -> Self
    {
        return Self {
            _Session:         session,
            _Queue:           OrderedHandoffQueue::New( recycleInit),
            _LastReport:      None,
            _LearningRate:    None,
            _State:           SlotState::Idle,
            _CancelRequested: false,
            _StagedLoss:      0.0,
            _StagedValid:     0,
            _Start:           Instant::now(),
        };
    }

    // Construct with learning rate
    pub fn  WithLearningRate( mut self, lr: f32) -> Self
    {
        self._LearningRate = Some( lr);
        return self;
    }

    // Accept batch
    pub fn  AcceptBatch( &mut self, batch: PreparedBatch) -> Result< (), LabyrinthError>
    {
        return self._Queue
            .Accept( self._State != SlotState::Idle, batch.SeqId(), batch)
            .map_err( MapHandoffError);
    }

    // Take recycled
    pub fn  TakeRecycled( &mut self) -> Option< PreparedBatch>
    {
        return self._Queue.TakeRecycled();
    }

    pub fn  LastReport( &self) -> Option< &DecoderStepReport>
    {
        return self._LastReport.as_ref();
    }

    #[inline]
    pub fn  ExpectedSeq( &self) -> u32 { return self._Queue.ExpectedSeq(); }

    #[inline]
    pub fn  CommittedCursor( &self) -> u32 { return self._Session._Cursor; }
}

impl IStagedWork for CudaDecoderPreparedBatchSlot< '_, '_>
{
    type Error = LabyrinthError;

    fn  CanSubmit( &self) -> bool
    {
        return self._State == SlotState::Idle && self._Queue.HasActive();
    }

    // Submit the prepared work
    fn  Submit( &mut self) -> Result< (), LabyrinthError>
    {
        if self._State != SlotState::Idle
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "CudaDecoderPreparedBatchSlot can only submit when Idle",
            ));
        }
        let     cfg = *self._Session.Model().Config();
        let     batch = self._Queue.Active().ok_or_else( || {
            LabyrinthError::New(
                LabyrinthErrorKind::BackendExecution,
                "No prepared batch handed off to CudaDecoderPreparedBatchSlot",
            )
        })?;
        self._CancelRequested = false;
        self._Start = Instant::now();
        self._Session.SubmitStep(
            batch.Inputs(),
            batch.Targets(),
            cfg.batch_size,
            cfg.context_len,
            self._LearningRate,
        )?;
        self._State = SlotState::Pending;
        return Ok( ());
    }

    // Poll for work completion
    fn  Poll( &mut self) -> PollStatus< LabyrinthError>
    {
        if self._State != SlotState::Pending
        {
            return PollStatus::CompletedErr( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "CudaDecoderPreparedBatchSlot polled when not Pending",
            ));
        }
        return match self._Session.PollDecoded( self._CancelRequested)
        {
            PollStatus::Pending => PollStatus::Pending,
            PollStatus::CompletedErr( Ok( ( loss, valid))) => {
                self._StagedLoss = loss;
                self._StagedValid = valid;
                self._State = SlotState::Ready;
                PollStatus::CompletedOk
            }
            PollStatus::CompletedErr( Err( err)) => {
                self._State = SlotState::Failed;
                PollStatus::CompletedErr( err)
            }
            PollStatus::CompletedOk => unreachable!(),
        };
    }

    // Request cancellation of pending work
    fn  CancelPending( &mut self)
    {
        if self._State == SlotState::Pending
        {
            self._CancelRequested = true;
        }
    }

    // Publish the staged result
    fn  Publish( &mut self) -> Result< (), LabyrinthError>
    {
        if self._State != SlotState::Ready
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "CudaDecoderPreparedBatchSlot cannot publish before Ready",
            ));
        }
        let     nextCursor = self._Queue.Active().ok_or_else( || {
            LabyrinthError::New(
                LabyrinthErrorKind::BackendExecution,
                "Missing active PreparedBatch at publish",
            )
        })?.NextCursor();
        let     rng = self._Session._RngState;
        self._Session.CommitCandidate( self._StagedLoss, nextCursor, rng);
        self._Session._LastStepNanos = self._Start.elapsed().as_nanos() as u64;
        self._LastReport = Some( DecoderStepReport {
            revision:      self._Session._Revision,
            step:          self._Session._Step,
            loss:          self._StagedLoss,
            valid_tokens:  self._StagedValid,
            cursor:        self._Session._Cursor,
            rng_state:     self._Session._RngState,
            stop_reason:   DecoderStopReason::Completed,
            backend_label: "CudaOxide",
        });
        self._Queue.CompletePublish();
        self._State = SlotState::Idle;
        return Ok( ());
    }

    // Discard the staged result
    fn  Discard( &mut self)
    {
        self._State.DiscardCuda( &self._Session._Stream);
        self._CancelRequested = false;
        self._Queue.RecycleActive();
    }
}

impl Drop for CudaDecoderPreparedBatchSlot< '_, '_>
{
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self) { self.Discard(); }
}


/// Owns one CUDA token candidate until completion is published or discarded.
pub struct CudaDecoderTokenSlot< 'a, 'b>
{
    _Session:         &'b mut CudaDecoderInferenceSession< 'a>,
    _PendingToken:    u32,
    _HasToken:        bool,
    _ExternalInput:   bool,
    _CancelRequested: bool,
    _State:           SlotState,
    _StagedLogits:    Buff< f32>,
    _NextToken:       u32,
}

impl< 'a, 'b> CudaDecoderTokenSlot< 'a, 'b>
{
    // Construct CudaDecoderTokenSlot
    pub fn  New( session: &'b mut CudaDecoderInferenceSession< 'a>, token: u32) -> Self
    {
        return Self {
            _Session:         session,
            _PendingToken:    token,
            _HasToken:        true,
            _ExternalInput:   false,
            _CancelRequested: false,
            _State:           SlotState::Idle,
            _StagedLogits:    Buff::FromDispenser( 0, |_| 0.0f32),
            _NextToken:       0,
        };
    }

    // Construct with external input
    pub fn  WithExternalInput( mut self) -> Self
    {
        self._ExternalInput = true;
        self._HasToken = false;
        return self;
    }

    // Try to supply token
    pub fn  TrySupplyToken( &mut self, position: u32, token: u32) -> Result< bool, LabyrinthError>
    {
        if self._State != SlotState::Idle || self._HasToken || position != self._Session.CommittedLen()
        {
            return Ok( false);
        }
        if token >= self._Session._Model.Config().vocab_size
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                format!( "Supplied token ID {} out of vocab range", token),
            ));
        }
        self._PendingToken = token;
        self._HasToken = true;
        return Ok( true);
    }

    pub fn  NextToken( &self) -> u32
    {
        return self._NextToken;
    }

    pub fn  Session( &self) -> &CudaDecoderInferenceSession< 'a>
    {
        return self._Session;
    }
}

impl IStagedWork for CudaDecoderTokenSlot< '_, '_>
{
    type Error = LabyrinthError;

    fn  CanSubmit( &self) -> bool
    {
        return self._State == SlotState::Idle && self._HasToken;
    }

    // Submit the prepared work
    fn  Submit( &mut self) -> Result< (), LabyrinthError>
    {
        if !self.CanSubmit()
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "CudaDecoderTokenSlot is not ready to submit",
            ));
        }
        self._CancelRequested = false;
        self._Session.SubmitToken( self._PendingToken)?;
        self._State = SlotState::Pending;
        return Ok( ());
    }

    // Poll for work completion
    fn  Poll( &mut self) -> PollStatus< LabyrinthError>
    {
        if self._State != SlotState::Pending
        {
            return PollStatus::CompletedErr( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "CudaDecoderTokenSlot polled when not Pending",
            ));
        }
        return match self._Session._Stream.QueryEvent()
        {
            Ok( false) => PollStatus::Pending,
            Ok( true) => {
                if self._CancelRequested
                {
                    self._State = SlotState::Failed;
                    return PollStatus::CompletedErr( LabyrinthError::New(
                        LabyrinthErrorKind::Cancelled,
                        "CUDA token step cancelled",
                    ));
                }
                let     v = self._Session._Model.Config().vocab_size as usize;
                match self._Session._Engine.ReadbackF32( &self._Session._Logits, v)
                {
                    Ok( logits) => {
                        self._Session._DeviceToHostBytes += ( v * 4) as u64;
                        if let Err( err) = ValidateFiniteF32( logits.Arr(), "cuda_slot_logits")
                        {
                            self._State = SlotState::Failed;
                            return PollStatus::CompletedErr( err);
                        }
                        self._NextToken = ArgmaxToken( logits.Arr());
                        self._StagedLogits = logits;
                        self._State = SlotState::Ready;
                        PollStatus::CompletedOk
                    }
                    Err( err) => {
                        self._State = SlotState::Failed;
                        PollStatus::CompletedErr( MapSwarmErr( err))
                    }
                }
            }
            Err( err) => {
                self._State = SlotState::Failed;
                PollStatus::CompletedErr( MapSwarmErr( err))
            }
        };
    }

    // Request cancellation of pending work
    fn  CancelPending( &mut self)
    {
        if self._State == SlotState::Pending
        {
            self._CancelRequested = true;
        }
    }

    // Publish the staged result
    fn  Publish( &mut self) -> Result< (), LabyrinthError>
    {
        if self._State != SlotState::Ready
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "CudaDecoderTokenSlot cannot publish before Ready",
            ));
        }
        self._Session._Tokens.Push( self._PendingToken);
        self._Session._CommittedLen += 1;
        self._Session._LastLogits = self._StagedLogits.clone();
        self._PendingToken = self._NextToken;
        self._HasToken = !self._ExternalInput;
        self._State = SlotState::Idle;
        return Ok( ());
    }

    // Discard the staged result
    fn  Discard( &mut self)
    {
        self._State.DiscardCuda( &self._Session._Stream);
        self._CancelRequested = false;
        self._HasToken = !self._ExternalInput;
    }
}

impl Drop for CudaDecoderTokenSlot< '_, '_>
{
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self) { self.Discard(); }
}

