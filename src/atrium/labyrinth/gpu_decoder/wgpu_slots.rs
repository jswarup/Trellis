// wgpu_slots.rs ----------------------------------------------------------------------------------
//! `IStagedWork` cycle slots for WGPU decoder training batches and token inference.

use std::time::Instant;

use super::common::*;
use super::wgpu_session::{
    BytesToF32, BytesToU32, WgpuDecoderInferenceSession, WgpuDecoderTrainingSession,
};
use crate::heist::CancellationToken;
use crate::labyrinth::decoder::{
    DecoderStepReport, DecoderStopReason, MapHandoffError, PreparedBatch,
};
use crate::labyrinth::error::{ LabyrinthError, LabyrinthErrorKind };
use crate::labyrinth::tensor::ValidateFiniteF32;
use crate::rube::{ IStagedWork, OrderedHandoffQueue, PollStatus };
use crate::silo::{ Arr, Buff };
use crate::swarm::WgpuReadback;

pub struct WgpuDecoderPreparedBatchSlot< 'a, 'b>
{
    _Session:         &'b mut WgpuDecoderTrainingSession< 'a>,
    _Queue:           OrderedHandoffQueue< PreparedBatch>,
    _LastReport:      Option< DecoderStepReport>,
    _LearningRate:    Option< f32>,
    _State:           SlotState,
    _CancelRequested: bool,
    _Readback:        Option< WgpuReadback>,
    _StagedLoss:      f32,
    _StagedValid:     u32,
    _Start:           Instant,
}

impl< 'a, 'b> WgpuDecoderPreparedBatchSlot< 'a, 'b>
{
    // Construct WgpuDecoderPreparedBatchSlot
    pub fn  New( session: &'b mut WgpuDecoderTrainingSession< 'a>, recycleInit: PreparedBatch) -> Self
    {
        return Self {
            _Session:         session,
            _Queue:           OrderedHandoffQueue::New( recycleInit),
            _LastReport:      None,
            _LearningRate:    None,
            _State:           SlotState::Idle,
            _CancelRequested: false,
            _Readback:        None,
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

impl IStagedWork for WgpuDecoderPreparedBatchSlot< '_, '_>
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
                "WgpuDecoderPreparedBatchSlot can only submit when Idle",
            ));
        }
        let     cfg = *self._Session.Model().Config();
        let     batch = self._Queue.Active().ok_or_else( || {
            LabyrinthError::New(
                LabyrinthErrorKind::BackendExecution,
                "No prepared batch handed off to WgpuDecoderPreparedBatchSlot",
            )
        })?;
        self._CancelRequested = false;
        self._Start = Instant::now();
        let     rb = self._Session.SubmitStep(
            batch.Inputs(),
            batch.Targets(),
            cfg.batch_size,
            cfg.context_len,
            self._LearningRate,
        )?;
        self._Readback = Some( rb);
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
                "WgpuDecoderPreparedBatchSlot polled when not Pending",
            ));
        }
        let     engine = self._Session._Engine;
        let     Some( rb) = self._Readback.as_mut() else
        {
            self._State = SlotState::Failed;
            return PollStatus::CompletedErr( LabyrinthError::New(
                LabyrinthErrorKind::BackendExecution,
                "Missing WGPU readback handle",
            ));
        };
        return match rb.TryReadBytes( engine)
        {
            Ok( None) => PollStatus::Pending,
            Ok( Some( bytes)) => {
                self._Readback = None;
                self._Session._DeviceToHostBytes += 16;
                let     status = BytesToU32( bytes.Arr());
                let     ( loss, valid, flags) = DecodeStatusU32( status.Arr());
                match CheckStatusResult( loss, valid, flags, self._CancelRequested)
                {
                    Ok( ( l, v)) => {
                        self._StagedLoss = l;
                        self._StagedValid = v;
                        self._State = SlotState::Ready;
                        PollStatus::CompletedOk
                    }
                    Err( err) => {
                        self._State = SlotState::Failed;
                        PollStatus::CompletedErr( err)
                    }
                }
            }
            Err( err) => {
                self._Readback = None;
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
                "WgpuDecoderPreparedBatchSlot cannot publish before Ready",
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
            backend_label: "Wgpu",
        });
        self._Queue.CompletePublish();
        self._State = SlotState::Idle;
        return Ok( ());
    }

    // Discard the staged result
    fn  Discard( &mut self)
    {
        self._State.DiscardWgpu( &mut self._Readback, self._Session._Engine);
        self._CancelRequested = false;
        self._Queue.RecycleActive();
    }
}

impl Drop for WgpuDecoderPreparedBatchSlot< '_, '_>
{
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self) { self.Discard(); }
}


/// Exclusively borrows a WGPU training session and owns the staged token and target batches.
pub struct WgpuDecoderBatchSlot< 'a, 'b>
{
    _Session:         &'b mut WgpuDecoderTrainingSession< 'a>,
    _Tokens:          Buff< u32>,
    _Targets:         Buff< u32>,
    _BatchSize:       u32,
    _SeqLen:          u32,
    _NextCursor:      u32,
    _LearningRate:    Option< f32>,
    _Cancel:          Option< &'b CancellationToken>,
    _State:           SlotState,
    _CancelRequested: bool,
    _Readback:        Option< WgpuReadback>,
    _StagedLoss:      f32,
    _StagedValid:     u32,
    _Start:           Instant,
}

