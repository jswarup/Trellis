// decoder/kernels.rs ----------------------------------------------------------------------------
//! CPU forward/backward transformer kernels for `DecoderRun`.

use crate::flock::CpuOutputPartition;
use crate::heist::ScopedExecutor;
use crate::labyrinth::corpus::K_IGNORE_TARGET;
use crate::labyrinth::error::{ LabyrinthError, LabyrinthErrorKind };
use crate::silo::{ Arr, Buff, MutArr, USeg };

//-------------------------------------------------------------------------------------------------

// Split disjoint gradient mutable
pub(super) fn SplitDisjointGradMut< 'a>(
    grad: &'a mut Buff< f32>, offA: u32, lenA: u32, offB: u32, lenB: u32,
) -> ( MutArr< 'a, f32>, MutArr< 'a, f32>)
{
    let     arr = grad.MutArr();
    if offA + lenA <= offB
    {
        let     ( left, right) = arr.SplitAt( offB);
        let     ( _, mid) = left.SplitAt( offA);
        let     ( sliceA, _) = mid.SplitAt( lenA);
        let     ( sliceB, _) = right.SplitAt( lenB);
        return ( sliceA, sliceB);
    }
    assert!( offB + lenB <= offA, "Gradient regions overlap");
    let     ( left, right) = arr.SplitAt( offA);
    let     ( _, mid) = left.SplitAt( offB);
    let     ( sliceB, _) = mid.SplitAt( lenB);
    let     ( sliceA, _) = right.SplitAt( lenA);
    return ( sliceA, sliceB);
}

//-------------------------------------------------------------------------------------------------

// Validate tokens
pub(crate) fn ValidateTokens(
    tokens: Arr< '_, u32>, vocabSize: u32, allowIgnore: bool,
) -> Result< (), LabyrinthError>
{
    let     mut bad = u32::MAX;
    let     mut hasInvalid = false;
    tokens.USeg().Span( |idx| {
        let     tok = tokens[idx];
        if tok == K_IGNORE_TARGET && allowIgnore
        {
            return true;
        }
        if tok >= vocabSize
        {
            bad = tok;
            hasInvalid = true;
            return false;
        }
        return true;
    });
    if hasInvalid
    {
        return Err( LabyrinthError::New(
            LabyrinthErrorKind::InvalidDimension,
            format!( "Token ID {} out of vocabulary bounds {}", bad, vocabSize),
        ));
    }
    return Ok( ());
}

