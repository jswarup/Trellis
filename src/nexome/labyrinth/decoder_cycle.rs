// decoder_cycle.rs -------------------------------------------------------------------------------

use std::sync::mpsc::{ Receiver, SyncSender, TryRecvError, sync_channel };
use std::thread::JoinHandle;

use crate::heist::{ Atelier, ChorePlacement };
use crate::simulation::{ IStagedWork, PollStatus };
use crate::swarm::{ CudaOxideEngine, cuda_engine::CudaPreparedAffine };

use super::{
    Arr, Buff, DecoderInference, K_EOS_TOKEN, LabyrinthError, LabyrinthErrorKind,
    ProjectVocabularyCpu, ValidateFiniteF32, VocabularyParameters,
};

/// Borrows one prefilled session for a sequence of single-token transfers.
/// Only Publish advances the accepted token and cache prefix.
pub struct DecoderTokenSlot< 'a>
{
    _Session: &'a mut DecoderInference,
    _Cuda:    Option< ProjectionWorker>,
    _Token:   u32,
    _Ready:   bool,
}

impl< 'a> DecoderTokenSlot< 'a>
{
    pub fn  Cpu( session: &'a mut DecoderInference) -> Self
    {
        return Self { _Session: session, _Cuda: None, _Token: u32::MAX, _Ready: false };
    }

    pub fn  HeistCuda( session: &'a mut DecoderInference) -> Result< Self, LabyrinthError>
    {
        let     worker = ProjectionWorker::New( session)?;
        return Ok( Self { _Session: session, _Cuda: Some( worker), _Token: u32::MAX, _Ready: false });
    }

    pub fn  Session( &self) -> &DecoderInference { return self._Session; }
}

impl IStagedWork for DecoderTokenSlot< '_>
{
    type Error = LabyrinthError;

    fn  CanSubmit( &self) -> bool
    {
        let     session = &self._Session;
        return self._Token == u32::MAX && session.Position() > 0 && session.Position() < session.Capacity()
            && session.Tokens()[session.Position() - 1] != K_EOS_TOKEN;
    }

    fn  Submit( &mut self) -> Result< (), LabyrinthError>
    {
        if !self.CanSubmit() { return Err( SlotError( "Decoder token slot cannot accept a token")); }
        let     session = &mut self._Session;
        let     token = session.GreedyToken();
        if let Some( worker) = &mut self._Cuda
        {
            session.StageHidden( token, session.Position())?;
            worker.Submit( session._Scratch._Normalized.Arr())?;
        }
        else
        {
            session.StageToken( token, session.Position(), &mut ProjectVocabularyCpu)?;
        }
        self._Token = token;
        return Ok(());
    }

    fn  Poll( &mut self) -> PollStatus< LabyrinthError>
    {
        if self._Token == u32::MAX
        {
            return PollStatus::CompletedErr( SlotError( "No token is pending"));
        }
        if !self._Ready && let Some( worker) = &mut self._Cuda
        {
            match worker._Reply.try_recv()
            {
                Ok( result) => {
                    let     row = match result
                    {
                        Ok( row) => row,
                        Err( err) => return PollStatus::CompletedErr( err),
                    };
                    let     logits = &mut self._Session._Scratch._Logits;
                    let     scores = row.Arr().Slice( 0, logits.Len());
                    if let Err( err) = ValidateFiniteF32( scores, "decoder_logits")
                    {
                        worker._Row = Some( row);
                        return PollStatus::CompletedErr( err);
                    }
                    logits.MutArr().CopyFrom( scores);
                    worker._Row = Some( row);
                }
                Err( TryRecvError::Empty) => return PollStatus::Pending,
                Err( TryRecvError::Disconnected) => {
                    return PollStatus::CompletedErr( SlotError( "Projection worker disconnected"));
                }
            }
        }
        self._Ready = true;
        return PollStatus::CompletedOk;
    }

    fn  Publish( &mut self) -> Result< (), LabyrinthError>
    {
        if !self._Ready { return Err( SlotError( "Token projection has no completed result")); }
        let     position = self._Session.Position();
        self._Session._Tokens[position] = self._Token;
        self._Session.Publish( position + 1);
        self.Discard();
        return Ok(());
    }

    fn  Discard( &mut self)
    {
        if self._Token != u32::MAX
            && !self._Ready
            && let Some( worker) = &mut self._Cuda
            && worker._Row.is_none()
            && let Ok( Ok( row)) = worker._Reply.try_recv()
        {
            worker._Row = Some( row);
        }
        self._Token = u32::MAX;
        self._Ready = false;
    }
}

impl Drop for DecoderTokenSlot< '_>
{
    fn  drop( &mut self)
    {
        self.Discard();
    }
}

//-------------------------------------------------------------------------------------------------

type ProjectionReply = Result< Buff< f32>, LabyrinthError>;

struct ProjectionWorker
{
    _Request: Option< SyncSender< Buff< f32>>>,
    _Reply:   Receiver< ProjectionReply>,
    _Thread:  Option< JoinHandle< ()>>,
    _Row:     Option< Buff< f32>>,
}

impl ProjectionWorker
{
    fn  New( session: &DecoderInference) -> Result< Self, LabyrinthError>
    {
        let     cfg = session._Model.Config();
        let     (width, vocab) = (cfg.model_width, cfg.vocab_size);
        let     (weights, bias) = VocabularyParameters( &session._Model, session._Params.Arr());
        let     (weights, bias) = (Buff::FromArr( weights), Buff::FromArr( bias));
        let     (request, work) = sync_channel::< Buff< f32>>( 1);
        let     (complete, reply) = sync_channel( 1);
        let     (started, ready) = sync_channel( 1);
        let     thread = std::thread::Builder::new().name( "decoder-projection".into()).spawn( move || {
            let     atelier = Atelier::New( 1);
            atelier.MainMaestro().PostWithPlacement( ChorePlacement::Require( 0), move |_| {
                let     serve = || -> Result< (), LabyrinthError> {
                    let     engine = CudaOxideEngine::New()?;
                    let     mut slot = CudaPreparedAffine::PrepareLinear(
                        &engine, [1, width, vocab], weights.Arr(), bias.Arr(),
                    )?;
                    drop( (weights, bias));
                    let _ = started.send( Ok(()));
                    while let Ok( mut row) = work.recv()
                    {
                        let result = (|| {
                            slot.Submit( row.Arr().Slice( 0, width))?;
                            slot.Wait()?;
                            row.MutArr().Slice( 0, vocab).CopyFrom( slot.TakeOutput()?);
                            return Ok( row);
                        })();
                        let failed = result.is_err();
                        if complete.send( result).is_err() || failed { break; }
                    }
                    return Ok(());
                };
                if let Err( error) = serve() { let _ = started.send( Err( error)); }
            });
            atelier.DoLaunch();
        }).map_err( |error| SlotError( &error.to_string()))?;
        let     worker = Self { _Request: Some( request), _Reply: reply, _Thread: Some( thread),
                                _Row: Some( Buff::FromDispenser( width.max( vocab), |_| 0.0)) };
        ready.recv().map_err( |_| SlotError( "Projection worker failed during startup"))??;
        return Ok( worker);
    }

    fn  Submit( &mut self, input: Arr< '_, f32>) -> Result< (), LabyrinthError>
    {
        let     mut row = self._Row.take().ok_or_else( || SlotError( "Projection slot is busy"))?;
        row.MutArr().Slice( 0, input.Len()).CopyFrom( input);
        self._Request.as_ref().expect( "worker is live").try_send( row)
            .map_err( |_| SlotError( "Projection worker did not accept the row"))?;
        return Ok(());
    }
}

impl Drop for ProjectionWorker
{
    fn  drop( &mut self)
    {
        drop( self._Request.take());
        while self._Reply.try_recv().is_ok() {}
        if let Some( thread) = self._Thread.take() { let _ = thread.join(); }
        while self._Reply.try_recv().is_ok() {}
    }
}

fn  SlotError( message: &str) -> LabyrinthError
{
    return LabyrinthError::New( LabyrinthErrorKind::BackendExecution, message);
}

//-------------------------------------------------------------------------------------------------
