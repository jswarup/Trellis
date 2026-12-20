// decoder/model.rs ------------------------------------------------------------------------------
//! Decoder configuration, optimizer kind, step reports, and prepared parameter layouts.

use super::*;
use crate::labyrinth::corpus::SplitMix64;
use crate::labyrinth::error::{ LabyrinthError, LabyrinthErrorKind };
use crate::labyrinth::tensor::{ CheckedF32Bytes, TensorDesc, ValidateFiniteF32 };
use crate::silo::{ Arr, Buff, Stash, USeg };

pub const K_DEFAULT_LAYER_NORM_EPS: f32 = 1e-5;

/// Optimizer algorithm and hyperparameters bound to a `DecoderRun` and serialized checkpoints.
#[derive( Clone, Copy, Debug, Default, PartialEq)]
pub enum OptimizerKind
{
    #[default]
    Sgd,
    Adam
    {
        beta1: f32,
        beta2: f32,
        eps:   f32,
    },
}

impl OptimizerKind
{
    // Default Adam
    pub const fn    DefaultAdam() -> Self
    {
        return Self::Adam { beta1: 0.9, beta2: 0.999, eps: 1e-8 };
    }

    // Validate the supplied data and limits
    pub fn  Validate( self) -> Result< (), LabyrinthError>
    {
        if let Self::Adam { beta1, beta2, eps } = self
            && (!beta1.is_finite() || !beta2.is_finite() || !eps.is_finite()
                || !( 0.0 < beta1 && beta1 < 1.0) || !( 0.0 < beta2 && beta2 < 1.0) || eps <= 0.0)
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "Adam optimizer requires 0 < beta1,beta2 < 1 and finite eps > 0",
            ));
        }
        return Ok( ());
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DecoderConfig
{
    pub vocab_size:     u32,
    pub context_len:    u32,
    pub model_width:    u32,
    pub num_heads:      u32,
    pub num_layers:     u32,
    pub ffn_width:      u32,
    pub batch_size:     u32,
    pub learning_rate:  f32,
    pub layer_norm_eps: f32,
}

impl DecoderConfig
{
    // Fixture default
    pub fn  FixtureDefault( batchSize: u32, learningRate: f32) -> Self
    {
        return Self {
            vocab_size:     crate::labyrinth::corpus::K_BYTE_VOCAB_SIZE,
            context_len:    32,
            model_width:    32,
            num_heads:      2,
            num_layers:     1,
            ffn_width:      128,
            batch_size:     batchSize,
            learning_rate:  learningRate,
            layer_norm_eps: K_DEFAULT_LAYER_NORM_EPS,
        };
    }
}

/// Terminal reason for a bounded decoder training or evaluation step.
#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecoderStopReason
{
    Completed,
    BudgetReached,
    Cancelled,
}

/// Bounded summary returned by a decoder training step or bounded run.
#[derive( Clone, Debug, PartialEq)]
pub struct DecoderStepReport
{
    pub revision:      u64,
    pub step:          u64,
    pub loss:          f32,
    pub valid_tokens:  u32,
    pub cursor:        u32,
    pub rng_state:     u64,
    pub stop_reason:   DecoderStopReason,
    pub backend_label: &'static str,
}

/// Metadata describing one contiguous parameter tensor inside a `DecoderRun`.
#[derive( Clone, Debug, PartialEq, Eq)]
pub struct ParamRegionInfo
{
    pub id:     u32,
    pub name:   String,
    pub shape:  TensorDesc,
    pub offset: u32,
    pub len:    u32,
}

//-------------------------------------------------------------------------------------------------

/// Parameter-region offsets for one transformer block within flat model storage.
#[derive( Clone, Copy, Debug)]
pub(crate) struct BlockOffsets
{
    pub(crate) ln1_gamma: u32,
    pub(crate) ln1_beta:  u32,
    pub(crate) wq:        u32,
    pub(crate) bq:        u32,
    pub(crate) wk:        u32,
    pub(crate) bk:        u32,
    pub(crate) wv:        u32,
    pub(crate) bv:        u32,
    pub(crate) wo:        u32,
    pub(crate) bo:        u32,
    pub(crate) ln2_gamma: u32,
    pub(crate) ln2_beta:  u32,
    pub(crate) w1:        u32,
    pub(crate) b1:        u32,
    pub(crate) w2:        u32,
    pub(crate) b2:        u32,
}