// Zero mutable
pub(super) fn ZeroMut( mut dst: MutArr< '_, f32>)
{
    USeg::FromLen( dst.Len()).Traverse( |i| dst[i] = 0.0f32);
}

// Copy slice
pub(super) fn CopySlice( src: Arr< '_, f32>, mut dst: MutArr< '_, f32>)
{
    USeg::FromLen( src.Len()).Traverse( |i| dst[i] = src[i]);
}

// Add into mutable
pub(super) fn AddIntoMut( src: Arr< '_, f32>, mut dst: MutArr< '_, f32>)
{
    USeg::FromLen( src.Len()).Traverse( |i| dst[i] += src[i]);
}

// Embedding forward
#[allow( clippy::too_many_arguments)]
pub(super) fn EmbeddingForward(
    tokens: Arr< '_, u32>,
    positions: Option< Arr< '_, u32>>,
    tokEmb: Arr< '_, f32>,
    posEmb: Arr< '_, f32>,
    mut out: MutArr< '_, f32>,
    batchSize: u32,
    seqLen: u32,
    width: u32,
)
{
    let     mut b = 0u32;
    while b < batchSize
    {
        let     mut s = 0u32;
        while s < seqLen
        {
            let     row = b * seqLen + s;
            let     pos = positions.map_or( s, |p| p[row]);
            EmbedToken(
                tokEmb.Slice( tokens[row] * width, width),
                posEmb.Slice( pos * width, width),
                out.Slice( row * width, width),
            );
            s += 1;
        }
        b += 1;
    }
}

// Embed token
pub(super) fn EmbedToken( tokenEmbedding: Arr< '_, f32>, positionEmbedding: Arr< '_, f32>, mut out: MutArr< '_, f32>)
{
    out.USeg().Traverse( |index| out[index] = tokenEmbedding[index] + positionEmbedding[index]);
}

// Embedding backward
#[allow( clippy::too_many_arguments)]
pub(super) fn EmbeddingBackward(
    tokens: Arr< '_, u32>,
    positions: Option< Arr< '_, u32>>,
    gradOut: Arr< '_, f32>,
    mut gradTokEmb: MutArr< '_, f32>,
    mut gradPosEmb: MutArr< '_, f32>,
    batchSize: u32,
    seqLen: u32,
    width: u32,
)
{
    let     mut b = 0u32;
    while b < batchSize
    {
        let     mut s = 0u32;
        while s < seqLen
        {
            let     row = b * seqLen + s;
            let     tokIdx = tokens[row];
            let     posIdx = positions.map_or( s, |p| p[row]);
            let     tBase = tokIdx * width;
            let     pBase = posIdx * width;
            let     gBase = row * width;
            USeg::FromLen( width).Traverse( |d| {
                let     g = gradOut[gBase + d];
                gradTokEmb[tBase + d] += g;
                gradPosEmb[pBase + d] += g;
            });
            s += 1;
        }
        b += 1;
    }
}

// Layer norm forward
#[allow( clippy::too_many_arguments)]
pub(super) fn LayerNormForward(
    x: Arr< '_, f32>,
    gamma: Arr< '_, f32>,
    beta: Arr< '_, f32>,
    mut y: MutArr< '_, f32>,
    mut xHat: MutArr< '_, f32>,
    mut rstd: MutArr< '_, f32>,
    rows: u32,
    width: u32,
    eps: f32,
)
{
    USeg::FromLen( rows).Traverse( |row| {
        let     base = row * width;
        rstd[row] = LayerNormRow(
            x.Slice( base, width), gamma, beta, y.Slice( base, width), xHat.Slice( base, width), eps,
        );
    });
}

// Layer norm row
pub(super) fn LayerNormRow(
    x: Arr< '_, f32>, gamma: Arr< '_, f32>, beta: Arr< '_, f32>,
    mut y: MutArr< '_, f32>, mut xHat: MutArr< '_, f32>, eps: f32,
) -> f32
{
    let     invWidth = 1.0f64 / f64::from( x.Len());
    let     mut sum = 0.0f64;
    x.USeg().Traverse( |index| sum += f64::from( x[index]));
    let     mean = sum * invWidth;
    let     mut varSum = 0.0f64;
    x.USeg().Traverse( |index| {
        let     diff = f64::from( x[index]) - mean;
        varSum += diff * diff;
    });
    let     invStd = (1.0f64 / (varSum * invWidth + f64::from( eps)).sqrt()) as f32;
    let     meanF32 = mean as f32;
    x.USeg().Traverse( |index| {
        let     normalized = (x[index] - meanF32) * invStd;
        xHat[index] = normalized;
        y[index] = gamma[index] * normalized + beta[index];
    });
    return invStd;
}

// Layer norm backward
#[allow( clippy::too_many_arguments)]
pub(super) fn LayerNormBackward(
    gradY: Arr< '_, f32>,
    xHat: Arr< '_, f32>,
    rstd: Arr< '_, f32>,
    gamma: Arr< '_, f32>,
    mut gradX: MutArr< '_, f32>,
    mut gradGamma: MutArr< '_, f32>,
    mut gradBeta: MutArr< '_, f32>,
    rows: u32,
    width: u32,
)
{
    let     invWidth = 1.0f64 / f64::from( width);
    let     mut r = 0u32;
    while r < rows
    {
        let     base = r * width;
        let     invStd = rstd[r];
        let     mut sumDxHat = 0.0f64;
        let     mut sumDxHatX = 0.0f64;
        USeg::FromLen( width).Traverse( |d| {
            let     gy = gradY[base + d];
            let     xh = xHat[base + d];
            gradGamma[d] += gy * xh;
            gradBeta[d] += gy;
            let     dxh = f64::from( gy) * f64::from( gamma[d]);
            sumDxHat += dxh;
            sumDxHatX += dxh * f64::from( xh);
        });
        let     meanDxHat = sumDxHat * invWidth;
        let     meanDxHatX = sumDxHatX * invWidth;
        USeg::FromLen( width).Traverse( |d| {
            let     dxh = f64::from( gradY[base + d]) * f64::from( gamma[d]);
            let     xh = f64::from( xHat[base + d]);
            gradX[base + d] = ( f64::from( invStd) * ( dxh - meanDxHat - xh * meanDxHatX)) as f32;
        });
        r += 1;
    }
}

// Linear forward
#[allow( clippy::too_many_arguments)]
pub(super) fn LinearForward(
    x: Arr< '_, f32>,
    w: Arr< '_, f32>,
    b: Arr< '_, f32>,
    mut y: MutArr< '_, f32>,
    rows: u32,
    inDim: u32,
    outDim: u32,
    workers: u32,
)
{
    if workers > 1 && rows * outDim >= workers
    {
        let     exec = ScopedExecutor::New( workers);
        CpuOutputPartition::New( 0, y).ForEachScoped( &exec, |flatIdx, dst| {
            let     r = flatIdx / outDim;
            let     o = flatIdx % outDim;
            let     xBase = r * inDim;
            let     wBase = o * inDim;
            let     mut acc = b[o];
            USeg::FromLen( inDim).Traverse( |i| {
                acc += x[xBase + i] * w[wBase + i];
            });
            *dst = acc;
        });
        return;
    }
    let     mut r = 0u32;
    while r < rows
    {
        let     xBase = r * inDim;
        let     yBase = r * outDim;
        let     mut o = 0u32;
        while o < outDim
        {
            let     wBase = o * inDim;
            let     mut acc = b[o];
            USeg::FromLen( inDim).Traverse( |i| {
                acc += x[xBase + i] * w[wBase + i];
            });
            y[yBase + o] = acc;
            o += 1;
        }
        r += 1;
    }
}

// Linear backward
#[allow( clippy::too_many_arguments)]
pub(super) fn LinearBackward(
    x: Arr< '_, f32>,
    w: Arr< '_, f32>,
    gradY: Arr< '_, f32>,
    mut gradX: MutArr< '_, f32>,
    mut gradW: MutArr< '_, f32>,
    mut gradB: MutArr< '_, f32>,
    rows: u32,
    inDim: u32,
    outDim: u32,
    workers: u32,
)
{
    if workers > 1
    {
        let     exec = ScopedExecutor::New( workers);
        CpuOutputPartition::New( 0, gradB).ForEachScoped( &exec, |o, dst| {
            let     mut acc = 0.0f32;
            USeg::FromLen( rows).Traverse( |r| {
                acc += gradY[r * outDim + o];
            });
            *dst += acc;
        });
        CpuOutputPartition::New( 0, gradW).ForEachScoped( &exec, |idx, dst| {
            let     o = idx / inDim;
            let     i = idx % inDim;
            let     mut acc = 0.0f32;
            USeg::FromLen( rows).Traverse( |r| {
                acc += gradY[r * outDim + o] * x[r * inDim + i];
            });
            *dst += acc;
        });
        CpuOutputPartition::New( 0, gradX).ForEachScoped( &exec, |idx, dst| {
            let     r = idx / inDim;
            let     i = idx % inDim;
            let     gyBase = r * outDim;
            let     mut acc = 0.0f32;
            USeg::FromLen( outDim).Traverse( |o| {
                acc += gradY[gyBase + o] * w[o * inDim + i];
            });
            *dst += acc;
        });
        return;
    }
    let     mut r = 0u32;
    while r < rows
    {
        let     xBase = r * inDim;
        let     gyBase = r * outDim;
        let     mut o = 0u32;
        while o < outDim
        {
            let     gy = gradY[gyBase + o];
            gradB[o] += gy;
            let     wBase = o * inDim;
            USeg::FromLen( inDim).Traverse( |i| {
                gradW[wBase + i] += gy * x[xBase + i];
                gradX[xBase + i] += gy * w[wBase + i];
            });
            o += 1;
        }
        r += 1;
    }
}

// ReLU forward
pub(super) fn ReluForward( pre: Arr< '_, f32>, mut act: MutArr< '_, f32>)
{
    pre.USeg().Traverse( |index| act[index] = Relu( pre[index]));
}

// Clamp negative inputs to zero
pub(super) fn Relu( value: f32) -> f32
{
    return if value > 0.0f32 { value } else { 0.0f32 };
}

// ReLU backward
pub(super) fn ReluBackward( pre: Arr< '_, f32>, mut gradAct: MutArr< '_, f32>)
{
    USeg::FromLen( pre.Len()).Traverse( |i| {
        if pre[i] <= 0.0f32
        {
            gradAct[i] = 0.0f32;
        }
    });
}

// Doc segment start
pub(super) fn DocSegmentStart( docIds: Option< Arr< '_, u32>>, batch: u32, seqLen: u32, pos: u32) -> u32
{
    let     Some( ids) = docIds else { return 0; };
    let     rowBase = batch * seqLen;
    let     doc = ids[rowBase + pos];
    let     mut start = pos;
    while start > 0 && ids[rowBase + start - 1] == doc
    {
        start -= 1;
    }
    return start;
}

// Causal attention forward
#[allow( clippy::too_many_arguments)]
pub(super) fn CausalAttentionForward(
    q: Arr< '_, f32>,
    k: Arr< '_, f32>,
    v: Arr< '_, f32>,
    docIds: Option< Arr< '_, u32>>,
    mut probs: MutArr< '_, f32>,
    mut out: MutArr< '_, f32>,
    batchSize: u32,
    seqLen: u32,
    width: u32,
    numHeads: u32,
)
{
    let     headDim = width / numHeads;
    USeg::FromLen( batchSize).Traverse( |batch| {
        let     batchBase = batch * seqLen * width;
        USeg::FromLen( numHeads).Traverse( |head| {
            let     headOffset = head * headDim;
            USeg::FromLen( seqLen).Traverse( |position| {
                let     row = ((batch * numHeads + head) * seqLen + position) * seqLen;
                let     queryBase = batchBase + position * width + headOffset;
                if docIds.is_some_and( |ids| ids[batch * seqLen + position] == u32::MAX)
                {
                    ZeroMut( probs.Slice( row, seqLen));
                    ZeroMut( out.Slice( queryBase, headDim));
                    return;
                }
                let     docStart = DocSegmentStart( docIds, batch, seqLen, position);
                let     eligible = position + 1 - docStart;
                let     kvBase = batchBase + docStart * width;
                ZeroMut( probs.Slice( row, docStart));
                AttentionHeadForward(
                    q.Slice( queryBase, headDim),
                    k.Slice( kvBase, eligible * width),
                    v.Slice( kvBase, eligible * width),
                    width, headOffset, probs.Slice( row + docStart, eligible), out.Slice( queryBase, headDim),
                );
                ZeroMut( probs.Slice( row + position + 1, seqLen - ( position + 1)));
            });
        });
    });
}

// Attention head forward
pub(super) fn AttentionHeadForward(
    query: Arr< '_, f32>, keys: Arr< '_, f32>, values: Arr< '_, f32>, width: u32, headOffset: u32,
    mut probs: MutArr< '_, f32>, mut output: MutArr< '_, f32>,
)
{
    let     scale = 1.0f32 / (query.Len() as f32).sqrt();
    let     mut maxScore = f32::NEG_INFINITY;
    probs.USeg().Traverse( |position| {
        let     base = position * width + headOffset;
        let     mut dot = 0.0f32;
        query.USeg().Traverse( |index| dot += query[index] * keys[base + index]);
        let     score = dot * scale;
        probs[position] = score;
        if score > maxScore
        {
            maxScore = score;
        }
    });
    let     mut sumExp = 0.0f32;
    probs.USeg().Traverse( |position| {
        let     exp = (probs[position] - maxScore).exp();
        probs[position] = exp;
        sumExp += exp;
    });
    let     invSum = 1.0f32 / sumExp;
    output.USeg().Traverse( |index| output[index] = 0.0f32);
    probs.USeg().Traverse( |position| {
        let     weight = probs[position] * invSum;
        probs[position] = weight;
        let     base = position * width + headOffset;
        output.USeg().Traverse( |index| output[index] += weight * values[base + index]);
    });
}

// Causal attention backward
#[allow( clippy::too_many_arguments)]
pub(super) fn CausalAttentionBackward(
    gradOut: Arr< '_, f32>,
    q: Arr< '_, f32>,
    k: Arr< '_, f32>,
    v: Arr< '_, f32>,
    probs: Arr< '_, f32>,
    docIds: Option< Arr< '_, u32>>,
    mut gradQ: MutArr< '_, f32>,
    mut gradK: MutArr< '_, f32>,
    mut gradV: MutArr< '_, f32>,
    batchSize: u32,
    seqLen: u32,
    width: u32,
    numHeads: u32,
)
{
    let     headDim = width / numHeads;
    let     scale = 1.0f32 / ( headDim as f32).sqrt();
    let     mut dp = Buff::FromDispenser( seqLen, |_| 0.0f32);

    let     mut b = 0u32;
    while b < batchSize
    {
        let     mut h = 0u32;
        while h < numHeads
        {
            let     hOff = h * headDim;
            let     mut t = 0u32;
            while t < seqLen
            {
                if docIds.is_some_and( |ids| ids[b * seqLen + t] == u32::MAX)
                {
                    t += 1;
                    continue;
                }
                let     docStart = DocSegmentStart( docIds, b, seqLen, t);
                let     qBase = ( b * seqLen + t) * width + hOff;
                let     pBase = ( ( b * numHeads + h) * seqLen + t) * seqLen;

                let     mut dotPDp = 0.0f32;
                let     mut kv = docStart;
                while kv <= t
                {
                    let     p = probs[pBase + kv];
                    let     vBase = ( b * seqLen + kv) * width + hOff;
                    let     mut d = 0.0f32;
                    USeg::FromLen( headDim).Traverse( |j| {
                        let     go = gradOut[qBase + j];
                        gradV[vBase + j] += p * go;
                        d += go * v[vBase + j];
                    });
                    dp[kv] = d;
                    dotPDp += p * d;
                    kv += 1;
                }

                let     mut kp = docStart;
                while kp <= t
                {
                    let     ds = probs[pBase + kp] * ( dp[kp] - dotPDp) * scale;
                    let     kBase = ( b * seqLen + kp) * width + hOff;
                    USeg::FromLen( headDim).Traverse( |j| {
                        gradQ[qBase + j] += ds * k[kBase + j];
                        gradK[kBase + j] += ds * q[qBase + j];
                    });
                    kp += 1;
                }
                t += 1;
            }
            h += 1;
        }
        b += 1;
    }
}

// Cross entropy loss and gradient
pub(crate) fn CrossEntropyLossAndGrad(
    logits: Arr< '_, f32>,
    targets: Arr< '_, u32>,
    mut gradLogits: MutArr< '_, f32>,
    rows: u32,
    vocabSize: u32,
) -> Result< ( f32, u32), LabyrinthError>
{
    let     mut validCount = 0u32;
    USeg::FromLen( rows).Traverse( |r| {
        if targets[r] != K_IGNORE_TARGET
        {
            validCount += 1;
        }
    });
    if validCount == 0
    {
        return Err( LabyrinthError::New(
            LabyrinthErrorKind::InvalidDimension,
            "Batch has zero valid (non-ignored) target positions",
        ));
    }

    let     invValid = 1.0f32 / ( validCount as f32);
    let     mut lossSum = 0.0f64;
    let     mut r = 0u32;
    while r < rows
    {
        let     base = r * vocabSize;
        let     tgt = targets[r];
        if tgt == K_IGNORE_TARGET
        {
            USeg::FromLen( vocabSize).Traverse( |v| gradLogits[base + v] = 0.0f32);
            r += 1;
            continue;
        }
        let     mut maxL = f32::NEG_INFINITY;
        USeg::FromLen( vocabSize).Traverse( |v| {
            let     val = logits[base + v];
            if val > maxL
            {
                maxL = val;
            }
        });
        let     mut sumExp = 0.0f64;
        USeg::FromLen( vocabSize).Traverse( |v| {
            let     e = ( f64::from( logits[base + v]) - f64::from( maxL)).exp();
            gradLogits[base + v] = e as f32;
            sumExp += e;
        });
        lossSum += (f64::from( maxL) - f64::from( logits[base + tgt])) + sumExp.ln();
        let     invSumExp = ( 1.0f64 / sumExp) as f32;
        USeg::FromLen( vocabSize).Traverse( |v| {
            let     prob = gradLogits[base + v] * invSumExp;
            let     indicator = if v == tgt { 1.0f32 } else { 0.0f32 };
            gradLogits[base + v] = ( prob - indicator) * invValid;
        });
        r += 1;
    }

    let     meanLoss = ( lossSum / f64::from( validCount)) as f32;
    if !meanLoss.is_finite()
    {
        return Err( LabyrinthError::New(
            LabyrinthErrorKind::NonFiniteValue,
            "Cross-entropy loss is non-finite",
        ));
    }
    return Ok( ( meanLoss, validCount));
}

//-------------------------------------------------------------------------------------------------
