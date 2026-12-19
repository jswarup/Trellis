// generation.rs ----------------------------------------------------------------------------------

use std::time::{ Duration, Instant };

use crate::labyrinth::corpus::{ K_BOS_TOKEN, K_EOS_TOKEN };

use super::{
    AddIntoMut, Arr, AttentionHeadForward, Buff, CancellationToken, DecoderRun,
    EmbedToken, LabyrinthError, LabyrinthErrorKind, LayerNormRow, LinearForward, MutArr,
    PreparedDecoderModel, USeg, ValidateFiniteF32, ValidateTokens,
};

//-------------------------------------------------------------------------------------------------

#[path = "decoder_command.rs"]
mod command;
#[path = "decoder_cycle.rs"]
mod cycle;
pub use cycle::DecoderTokenSlot;
pub use command::{ DecoderCommand, DecoderCommandOutput, DecoderProjectionMetrics };

// CPU autoregressive inference with accepted-prefix state and per-layer key/value caches.

//-------------------------------------------------------------------------------------------------

type VocabularyProjection< 'a> = dyn FnMut(
    Arr< '_, f32>, (Arr< '_, f32>, Arr< '_, f32>), MutArr< '_, f32>,
) -> Result< (), LabyrinthError> + 'a;

#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub enum GenerationStopReason
{
    BudgetReached,
    EndMarker,
    ContextLimit,
    Cancelled,
}

/// A bounded request against the session's current accepted prefix.
#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub struct GenerationRequest
{
    pub request_id:     u64,
    pub max_new_tokens: u32,
    pub context_limit:  u32,
}

/// Outcome record for a bounded generation request, including accepted position and timing.
#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub struct GenerationReport
{
    pub request_id:    u64,
    pub revision:      u64,
    pub requested:     u32,
    pub generated:     u32,
    pub position:      u32,
    pub stop_reason:   GenerationStopReason,
    pub backend_label: &'static str,
    pub elapsed:       Duration,
}

//-------------------------------------------------------------------------------------------------

/// Owns the cached attention keys and values for one decoder layer.
struct LayerCache
{
    _Keys:   Buff< f32>,
    _Values: Buff< f32>,
}

/// Owns reusable temporary buffers for a CPU decoder token step.
struct InferenceScratch
{
    _Hidden:      Buff< f32>,
    _Normalized:  Buff< f32>,
    _NormScratch: Buff< f32>,
    _Query:       Buff< f32>,
    _Attention:   Buff< f32>,
    _Residual:    Buff< f32>,
    _Ffn:         Buff< f32>,
    _Probs:       Buff< f32>,
    _Logits:      Buff< f32>,
}

/// A single CPU inference session. The accepted position bounds cache and token visibility.
pub struct DecoderInference
{
    _Model:          PreparedDecoderModel,
    _Params:         Buff< f32>,
    _Revision:       u64,
    _Cache:          Buff< LayerCache>,
    _Scratch:        InferenceScratch,
    _Tokens:         Buff< u32>,
    _Logits:         Buff< f32>,
    _Position:       u32,
    _PromptLength:   u32,
}

impl DecoderRun
{
    /// Copy the accepted weights so later training steps can proceed independently.
    pub fn  AllocInference( &self, contextCapacity: u32) -> Result< DecoderInference, LabyrinthError>
    {
        return DecoderInference::New(
            self.Model().clone(), Buff::FromArr( self.Params()), self.Revision(), contextCapacity,
        );
    }
}