impl< 'a, 'b> WgpuDecoderBatchSlot< 'a, 'b>
{
    // Construct WgpuDecoderBatchSlot
    pub fn  New(
        session: &'b mut WgpuDecoderTrainingSession< 'a>,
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
            _Readback:        None,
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

    pub fn  Session( &self) -> &WgpuDecoderTrainingSession< 'a>
    {
        return self._Session;
    }
}

impl IStagedWork for WgpuDecoderBatchSlot< '_, '_>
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
                "WgpuDecoderBatchSlot can only submit when Idle",
            ));
        }
        if self._Cancel.is_some_and( |token| token.IsCancelled())
        {
            self._State = SlotState::Idle;
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::Cancelled,
                "WGPU batch cancelled before submit",
            ));
        }
        self._CancelRequested = false;
        self._Start = Instant::now();
        let     rb = self._Session.SubmitStep(
            self._Tokens.Arr(),
            self._Targets.Arr(),
            self._BatchSize,
            self._SeqLen,
            self._LearningRate,
        )?;
        self._Readback = Some( rb);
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
                "WgpuDecoderBatchSlot polled when not Pending",
            ));
        }
        let     engine = self._Session._Engine;
        let     Some( rb) = self._Readback.as_mut() else
        {
            self._State = SlotState::Failed;
            return PollStatus::CompletedErr( LabyrinthError::New(
                LabyrinthErrorKind::BackendExecution,
                "Missing WGPU readback handle",
            ));
        };
        return match rb.TryReadBytes( engine)
        {
            Ok( None) => PollStatus::Pending,
            Ok( Some( bytes)) => {
                self._Readback = None;
                self._Session._DeviceToHostBytes += 16;
                let     status = BytesToU32( bytes.Arr());
                let     ( loss, valid, flags) = DecodeStatusU32( status.Arr());
                let     cancelled = self._CancelRequested
                    || self._Cancel.is_some_and( |c| c.IsCancelled());
                match CheckStatusResult( loss, valid, flags, cancelled)
                {
                    Ok( ( l, v)) => {
                        self._StagedLoss = l;
                        self._StagedValid = v;
                        self._State = SlotState::Ready;
                        PollStatus::CompletedOk
                    }
                    Err( err) => {
                        self._State = SlotState::Failed;
                        PollStatus::CompletedErr( err)
                    }
                }
            }
            Err( err) => {
                self._Readback = None;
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
                "WgpuDecoderBatchSlot cannot publish before Ready",
            ));
        }
        if self._CancelRequested || self._Cancel.is_some_and( |c| c.IsCancelled())
        {
            self.Discard();
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::Cancelled,
                "WGPU batch cancelled before publish",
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
        self._State.DiscardWgpu( &mut self._Readback, self._Session._Engine);
        self._CancelRequested = false;
    }
}

impl Drop for WgpuDecoderBatchSlot< '_, '_>
{
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self) { self.Discard(); }
}


pub struct WgpuDecoderTokenSlot< 'a, 'b>
{
    _Session:         &'b mut WgpuDecoderInferenceSession< 'a>,
    _PendingToken:    u32,
    _HasToken:        bool,
    _ExternalInput:   bool,
    _CancelRequested: bool,
    _State:           SlotState,
    _Readback:        Option< WgpuReadback>,
    _StagedLogits:    Buff< f32>,
    _NextToken:       u32,
}

impl< 'a, 'b> WgpuDecoderTokenSlot< 'a, 'b>
{
    // Construct WgpuDecoderTokenSlot
    pub fn  New( session: &'b mut WgpuDecoderInferenceSession< 'a>, token: u32) -> Self
    {
        return Self {
            _Session:         session,
            _PendingToken:    token,
            _HasToken:        true,
            _ExternalInput:   false,
            _CancelRequested: false,
            _State:           SlotState::Idle,
            _Readback:        None,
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

    pub fn  Session( &self) -> &WgpuDecoderInferenceSession< 'a>
    {
        return self._Session;
    }
}

impl IStagedWork for WgpuDecoderTokenSlot< '_, '_>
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
                "WgpuDecoderTokenSlot is not ready to submit",
            ));
        }
        self._CancelRequested = false;
        self._Readback = Some( self._Session.SubmitToken( self._PendingToken)?);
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
                "WgpuDecoderTokenSlot polled when not Pending",
            ));
        }
        let     engine = self._Session._Engine;
        let     Some( rb) = self._Readback.as_mut() else
        {
            self._State = SlotState::Failed;
            return PollStatus::CompletedErr( LabyrinthError::New(
                LabyrinthErrorKind::BackendExecution,
                "Missing WGPU readback handle",
            ));
        };
        return match rb.TryReadBytes( engine)
        {
            Ok( None) => PollStatus::Pending,
            Ok( Some( bytes)) => {
                self._Readback = None;
                self._Session._DeviceToHostBytes += bytes.Len() as u64;
                if self._CancelRequested
                {
                    self._State = SlotState::Failed;
                    return PollStatus::CompletedErr( LabyrinthError::New(
                        LabyrinthErrorKind::Cancelled,
                        "WGPU token step cancelled",
                    ));
                }
                let     logits = BytesToF32( bytes.Arr());
                if let Err( err) = ValidateFiniteF32( logits.Arr(), "wgpu_slot_logits")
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
                self._Readback = None;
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
                "WgpuDecoderTokenSlot cannot publish before Ready",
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
        self._State.DiscardWgpu( &mut self._Readback, self._Session._Engine);
        self._CancelRequested = false;
        self._HasToken = !self._ExternalInput;
    }
}

impl Drop for WgpuDecoderTokenSlot< '_, '_>
{
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self) { self.Discard(); }
}