/// Read-only validated decoder topology, parameter inventory, and checked workspace sizes.
#[derive( Clone, Debug)]
pub struct PreparedDecoderModel
{
    pub(super) _Config:           DecoderConfig,
    pub(super) _HeadDim:          u32,
    pub(super) _TotalParams:      u32,
    pub(super) _ParamRegions:     Buff< ParamRegionInfo>,
    pub(super) _TokEmbOffset:     u32,
    pub(super) _PosEmbOffset:     u32,
    pub(super) _Blocks:           Buff< BlockOffsets>,
    pub(super) _LnFGammaOffset:   u32,
    pub(super) _LnFBetaOffset:    u32,
    pub(super) _WVocabOffset:     u32,
    pub(super) _BVocabOffset:     u32,
    pub(super) _BatchTokenDesc:   TensorDesc,
    pub(super) _ActivationDesc:   TensorDesc,
    pub(super) _AttnProbDesc:     TensorDesc,
    pub(super) _FfnHiddenDesc:    TensorDesc,
    pub(super) _LogitsDesc:       TensorDesc,
}

impl PreparedDecoderModel
{
    // Prepare resources for the next rendering pass
    pub fn  Prepare( config: DecoderConfig) -> Result< Self, LabyrinthError>
    {
        return Self::PrepareWithAllocationLimit( config, 512 * 1024 * 1024);
    }

