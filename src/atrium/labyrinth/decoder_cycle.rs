// decoder_cycle.rs -------------------------------------------------------------------------------

use crate::rube::{ IStagedWork, PollStatus };
use crate::swarm::{ CudaOxideEngine, cuda_engine::CudaPreparedAffine };

use super::{
    Arr, DecoderInference, K_EOS_TOKEN, LabyrinthError, LabyrinthErrorKind,
    ProjectVocabularyCpu, ValidateFiniteF32, ValidateTokens, VocabularyParameters,
};

// Cycle-driven decoder token work with explicit submission, polling, and publication.

//-------------------------------------------------------------------------------------------------

#[derive( Clone, Copy, PartialEq, Eq)]
enum TokenState
{
    Idle,
    Pending( u32),
    Ready( u32),
    DeviceFailed,
}

#[derive( Clone, Copy, PartialEq, Eq)]
enum TokenInput
{
    Greedy,
    Awaiting,
    Supplied( u32),
}

/// Borrows one prefilled session for a sequence of single-token transfers.
/// Only Publish advances the accepted token and cache prefix.
pub struct DecoderTokenSlot< 'a>
{
    _Session: &'a mut DecoderInference,
    _Cuda:    Option< CudaPreparedAffine< 'a>>,
    _State:   TokenState,
    _Input:   TokenInput,
}

impl< 'a> DecoderTokenSlot< 'a>
{
    // Construct a CPU token work slot
    pub fn  Cpu( session: &'a mut DecoderInference) -> Self
    {
        return Self { _Session: session, _Cuda: None, _State: TokenState::Idle, _Input: TokenInput::Greedy };
    }

    /// The caller owns the engine. The slot owns one prepared queue and its pinned staging.
    pub fn  Cuda( session: &'a mut DecoderInference, engine: &'a CudaOxideEngine) -> Result< Self, LabyrinthError>
    {
        let     cfg = session._Model.Config();
        let     (weights, bias) = VocabularyParameters( &session._Model, session._Params.Arr());
        let     prepared = CudaPreparedAffine::PrepareLinear(
            engine, [1, cfg.model_width, cfg.vocab_size], weights, bias,
        )?;
        return Ok( Self { _Session: session, _Cuda: Some( prepared), _State: TokenState::Idle, _Input: TokenInput::Greedy });
    }

    pub fn  Session( &self) -> &DecoderInference { return self._Session; }

    /// Require a caller-supplied continuation token for each subsequent command.
    pub fn  WithExternalInput( mut self) -> Self
    {
        if self._Input == TokenInput::Greedy { self._Input = TokenInput::Awaiting; }
        return self;
    }

    /// Supply one token at the next accepted prefix position. A false return leaves the word
    /// with the caller. Admission consumes it, so a retired command needs a fresh input.
    pub fn  TrySupplyToken( &mut self, position: u32, token: u32) -> Result< bool, LabyrinthError>
    {
        if self._Input != TokenInput::Awaiting || !self.CanAppend() || position != self._Session.Position()
        {
            return Ok( false);
        }
        ValidateTokens( Arr::from( &[token]), self._Session._Model.Config().vocab_size, false)?;
        self._Input = TokenInput::Supplied( token);
        return Ok( true);
    }

    // Check that inference is idle, primed, within capacity, and has yet to reach EOS
    fn  CanAppend( &self) -> bool
    {
        let     session = &self._Session;
        return self._State == TokenState::Idle && session.Position() > 0 && session.Position() < session.Capacity()
            && session.Tokens()[session.Position() - 1] != K_EOS_TOKEN;
    }
}

impl IStagedWork for DecoderTokenSlot< '_>
{
    type Error = LabyrinthError;

    fn  CanSubmit( &self) -> bool
    {
        return self.CanAppend() && self._Input != TokenInput::Awaiting;
    }

    // Submit the prepared work
    fn  Submit( &mut self) -> Result< (), LabyrinthError>
    {
        if !self.CanAppend() { return Err( SlotError( "Decoder token slot cannot accept a token")); }
        let     session = &mut self._Session;
        let     token = match self._Input
        {
            TokenInput::Greedy => session.GreedyToken(),
            TokenInput::Awaiting => return Err( SlotError( "Decoder token slot needs an input token")),
            TokenInput::Supplied( token) => {
                self._Input = TokenInput::Awaiting;
                token
            }
        };
        if let Some( cuda) = &mut self._Cuda
        {
            session.StageHidden( token, session.Position())?;
            if let Err( err) = cuda.Submit( session._Scratch._Normalized.Arr())
            {
                self._State = TokenState::DeviceFailed;
                return Err( err.into());
            }
        }
        else
        {
            session.StageToken( token, session.Position(), &mut ProjectVocabularyCpu)?;
        }
        self._State = TokenState::Pending( token);
        return Ok(());
    }

    // Poll for work completion
    fn  Poll( &mut self) -> PollStatus< LabyrinthError>
    {
        let     token = match self._State
        {
            TokenState::Pending( token) => token,
            TokenState::Ready(_) => return PollStatus::CompletedOk,
            _ => return PollStatus::CompletedErr( SlotError( "No token is pending")),
        };
        if let Some( cuda) = &mut self._Cuda
        {
            let     result = match cuda.Poll()
            {
                Ok( false) => return PollStatus::Pending,
                Ok( true) => cuda.TakeOutput(),
                Err( err) => Err( err),
            };
            let     scores = match result
            {
                Ok( scores) => scores,
                Err( err) => {
                    self._State = TokenState::DeviceFailed;
                    return PollStatus::CompletedErr( err.into());
                }
            };
            if let Err( err) = ValidateFiniteF32( scores, "decoder_logits")
            {
                self._State = TokenState::Idle;
                return PollStatus::CompletedErr( err);
            }
            self._Session._Scratch._Logits.MutArr().CopyFrom( scores);
        }
        self._State = TokenState::Ready( token);
        return PollStatus::CompletedOk;
    }

    // Publish the staged result
    fn  Publish( &mut self) -> Result< (), LabyrinthError>
    {
        let     TokenState::Ready( token) = self._State else
        {
            return Err( SlotError( "Token projection has no completed result"));
        };
        let     position = self._Session.Position();
        self._Session._Tokens[position] = token;
        self._Session.Publish( position + 1);
        self._State = TokenState::Idle;
        return Ok(());
    }

    /// Direct discard of a pending CUDA token waits before allowing its queue to be reused.
    /// The cycle runner drains by polling before calling this method.
    fn  Discard( &mut self)
    {
        if matches!( self._Input, TokenInput::Supplied(_)) { self._Input = TokenInput::Awaiting; }
        if self._State == TokenState::DeviceFailed { return; }
        if matches!( self._State, TokenState::Pending(_))
            && let Some( cuda) = &mut self._Cuda
            && cuda.Wait().and_then( |()| cuda.TakeOutput().map( |_| ())).is_err()
        {
            self._State = TokenState::DeviceFailed;
            return;
        }
        self._State = TokenState::Idle;
    }
}

impl Drop for DecoderTokenSlot< '_>
{
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self)
    {
        self.Discard();
    }
}

// Slot error
fn  SlotError( message: &str) -> LabyrinthError
{
    return LabyrinthError::New( LabyrinthErrorKind::BackendExecution, message);
}

//-------------------------------------------------------------------------------------------------