impl DecoderInference
{
    // Construct DecoderInference
    pub(in super::super) fn New(
        model: PreparedDecoderModel, params: Buff< f32>, revision: u64, capacity: u32,
    ) -> Result< Self, LabyrinthError>
    {
        let     cfg = *model.Config();
        if capacity == 0 || capacity > cfg.context_len
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension, "Inference capacity must fit the prepared context",
            ));
        }
        // Preparation already checks a full batch's context-by-width activation and a
        // larger training footprint. An inference cache holds just two rows per position and layer.
        let     cacheLength = capacity * cfg.model_width;
        let     values = |length| Buff::FromDispenser( length, |_| 0.0f32);
        let     cache = Buff::FromDispenser( cfg.num_layers, |_| LayerCache {
            _Keys: values( cacheLength), _Values: values( cacheLength),
        });
        let     scratch = InferenceScratch {
            _Hidden:      values( cfg.model_width),
            _Normalized:  values( cfg.model_width),
            _NormScratch: values( cfg.model_width),
            _Query:       values( cfg.model_width),
            _Attention:   values( cfg.model_width),
            _Residual:    values( cfg.model_width),
            _Ffn:         values( cfg.ffn_width),
            _Probs:       values( capacity),
            _Logits:      values( cfg.vocab_size),
        };
        return Ok( Self {
            _Model:        model,
            _Params:       params,
            _Revision:     revision,
            _Cache:        cache,
            _Scratch:      scratch,
            _Tokens:       Buff::FromDispenser( capacity, |_| 0u32),
            _Logits:       values( cfg.vocab_size),
            _Position:     0,
            _PromptLength: 0,
        });
    }

    pub fn  Revision( &self) -> u64 { return self._Revision; }
    pub fn  Position( &self) -> u32 { return self._Position; }
    pub fn  Capacity( &self) -> u32 { return self._Tokens.Len(); }

    pub fn  Tokens( &self) -> Arr< '_, u32>
    {
        return self._Tokens.Arr().Slice( 0, self._Position);
    }

    pub fn  GeneratedTokens( &self) -> Arr< '_, u32>
    {
        return self.Tokens().Slice( self._PromptLength, self._Position - self._PromptLength);
    }

    /// Scores after the last committed position. Empty until a prompt has been accepted.
    pub fn  Scores( &self) -> Arr< '_, f32>
    {
        if self._Position == 0
        {
            return Arr::default();
        }
        return self._Logits.Arr();
    }

    /// Accept the exact prompt, or use BOS if it is empty. A failed prefill can be retried.
    pub fn  Prefill(
        &mut self, prompt: Arr< '_, u32>, cancel: Option< &CancellationToken>,
    ) -> Result< (), LabyrinthError>
    {
        return self.PrefillWith( prompt, cancel, &mut ProjectVocabularyCpu);
    }

    // Populate the cache using the supplied vocabulary projection
    fn  PrefillWith(
        &mut self, prompt: Arr< '_, u32>, cancel: Option< &CancellationToken>,
        project: &mut VocabularyProjection< '_>,
    ) -> Result< (), LabyrinthError>
    {
        let     bos = [K_BOS_TOKEN];
        let     prompt = if prompt.IsEmpty() { Arr::from( &bos) } else { prompt };
        if self._Position != 0 || prompt.Len() > self.Capacity()
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension, "Prefill needs an empty session and a prompt within capacity",
            ));
        }
        ValidateTokens( prompt, self._Model.Config().vocab_size, false)?;
        let     mut position = 0;
        while position < prompt.Len() && !cancel.is_some_and( CancellationToken::IsCancelled)
        {
            self.StageToken( prompt[position], position, project)?;
            position += 1;
        }
        if cancel.is_some_and( CancellationToken::IsCancelled)
        {
            return Err( LabyrinthError::New( LabyrinthErrorKind::Cancelled, "Decoder prefill cancelled"));
        }
        prompt.USeg().Traverse( |index| self._Tokens[index] = prompt[index]);
        self._PromptLength = prompt.Len();
        self.Publish( prompt.Len());
        return Ok( ());
    }

    /// Advance the greedy session. A rejected append leaves the previous token, scores and cache
    /// prefix accepted. Use a budget of one to step the simulation a token at a time.
    pub fn  Generate(
        &mut self, request: GenerationRequest, cancel: Option< &CancellationToken>,
    ) -> Result< GenerationReport, LabyrinthError>
    {
        return self.GenerateWith( request, cancel, &mut ProjectVocabularyCpu);
    }

    // Generate tokens using the supplied vocabulary projection
    fn  GenerateWith(
        &mut self, request: GenerationRequest, cancel: Option< &CancellationToken>,
        project: &mut VocabularyProjection< '_>,
    ) -> Result< GenerationReport, LabyrinthError>
    {
        if self._Position == 0 || request.context_limit < self._Position || request.context_limit > self.Capacity()
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension, "Generation needs an accepted prompt within the requested context",
            ));
        }
        let     start = Instant::now();
        let     initialPosition = self._Position;
        let     reason = loop
        {
            if self._Tokens[self._Position - 1] == K_EOS_TOKEN
            {
                break GenerationStopReason::EndMarker;
            }
            if self._Position == request.context_limit
            {
                break GenerationStopReason::ContextLimit;
            }
            if self._Position - initialPosition == request.max_new_tokens
            {
                break GenerationStopReason::BudgetReached;
            }
            if cancel.is_some_and( CancellationToken::IsCancelled)
            {
                break GenerationStopReason::Cancelled;
            }
            let     token = self.GreedyToken();
            self.StageToken( token, self._Position, project)?;
            if cancel.is_some_and( CancellationToken::IsCancelled)
            {
                break GenerationStopReason::Cancelled;
            }
            self._Tokens[self._Position] = token;
            self.Publish( self._Position + 1);
        };
        return Ok( GenerationReport {
            request_id:    request.request_id,
            revision:      self._Revision,
            requested:     request.max_new_tokens,
            generated:     self._Position - initialPosition,
            position:      self._Position,
            stop_reason:   reason,
            backend_label: "cpu",
            elapsed:       start.elapsed(),
        });
    }

    // Traverse vocabulary scores and select the highest-scoring token
    fn  GreedyToken( &self) -> u32
    {
        let     scores = self.Scores();
        let     mut best = 0;
        scores.USeg().Traverse( |id| {
            if scores[id] > scores[best]
            {
                best = id;
            }
        });
        return best;
    }

    // Publish the staged result
    fn  Publish( &mut self, position: u32)
    {
        std::mem::swap( &mut self._Logits, &mut self._Scratch._Logits);
        self._Position = position;
    }

    // Stage hidden state and logits for one candidate token
    fn  StageToken(
        &mut self, token: u32, position: u32, project: &mut VocabularyProjection< '_>,
    ) -> Result< (), LabyrinthError>
    {
        self.StageHidden( token, position)?;
        project(
            self._Scratch._Normalized.Arr(),
            VocabularyParameters( &self._Model, self._Params.Arr()),
            self._Scratch._Logits.MutArr(),
        )?;
        return ValidateFiniteF32( self._Scratch._Logits.Arr(), "decoder_logits");
    }

    // Compute candidate hidden state without publishing the token position
    fn  StageHidden( &mut self, token: u32, position: u32) -> Result< (), LabyrinthError>
    {
        let     model = &self._Model;
        let     params = self._Params.Arr();
        let     cfg = model.Config();
        let     width = cfg.model_width;
        let     headDim = model.HeadDim();
        let     ffnWidth = cfg.ffn_width;
        let     scratch = &mut self._Scratch;
        let     rowStart = position * width;
        let     prefixLength = rowStart + width;
        EmbedToken(
            params.Slice( model._TokEmbOffset + token * width, width),
            params.Slice( model._PosEmbOffset + rowStart, width),
            scratch._Hidden.MutArr(),
        );

        let     mut layer = 0;
        while layer < cfg.num_layers
        {
            let     block = model._Blocks[layer];
            let     cache = &mut self._Cache[layer];
            let     (mut keys, _) = cache._Keys.MutArr().SplitAt( prefixLength);
            let     (mut values, _) = cache._Values.MutArr().SplitAt( prefixLength);

            LayerNormRow(
                scratch._Hidden.Arr(), params.Slice( block.ln1_gamma, width), params.Slice( block.ln1_beta, width),
                scratch._Normalized.MutArr(), scratch._NormScratch.MutArr(), cfg.layer_norm_eps,
            );
            let     normalized = scratch._Normalized.Arr();
            ProjectRow( normalized, params, block.wq, block.bq, scratch._Query.MutArr());
            ProjectRow( normalized, params, block.wk, block.bk, keys.Slice( rowStart, width));
            ProjectRow( normalized, params, block.wv, block.bv, values.Slice( rowStart, width));
            ValidateFiniteF32( keys.Arr().Slice( rowStart, width), "decoder_cache_key")?;
            ValidateFiniteF32( values.Arr().Slice( rowStart, width), "decoder_cache_value")?;

            USeg::FromLen( cfg.num_heads).Traverse( |head| {
                let     offset = head * headDim;
                AttentionHeadForward(
                    scratch._Query.Arr().Slice( offset, headDim), keys.Arr(), values.Arr(), width, offset,
                    scratch._Probs.MutArr().Slice( 0, position + 1),
                    scratch._Attention.MutArr().Slice( offset, headDim),
                );
            });
            ProjectRow( scratch._Attention.Arr(), params, block.wo, block.bo, scratch._Residual.MutArr());
            AddIntoMut( scratch._Hidden.Arr(), scratch._Residual.MutArr());

            LayerNormRow(
                scratch._Residual.Arr(), params.Slice( block.ln2_gamma, width), params.Slice( block.ln2_beta, width),
                scratch._Normalized.MutArr(), scratch._NormScratch.MutArr(), cfg.layer_norm_eps,
            );
            ProjectRow( scratch._Normalized.Arr(), params, block.w1, block.b1, scratch._Ffn.MutArr());
            USeg::FromLen( ffnWidth).Traverse( |index| {
                scratch._Ffn[index] = super::Relu( scratch._Ffn[index]);
            });
            ProjectRow( scratch._Ffn.Arr(), params, block.w2, block.b2, scratch._Hidden.MutArr());
            AddIntoMut( scratch._Residual.Arr(), scratch._Hidden.MutArr());
            layer += 1;
        }

        LayerNormRow(
            scratch._Hidden.Arr(), params.Slice( model._LnFGammaOffset, width), params.Slice( model._LnFBetaOffset, width),
            scratch._Normalized.MutArr(), scratch._NormScratch.MutArr(), cfg.layer_norm_eps,
        );
        return Ok(());
    }
}

