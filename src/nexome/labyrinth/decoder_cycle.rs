// decoder_cycle.rs -------------------------------------------------------------------------------

use crate::simulation::{ IStagedWork, PollStatus };
use crate::swarm::{ CudaOxideEngine, cuda_engine::CudaPreparedAffine };

use super::{
    DecoderInference, K_EOS_TOKEN, LabyrinthError, LabyrinthErrorKind,
    ProjectVocabularyCpu, ValidateFiniteF32, VocabularyParameters,
};

//-------------------------------------------------------------------------------------------------

#[derive( Clone, Copy, PartialEq, Eq)]
enum TokenState
{
    Idle,
    Pending( u32),
    Ready( u32),
    DeviceFailed,
}

/// Borrows one prefilled session for a sequence of single-token transfers.
/// Only Publish advances the accepted token and cache prefix.
pub struct DecoderTokenSlot< 'a>
{
    _Session: &'a mut DecoderInference,
    _Cuda:    Option< CudaPreparedAffine< 'a>>,
    _State:   TokenState,
}

impl< 'a> DecoderTokenSlot< 'a>
{
    pub fn  Cpu( session: &'a mut DecoderInference) -> Self
    {
        return Self { _Session: session, _Cuda: None, _State: TokenState::Idle };
    }

    /// The caller owns the engine. The slot owns one prepared queue and its pinned staging.
    pub fn  Cuda( session: &'a mut DecoderInference, engine: &'a CudaOxideEngine) -> Result< Self, LabyrinthError>
    {
        let     cfg = session._Model.Config();
        let     (weights, bias) = VocabularyParameters( &session._Model, session._Params.Arr());
        let     prepared = CudaPreparedAffine::PrepareLinear(
            engine, [1, cfg.model_width, cfg.vocab_size], weights, bias,
        )?;
        return Ok( Self { _Session: session, _Cuda: Some( prepared), _State: TokenState::Idle });
    }

    pub fn  Session( &self) -> &DecoderInference { return self._Session; }
}

impl IStagedWork for DecoderTokenSlot< '_>
{
    type Error = LabyrinthError;

    fn  CanSubmit( &self) -> bool
    {
        let     session = &self._Session;
        return self._State == TokenState::Idle && session.Position() > 0 && session.Position() < session.Capacity()
            && session.Tokens()[session.Position() - 1] != K_EOS_TOKEN;
    }

    fn  Submit( &mut self) -> Result< (), LabyrinthError>
    {
        if !self.CanSubmit() { return Err( SlotError( "Decoder token slot cannot accept a token")); }
        let     session = &mut self._Session;
        let     token = session.GreedyToken();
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

fn  SlotError( message: &str) -> LabyrinthError
{
    return LabyrinthError::New( LabyrinthErrorKind::BackendExecution, message);
}

//-------------------------------------------------------------------------------------------------
