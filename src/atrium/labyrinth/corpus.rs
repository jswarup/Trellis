// corpus.rs --------------------------------------------------------------------------------------
use crate::labyrinth::error::{ LabyrinthError, LabyrinthErrorKind };
use crate::silo::{ Arr, Buff, MutArr, Stash, USeg };

// Owned byte-token corpora, deterministic sampling, and packed batch preparation.

//-------------------------------------------------------------------------------------------------

pub const K_BYTE_VOCAB_SIZE: u32 = 258;
pub const K_BOS_TOKEN: u32 = 256;
pub const K_EOS_TOKEN: u32 = 257;
pub const K_IGNORE_TARGET: u32 = u32::MAX;

//-------------------------------------------------------------------------------------------------

/// Deterministic 64-bit SplitMix PRNG whose state is explicitly serializable in checkpoints.
#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplitMix64
{
    _State: u64,
}

impl SplitMix64
{
    // Construct SplitMix64
    pub const fn    New( seed: u64) -> Self
    {
        return Self { _State: seed };
    }

    #[inline]
    pub const fn    State( &self) -> u64
    {
        return self._State;
    }

    // Advance the deterministic generator and return a u64
    pub fn  NextU64( &mut self) -> u64
    {
        self._State = self._State.wrapping_add( 0x9E37_79B9_7F4A_7C15);
        let     mut z = self._State;
        z = ( z ^ ( z >> 30)).wrapping_mul( 0xBF58_476D_1CE4_E5B9);
        z = ( z ^ ( z >> 27)).wrapping_mul( 0x94D0_49BB_1331_11EB);
        return z ^ ( z >> 31);
    }

    // Sample a bounded value from the deterministic generator
    pub fn  NextBound( &mut self, bound: u32) -> u32
    {
        if bound <= 1
        {
            return 0;
        }
        return ( self.NextU64() % u64::from( bound)) as u32;
    }

    /// Uniform `f32` in `[-scale, scale]` for deterministic parameter initialization.
    pub fn  NextSignedF32( &mut self, scale: f32) -> f32
    {
        let     unit = ( ( self.NextU64() >> 40) as f32) / 16_777_216.0f32;
        return ( unit * 2.0f32 - 1.0f32) * scale;
    }
}

//-------------------------------------------------------------------------------------------------

