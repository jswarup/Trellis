// decoder_command.rs -----------------------------------------------------------------------------

use std::time::{ Duration, Instant };

use crate::heist::CancellationToken;
use crate::labyrinth::cosim::{ CommandExecution, CommandId, CommandReport, DeviceReply, RunCommand, ValidateCommandId };
use crate::labyrinth::error::{ LabyrinthError, LabyrinthErrorKind };
use crate::silo::{ Arr, Buff };
use crate::swarm::CudaOxideEngine;
use crate::swarm::cuda_engine::CudaPreparedAffine;

use super::{
    DecoderInference, GenerationReport, GenerationRequest, K_BOS_TOKEN, ProjectVocabularyCpu,
    ValidateTokens, VocabularyParameters, VocabularyProjection,
};

// Tagged vocabulary-projection commands and backend-specific transfer metrics.

//-------------------------------------------------------------------------------------------------

/// Copies and buffers explicitly owned by one prepared CUDA vocabulary projection.
#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecoderProjectionMetrics
{
    pub launches:            u32,
    pub weight_upload_bytes: u64,
    pub input_upload_bytes:  u64,
    pub score_readback_bytes: u64,
    pub device_buffer_bytes: u64,
    pub pinned_host_bytes:   u64,
    pub preparation_elapsed: Duration,
}

/// Result record returned by a completed vocabulary-projection command.
pub struct DecoderCommandOutput
{
    pub generated_tokens: Buff< u32>,
    pub scores:           Buff< f32>,
    pub generation:       GenerationReport,
    pub projection:       Option< DecoderProjectionMetrics>,
}

/// One bounded prefill-and-generate command. Only accepted controller results escape the worker.
pub struct DecoderCommand
{
    _Id:      CommandId,
    _Session: DecoderInference,
    _Prompt:  Buff< u32>,
    _Request: GenerationRequest,
}

impl DecoderCommand
{
    // Prepare resources for the next rendering pass
    pub fn  Prepare(
        id: CommandId, session: DecoderInference, prompt: Arr< '_, u32>, request: GenerationRequest,
    ) -> Result< Self, LabyrinthError>
    {
        ValidateCommandId( id)?;
        if id.revision != session.Revision() || session.Position() != 0
            || prompt.Len().max( 1) > request.context_limit || request.context_limit > session.Capacity()
        {
            return Err( LabyrinthError::New( LabyrinthErrorKind::InvalidDimension,
                "Decoder command needs an empty session, a matching revision, and a prompt within its context limit",
            ));
        }
        let     bos = [K_BOS_TOKEN];
        let     prompt = if prompt.IsEmpty() { Arr::from( &bos) } else { prompt };
        ValidateTokens( prompt, session._Model.Config().vocab_size, false)?;
        return Ok( Self { _Id: id, _Session: session, _Prompt: Buff::FromArr( prompt), _Request: request });
    }

    // Execute the prepared operation
    pub fn  Run(
        self, execution: CommandExecution, maxTicks: u32, wallBudget: Duration, cancel: &CancellationToken,
    ) -> CommandReport< DecoderCommandOutput>
    {
        let     id = self._Id;
        return RunCommand( self, id, execution, maxTicks, wallBudget, cancel, move |mut command, deadline, token| {
            if matches!( execution, CommandExecution::Cpu | CommandExecution::RubeCpu)
            {
                let     result = command.Execute( token, &mut |input, parameters, output| {
                    CheckActive( deadline, token)?;
                    return ProjectVocabularyCpu( input, parameters, output);
                });
                return DeviceReply::New( id, false, result);
            }
            return command.ExecuteCuda( deadline, token, || {});
        });
    }

    // Run and cancel after submit
    #[cfg( feature = "tests")]
    pub(in crate::atrium::labyrinth) fn RunAndCancelAfterSubmit(
        self, cancel: &CancellationToken,
    ) -> CommandReport< DecoderCommandOutput>
    {
        let     id = self._Id;
        return RunCommand( self, id, CommandExecution::RubeCuda, 5, Duration::from_secs( 10), cancel,
            |mut command, deadline, token| command.ExecuteCuda( deadline, token, || token.Cancel()),
        );
    }

    // Execute the prepared work
    fn  Execute(
        &mut self, cancel: &CancellationToken, project: &mut VocabularyProjection< '_>,
    ) -> Result< DecoderCommandOutput, LabyrinthError>
    {
        self._Session.PrefillWith( self._Prompt.Arr(), Some( cancel), project)?;
        let     generation = self._Session.GenerateWith( self._Request, Some( cancel), project)?;
        return Ok( DecoderCommandOutput {
            generated_tokens: Buff::FromArr( self._Session.GeneratedTokens()),
            scores:           Buff::FromArr( self._Session.Scores()),
            generation,
            projection:       None,
        });
    }

    // Execute CUDA
    fn  ExecuteCuda(
        &mut self, deadline: Instant, cancel: &CancellationToken, mut onSubmit: impl FnMut(),
    ) -> DeviceReply< DecoderCommandOutput>
    {
        let     mut launches = 0;
        let     work = (|| {
            let     preparation = Instant::now();
            let     config = *self._Session._Model.Config();
            let     engine = CudaOxideEngine::New()?;
            let     (weights, bias) = VocabularyParameters( &self._Session._Model, self._Session._Params.Arr());
            let     mut projection = CudaPreparedAffine::PrepareLinear(
                &engine, [1, config.model_width, config.vocab_size], weights, bias,
            )?;
            let     preparationElapsed = preparation.elapsed();
            let     weightBytes = projection.InitialBytesUploaded();
            let     inputBytes = u64::from( config.model_width) * 4;
            let     scoreBytes = u64::from( config.vocab_size) * 4;

            let     mut result = self.Execute( cancel, &mut |input, _, mut output| {
                CheckActive( deadline, cancel)?;
                projection.Submit( input)?;
                launches += 1;
                onSubmit();
                CheckActive( deadline, cancel)?;
                while !projection.Poll()?
                {
                    CheckActive( deadline, cancel)?;
                    std::thread::yield_now();
                }
                CheckActive( deadline, cancel)?;
                let     scores = projection.TakeOutput()?;
                scores.USeg().Traverse( |index| output[index] = scores[index]);
                return Ok(());
            })?;
            result.projection = Some( DecoderProjectionMetrics {
                launches,
                weight_upload_bytes:  weightBytes,
                input_upload_bytes:   inputBytes * u64::from( launches),
                score_readback_bytes: scoreBytes * u64::from( launches),
                device_buffer_bytes:  weightBytes + inputBytes + scoreBytes,
                pinned_host_bytes:    inputBytes + scoreBytes,
                preparation_elapsed: preparationElapsed,
            });
            result.generation.backend_label = "cuda-vocab-projection";
            return Ok( result);
        })();
        return DeviceReply::New( self._Id, launches != 0, work);
    }
}

//-------------------------------------------------------------------------------------------------

// Check active
fn  CheckActive( deadline: Instant, cancel: &CancellationToken) -> Result< (), LabyrinthError>
{
    if cancel.IsCancelled()
    {
        return Err( LabyrinthError::New( LabyrinthErrorKind::Cancelled, "Decoder command cancelled"));
    }
    if Instant::now() >= deadline
    {
        return Err( LabyrinthError::New( LabyrinthErrorKind::BackendExecution, "Decoder command wall budget expired"));
    }
    return Ok(());
}

//-------------------------------------------------------------------------------------------------