    // Prepare with allocation limit
    pub(crate) fn PrepareWithAllocationLimit( config: DecoderConfig, maxBytes: usize) -> Result< Self, LabyrinthError>
    {
        if config.num_heads == 0
            || config.num_layers == 0
            || config.model_width == 0
            || !config.model_width.is_multiple_of( config.num_heads)
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "Model width must be non-zero and evenly divisible by attention head count",
            ));
        }
        if !config.learning_rate.is_finite() || config.learning_rate < 0.0
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::NonFiniteValue,
                "Learning rate must be finite and non-negative",
            ));
        }
        if !config.layer_norm_eps.is_finite() || config.layer_norm_eps <= 0.0
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::NonFiniteValue,
                "LayerNorm epsilon must be finite and strictly positive",
            ));
        }

        let     headDim = config.model_width / config.num_heads;
        let     batchTokenDesc = TensorDesc::Matrix( config.batch_size, config.context_len)?;
        let     seqTokens = batchTokenDesc.ElementCount();
        let     activationDesc = TensorDesc::Matrix( seqTokens, config.model_width)?;
        let     attnHeadsBatch = config.batch_size.checked_mul( config.num_heads).ok_or_else( || {
            LabyrinthError::New(
                LabyrinthErrorKind::ShapeOverflow,
                "Attention batch * heads overflows u32",
            )
        })?;
        let     attnPairs = attnHeadsBatch.checked_mul( config.context_len).ok_or_else( || {
            LabyrinthError::New(
                LabyrinthErrorKind::ShapeOverflow,
                "Attention batch * heads * context overflows u32",
            )
        })?;
        let     attnProbDesc = TensorDesc::Matrix( attnPairs, config.context_len)?;
        let     ffnHiddenDesc = TensorDesc::Matrix( seqTokens, config.ffn_width)?;
        let     logitsDesc = TensorDesc::Matrix( seqTokens, config.vocab_size)?;

        let     regionCount = config.num_layers.checked_mul( 16).and_then( |count| count.checked_add( 6))
            .ok_or_else( || LabyrinthError::New( LabyrinthErrorKind::ShapeOverflow, "Decoder tensor count overflows u32"))?;
        let     d = u128::from( config.model_width);
        let     f = u128::from( config.ffn_width);
        let     v = u128::from( config.vocab_size);
        let     c = u128::from( config.context_len);
        let     layers = u128::from( config.num_layers);
        let     params = 2 * v * d + c * d + 2 * d + v
            + layers * (4 * d * d + 9 * d + 2 * d * f + f);
        let     activation = u128::from( activationDesc.ElementCount());
        let     tokens = u128::from( seqTokens);
        let     hidden = u128::from( ffnHiddenDesc.ElementCount());
        let     attention = u128::from( attnProbDesc.ElementCount());
        let     logits = u128::from( logitsDesc.ElementCount());
        // Charge live/candidate/gradient/staged parameters, layer and shared workspaces,
        // batch tokens, and both copies of the prepared model's metadata.
        let     floats = 4 * params + layers * (10 * activation + 2 * tokens + attention + 2 * hidden)
            + 9 * activation + 3 * tokens + hidden + 2 * logits;
        let     metadata = 3 * u128::from( regionCount) * (size_of::< ParamRegionInfo>() as u128 + 64)
            + layers * (size_of::< LayerWorkspace>() + 3 * size_of::< BlockOffsets>()) as u128;
        let     bytes = floats * size_of::< f32>() as u128 + metadata;
        if bytes > maxBytes as u128
        {
            return Err( LabyrinthError::New( LabyrinthErrorKind::ShapeOverflow,
                format!( "Decoder needs {bytes} bytes of model and working storage, limit is {maxBytes}")));
        }
        let     mut regions = Stash::WithCapacity( regionCount);
        let     mut cursor = 0u32;

        let     mut pushRegion = |name: String, desc: TensorDesc| -> Result< u32, LabyrinthError> {
            let     offset = cursor;
            let     len = desc.ElementCount();
            let     next = cursor.checked_add( len).ok_or_else( || {
                LabyrinthError::New(
                    LabyrinthErrorKind::ShapeOverflow,
                    "Total parameter count overflows u32",
                )
            })?;
            let _ = CheckedF32Bytes( next)?;
            let     id = regions.Size();
            regions.Push( ParamRegionInfo {
                id,
                name,
                shape: desc,
                offset,
                len,
            });
            cursor = next;
            return Ok( offset);
        };

        let     d = config.model_width;
        let     f = config.ffn_width;
        let     v = config.vocab_size;
        let     c = config.context_len;

        let     tokEmbOffset = pushRegion(
            String::from( "tok_emb"),
            TensorDesc::Matrix( v, d)?,
        )?;
        let     posEmbOffset = pushRegion(
            String::from( "pos_emb"),
            TensorDesc::Matrix( c, d)?,
        )?;

        let     mut blocks = Stash::WithCapacity( config.num_layers);
        let     mut layer = 0u32;
        while layer < config.num_layers
        {
            let     prefix = format!( "b{}.", layer);
            let     vecD = TensorDesc::Vector( d)?;
            let     matDD = TensorDesc::Matrix( d, d)?;
            let     matFD = TensorDesc::Matrix( f, d)?;
            let     vecF = TensorDesc::Vector( f)?;
            let     matDF = TensorDesc::Matrix( d, f)?;

            let     offsets = BlockOffsets {
                ln1_gamma: pushRegion( format!( "{}ln1.gamma", prefix), vecD)?,
                ln1_beta:  pushRegion( format!( "{}ln1.beta", prefix), vecD)?,
                wq:        pushRegion( format!( "{}attn.wq", prefix), matDD)?,
                bq:        pushRegion( format!( "{}attn.bq", prefix), vecD)?,
                wk:        pushRegion( format!( "{}attn.wk", prefix), matDD)?,
                bk:        pushRegion( format!( "{}attn.bk", prefix), vecD)?,
                wv:        pushRegion( format!( "{}attn.wv", prefix), matDD)?,
                bv:        pushRegion( format!( "{}attn.bv", prefix), vecD)?,
                wo:        pushRegion( format!( "{}attn.wo", prefix), matDD)?,
                bo:        pushRegion( format!( "{}attn.bo", prefix), vecD)?,
                ln2_gamma: pushRegion( format!( "{}ln2.gamma", prefix), vecD)?,
                ln2_beta:  pushRegion( format!( "{}ln2.beta", prefix), vecD)?,
                w1:        pushRegion( format!( "{}ffn.w1", prefix), matFD)?,
                b1:        pushRegion( format!( "{}ffn.b1", prefix), vecF)?,
                w2:        pushRegion( format!( "{}ffn.w2", prefix), matDF)?,
                b2:        pushRegion( format!( "{}ffn.b2", prefix), vecD)?,
            };
            blocks.Push( offsets);
            layer += 1;
        }

        let     lnFGammaOffset = pushRegion( String::from( "ln_f.gamma"), TensorDesc::Vector( d)?)?;
        let     lnFBetaOffset = pushRegion( String::from( "ln_f.beta"), TensorDesc::Vector( d)?)?;
        let     wVocabOffset = pushRegion( String::from( "vocab.w"), TensorDesc::Matrix( v, d)?)?;
        let     bVocabOffset = pushRegion( String::from( "vocab.b"), TensorDesc::Vector( v)?)?;

        return Ok( Self {
            _Config:         config,
            _HeadDim:        headDim,
            _TotalParams:    cursor,
            _ParamRegions:   regions.IntoBuff(),
            _TokEmbOffset:   tokEmbOffset,
            _PosEmbOffset:   posEmbOffset,
            _Blocks:         blocks.IntoBuff(),
            _LnFGammaOffset: lnFGammaOffset,
            _LnFBetaOffset:  lnFBetaOffset,
            _WVocabOffset:   wVocabOffset,
            _BVocabOffset:   bVocabOffset,
            _BatchTokenDesc: batchTokenDesc,
            _ActivationDesc: activationDesc,
            _AttnProbDesc:   attnProbDesc,
            _FfnHiddenDesc:  ffnHiddenDesc,
            _LogitsDesc:     logitsDesc,
        });
    }

    #[inline]
    pub fn  Config( &self) -> &DecoderConfig
    {
        return &self._Config;
    }

    #[inline]
    pub fn  HeadDim( &self) -> u32
    {
        return self._HeadDim;
    }

    #[inline]
    pub fn  TotalParams( &self) -> u32
    {
        return self._TotalParams;
    }

    #[inline]
    pub fn  ParamRegions( &self) -> Arr< '_, ParamRegionInfo>
    {
        return self._ParamRegions.Arr();
    }

    #[inline]
    pub fn  BatchTokenDesc( &self) -> &TensorDesc
    {
        return &self._BatchTokenDesc;
    }

    #[inline]
    pub fn  LogitsDesc( &self) -> &TensorDesc
    {
        return &self._LogitsDesc;
    }

    #[inline]
    pub(crate) fn TokEmbOffset( &self) -> u32
    {
        return self._TokEmbOffset;
    }

    #[inline]
    pub(crate) fn PosEmbOffset( &self) -> u32
    {
        return self._PosEmbOffset;
    }

    #[inline]
    pub(crate) fn Blocks( &self) -> Arr< '_, BlockOffsets>
    {
        return self._Blocks.Arr();
    }

    #[inline]
    pub(crate) fn LnFGammaOffset( &self) -> u32
    {
        return self._LnFGammaOffset;
    }

    #[inline]
    pub(crate) fn LnFBetaOffset( &self) -> u32
    {
        return self._LnFBetaOffset;
    }

    #[inline]
    pub(crate) fn WVocabOffset( &self) -> u32
    {
        return self._WVocabOffset;
    }

    #[inline]
    pub(crate) fn BVocabOffset( &self) -> u32
    {
        return self._BVocabOffset;
    }

    /// Allocate a training run initialized deterministically from `seed`.
    pub fn  AllocInit( &self, seed: u64) -> Result< DecoderRun, LabyrinthError>
    {
        let     mut rng = SplitMix64::New( seed);
        let     mut params = Buff::FromDispenser( self._TotalParams, |_| 0.0f32);

        self._ParamRegions.Traverse( |region| {
            let     name = region.name.as_str();
            let     mut paramsMut = params.MutArr();
            let     mut slice = paramsMut.Slice( region.offset, region.len);
            if name.ends_with( ".gamma")
            {
                USeg::FromLen( region.len).Traverse( |i| slice[i] = 1.0f32);
            }
            else if name.ends_with( ".beta")
                || name.ends_with( ".bq")
                || name.ends_with( ".bk")
                || name.ends_with( ".bv")
                || name.ends_with( ".bo")
                || name.ends_with( ".b1")
                || name.ends_with( ".b2")
                || name == "vocab.b"
            {
                USeg::FromLen( region.len).Traverse( |i| slice[i] = 0.0f32);
            }
            else
            {
                let     fanIn = if region.shape.Shape().Rank() == 2
                {
                    region.shape.Shape().Dim( 1)
                }
                else
                {
                    self._Config.model_width
                };
                let     scale = ( 1.0f32 / ( fanIn as f32).sqrt()).min( 0.25f32);
                USeg::FromLen( region.len).Traverse( |i| {
                    slice[i] = rng.NextSignedF32( scale);
                });
            }
        });

        return self.AllocWithParams( params.Arr(), 0, 0, 0, rng.State());
    }

    // Allocate with parameters
    pub fn  AllocWithParams(
        &self,
        params: Arr< '_, f32>,
        step: u64,
        revision: u64,
        cursor: u32,
        rngState: u64,
    ) -> Result< DecoderRun, LabyrinthError>
    {
        if params.Len() != self._TotalParams
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::ElementCountMismatch,
                format!(
                    "Decoder parameter count mismatch: expected {}, got {}",
                    self._TotalParams,
                    params.Len()
                ),
            ));
        }
        ValidateFiniteF32( params, "decoder_params")?;

        let     live = Buff::FromArr( params);
        let     candidate = Buff::FromArr( params);
        let     grad = Buff::FromDispenser( self._TotalParams, |_| 0.0f32);
        let     workspace = DecoderWorkspace::New( self);

        return Ok( DecoderRun {
            _Model:             self.clone(),
            _Params:            live,
            _Candidate:         candidate,
            _Grad:              grad,
            _Workspace:         workspace,
            _Step:              step,
            _Revision:          revision,
            _Cursor:            cursor,
            _Rng:               SplitMix64::New( rngState),
            _CorpusFingerprint: None,
            _Optimizer:         OptimizerKind::Sgd,
            _Moment1:           Buff::New(),
            _Moment2:           Buff::New(),
            _CandidateM1:       Buff::New(),
            _CandidateM2:       Buff::New(),
            _LastLoss:          0.0f32,
            _StagedLoss:        0.0f32,
            _StagedValid:       0,
            _StagedCursor:      cursor,
            _HasStaged:         false,
        });
    }

    // Allocate init with optimizer
    pub fn  AllocInitWithOptimizer(
        &self, seed: u64, optimizer: OptimizerKind,
    ) -> Result< DecoderRun, LabyrinthError>
    {
        return self.AllocInit( seed)?.WithOptimizer( optimizer);
    }
}