/// Frame one byte sequence with explicit BOS (`256`) and EOS (`257`) boundary markers.
pub fn  EncodeFramedDocument( bytes: Arr< '_, u8>) -> Buff< u32>
{
    let     len = bytes.Len();
    let     total = len.checked_add( 2).expect( "Document token count overflows u32");
    return Buff::FromDispenser( total, |idx| {
        if idx == 0
        {
            return K_BOS_TOKEN;
        }
        if idx == total - 1
        {
            return K_EOS_TOKEN;
        }
        return u32::from( bytes[idx - 1]);
    });
}

/// Decode byte tokens (`0..=255`), validating against `K_BYTE_VOCAB_SIZE` and skipping BOS/EOS.
pub fn  DecodeByteTokens( tokens: Arr< '_, u32>) -> Result< Buff< u8>, LabyrinthError>
{
    let     mut stash = Stash::WithCapacity( tokens.Len());
    let     mut bad = u32::MAX;
    let     valid = tokens.USeg().Span( |idx| {
        let     tok = tokens[idx];
        if tok >= K_BYTE_VOCAB_SIZE
        {
            bad = tok;
            return false;
        }
        if tok < 256
        {
            stash.Push( tok as u8);
        }
        return true;
    });
    if !valid
    {
        return Err( LabyrinthError::New(
            LabyrinthErrorKind::InvalidDimension,
            format!( "Token ID {} exceeds byte vocabulary size {}", bad, K_BYTE_VOCAB_SIZE),
        ));
    }
    return Ok( stash.IntoBuff());
}

//-------------------------------------------------------------------------------------------------

/// Document-split local byte corpus producing single-document shifted `[context]` windows.
#[derive( Clone)]
pub struct ByteCorpus
{
    _TrainDocs:    Buff< Buff< u32>>,
    _ValDocs:      Buff< Buff< u32>>,
    _ContextLen:   u32,
    _TrainWindows: u32,
    _ValWindows:   u32,
    _Fingerprint:  u64,
}

impl ByteCorpus
{
    // Construct from documents
    pub fn  FromDocuments(
        trainDocs: Arr< '_, Arr< '_, u8>>,
        valDocs: Arr< '_, Arr< '_, u8>>,
        contextLen: u32,
    ) -> Result< Self, LabyrinthError>
    {
        if contextLen == 0
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "Corpus context length must be non-zero",
            ));
        }
        if trainDocs.IsEmpty() || valDocs.IsEmpty()
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "Corpus requires non-empty training and validation document splits",
            ));
        }

        let     minTokens = contextLen.checked_add( 1).ok_or_else( || {
            LabyrinthError::New(
                LabyrinthErrorKind::ShapeOverflow,
                "Context window length overflows u32",
            )
        })?;

        let     ( trainEncoded, trainWins) = EncodeSplit( trainDocs, minTokens, "training")?;
        let     ( valEncoded, valWins) = EncodeSplit( valDocs, minTokens, "validation")?;
        // Stable FNV-1a over the context and both ordered, length-framed document splits.
        let     mut fingerprint = 0xcbf2_9ce4_8422_2325u64;
        let     mut mix = |value: u32| {
            let     bytes = value.to_le_bytes();
            Arr::from( &bytes).USeg().Traverse( |idx| {
                fingerprint = (fingerprint ^ u64::from( bytes[idx as usize])).wrapping_mul( 0x0100_0000_01b3);
            });
        };
        mix( contextLen);
        Arr::from( &[&trainEncoded, &valEncoded]).USeg().Traverse( |split| {
            let     docs = [&trainEncoded, &valEncoded][split as usize];
            mix( docs.Len());
            docs.USeg().Traverse( |idx| {
                let     doc = &docs[idx];
                mix( doc.Len());
                doc.USeg().Traverse( |pos| mix( doc[pos]));
            });
        });

        return Ok( Self {
            _TrainDocs:    trainEncoded,
            _ValDocs:      valEncoded,
            _ContextLen:   contextLen,
            _TrainWindows: trainWins,
            _ValWindows:   valWins,
            _Fingerprint:  fingerprint,
        });
    }

    // Default fixture
    pub fn  DefaultFixture( contextLen: u32) -> Result< Self, LabyrinthError>
    {
        let     trainSamples: [&[u8]; 8] = [
            b"trellis::step(00) -> state=ready, loss=0.50, next=ok; ",
            b"trellis::step(01) -> state=ready, loss=0.40, next=ok; ",
            b"trellis::step(02) -> state=ready, loss=0.30, next=ok; ",
            b"trellis::step(03) -> state=ready, loss=0.20, next=ok; ",
            b"node=alpha port=in0 val=1 -> edge=ok; node=beta port=out0; ",
            b"node=alpha port=in1 val=2 -> edge=ok; node=beta port=out1; ",
            b"node=gamma port=in0 val=3 -> edge=ok; node=delta port=out0; ",
            b"node=gamma port=in1 val=4 -> edge=ok; node=delta port=out1; ",
        ];
        let     valSamples: [&[u8]; 2] = [
            b"trellis::step(04) -> state=ready, loss=0.10, next=ok; ",
            b"node=alpha port=in2 val=5 -> edge=ok; node=beta port=out2; ",
        ];
        let     trainArrs = Buff::FromDispenser( trainSamples.len() as u32, |i| {
            Arr::from( trainSamples[i as usize])
        });
        let     valArrs = Buff::FromDispenser( valSamples.len() as u32, |i| {
            Arr::from( valSamples[i as usize])
        });
        return Self::FromDocuments( trainArrs.Arr(), valArrs.Arr(), contextLen);
    }

    #[inline]
    pub fn  ContextLen( &self) -> u32
    {
        return self._ContextLen;
    }

    #[inline]
    pub fn  TrainWindowCount( &self) -> u32
    {
        return self._TrainWindows;
    }

    pub fn  Fingerprint( &self) -> u64
    {
        return self._Fingerprint;
    }

    #[inline]
    pub fn  ValWindowCount( &self) -> u32
    {
        return self._ValWindows;
    }

    // Train doc count
    #[inline]
    pub fn  TrainDocCount( &self) -> u32
    {
        return self._TrainDocs.Len();
    }

    #[inline]
    pub fn  ValDocCount( &self) -> u32
    {
        return self._ValDocs.Len();
    }

    /// Copy one `(inputs, targets)` window where every target is the next token in the same doc.
    pub fn  ReadWindow(
        &self,
        isValidation: bool,
        windowIdx: u32,
        mut outInputs: MutArr< '_, u32>,
        mut outTargets: MutArr< '_, u32>,
    ) -> Result< (), LabyrinthError>
    {
        if outInputs.Len() != self._ContextLen || outTargets.Len() != self._ContextLen
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::ElementCountMismatch,
                "Window destination buffers must match corpus context length",
            ));
        }
        let     docs = if isValidation { &self._ValDocs } else { &self._TrainDocs };
        let     totalWindows = if isValidation { self._ValWindows } else { self._TrainWindows };
        if windowIdx >= totalWindows
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                format!( "Window index {} out of bounds ({})", windowIdx, totalWindows),
            ));
        }

        let     mut remaining = windowIdx;
        let     mut docIdx = 0u32;
        let     mut startOffset = 0u32;
        docs.USeg().Span( |d| {
            let     winCount = docs[d].Len() - self._ContextLen;
            if remaining < winCount
            {
                docIdx = d;
                startOffset = remaining;
                return false;
            }
            remaining -= winCount;
            return true;
        });

        let     doc = docs[docIdx].Arr();
        USeg::FromLen( self._ContextLen).Traverse( |pos| {
            outInputs[pos] = doc[startOffset + pos];
            outTargets[pos] = doc[startOffset + pos + 1];
        });
        return Ok( ());
    }

    /// Fill a deterministic batch `[batchSize, contextLen]` starting at `cursor` and return next cursor.
    pub fn  FillOrderedBatch(
        &self,
        isValidation: bool,
        cursor: u32,
        batchSize: u32,
        mut outInputs: MutArr< '_, u32>,
        mut outTargets: MutArr< '_, u32>,
    ) -> Result< u32, LabyrinthError>
    {
        let     expected = batchSize.checked_mul( self._ContextLen).ok_or_else( || {
            LabyrinthError::New(
                LabyrinthErrorKind::ShapeOverflow,
                "Batch token count overflows u32",
            )
        })?;
        if outInputs.Len() != expected || outTargets.Len() != expected
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::ElementCountMismatch,
                "Batch destination buffers do not match batchSize * contextLen",
            ));
        }
        let     total = if isValidation { self._ValWindows } else { self._TrainWindows };
        let     mut nextCursor = cursor % total;
        let     mut b = 0u32;
        while b < batchSize
        {
            let     offset = b * self._ContextLen;
            let     inSlice = outInputs.Slice( offset, self._ContextLen);
            let     tgtSlice = outTargets.Slice( offset, self._ContextLen);
            self.ReadWindow( isValidation, nextCursor, inSlice, tgtSlice)?;
            nextCursor = ( nextCursor + 1) % total;
            b += 1;
        }
        return Ok( nextCursor);
    }

    /// Pack framed documents sequentially into fixed `[batchSize, contextLen]` buffers,
    /// resetting position at every document start, setting `docIds` per token (`u32::MAX` padding),
    /// and masking cross-document/padding targets with `K_IGNORE_TARGET`.
    pub fn  FillPackedDocuments(
        rawDocs: Arr< '_, Arr< '_, u8>>,
        batchSize: u32,
        contextLen: u32,
        mut outInputs: MutArr< '_, u32>,
        mut outTargets: MutArr< '_, u32>,
        mut outPositions: MutArr< '_, u32>,
        mut outDocIds: MutArr< '_, u32>,
    ) -> Result< u32, LabyrinthError>
    {
        let     total = batchSize.checked_mul( contextLen).ok_or_else( || {
            LabyrinthError::New( LabyrinthErrorKind::ShapeOverflow, "Packed batch count overflows u32")
        })?;
        if total == 0
            || outInputs.Len() != total
            || outTargets.Len() != total
            || outPositions.Len() != total
            || outDocIds.Len() != total
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::ElementCountMismatch,
                "Packed batch destination buffers do not match batchSize * contextLen",
            ));
        }

        // Fill padding defaults first.
        USeg::FromLen( total).Traverse( |i| {
            outInputs[i] = K_BOS_TOKEN;
            outTargets[i] = K_IGNORE_TARGET;
            outPositions[i] = 0;
            outDocIds[i] = u32::MAX;
        });

        let     mut validTargets = 0u32;
        let     mut b = 0u32;
        let     mut dIdx = 0u32;
        let     mut curDoc = if dIdx < rawDocs.Len() { Some( EncodeFramedDocument( rawDocs[dIdx])) } else { None };
        let     mut dOff = 0u32;

        while b < batchSize
        {
            let     rowBase = b * contextLen;
            let     mut s = 0u32;
            while s < contextLen
            {
                let     Some( ref framed) = curDoc else { break };
                if dOff >= contextLen || dOff >= framed.Len()
                {
                    dIdx += 1;
                    dOff = 0;
                    curDoc = if dIdx < rawDocs.Len() { Some( EncodeFramedDocument( rawDocs[dIdx])) } else { None };
                    continue;
                }
                let     slot = rowBase + s;
                outInputs[slot] = framed[dOff];
                outPositions[slot] = dOff;
                outDocIds[slot] = dIdx;
                if dOff + 1 < framed.Len() && dOff + 1 < contextLen
                {
                    outTargets[slot] = framed[dOff + 1];
                    validTargets += 1;
                }
                else
                {
                    // Cross-document / EOS / truncated context boundary has no target inside this document.
                    outTargets[slot] = K_IGNORE_TARGET;
                }
                dOff += 1;
                s += 1;
                if dOff >= framed.Len() || dOff >= contextLen
                {
                    dIdx += 1;
                    dOff = 0;
                    curDoc = if dIdx < rawDocs.Len() { Some( EncodeFramedDocument( rawDocs[dIdx])) } else { None };
                }
            }
            b += 1;
        }
        return Ok( validTargets);
    }
}

//-------------------------------------------------------------------------------------------------

// Encode split
fn  EncodeSplit(
    rawDocs: Arr< '_, Arr< '_, u8>>, minTokens: u32, splitName: &'static str,
) -> Result< ( Buff< Buff< u32>>, u32), LabyrinthError>
{
    let     mut encoded = Stash::WithCapacity( rawDocs.Len());
    let     mut totalWindows = 0u32;
    let     mut errDoc = u32::MAX;
    rawDocs.USeg().Span( |idx| {
        let     doc = EncodeFramedDocument( rawDocs[idx]);
        if doc.Len() < minTokens
        {
            errDoc = idx;
            return false;
        }
        let     wins = doc.Len() - ( minTokens - 1);
        totalWindows = totalWindows.saturating_add( wins);
        encoded.Push( doc);
        return true;
    });
    if errDoc != u32::MAX
    {
        return Err( LabyrinthError::New(
            LabyrinthErrorKind::InvalidDimension,
            format!(
                "{} document {} is shorter than required {} framed tokens",
                splitName, errDoc, minTokens
            ),
        ));
    }
    return Ok( ( encoded.IntoBuff(), totalWindows));
}

//-------------------------------------------------------------------------------------------------