//-------------------------------------------------------------------------------------------------

// Locate vocabulary weights and bias within the flat parameter storage
fn  VocabularyParameters< 'a>(
    model: &PreparedDecoderModel, params: Arr< 'a, f32>,
) -> (Arr< 'a, f32>, Arr< 'a, f32>)
{
    let     cfg = model.Config();
    return (
        params.Slice( model._WVocabOffset, cfg.vocab_size * cfg.model_width),
        params.Slice( model._BVocabOffset, cfg.vocab_size),
    );
}

// Compute vocabulary logits on the CPU
fn  ProjectVocabularyCpu(
    input: Arr< '_, f32>, (weights, bias): (Arr< '_, f32>, Arr< '_, f32>), output: MutArr< '_, f32>,
) -> Result< (), LabyrinthError>
{
    let     outWidth = output.Len();
    LinearForward( input, weights, bias, output, 1, input.Len(), outWidth, 1);
    return Ok(());
}

// Apply one dense projection row to the output
fn  ProjectRow(
    input: Arr< '_, f32>, params: Arr< '_, f32>, weightOffset: u32, biasOffset: u32, output: MutArr< '_, f32>,
)
{
    let     width = input.Len();
    let     outWidth = output.Len();
    return LinearForward(
        input, params.Slice( weightOffset, width * outWidth), params.Slice( biasOffset, outWidth),
        output, 1, width, outWidth, 1,
    );
}

//-------------------------------------------------------------------------------------------------
