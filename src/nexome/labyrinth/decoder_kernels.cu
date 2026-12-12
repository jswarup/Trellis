// decoder_kernels.cu -----------------------------------------------------------------------------

extern "C" __global__ void fill_zero( float* dst, unsigned int count)
{
    unsigned int idx = blockIdx.x * blockDim.x + threadIdx.x;
    if (idx < count)
    {
        dst[idx] = 0.0f;
    }
}

extern "C" __global__ void fill_zero_u32( unsigned int* dst, unsigned int count)
{
    unsigned int idx = blockIdx.x * blockDim.x + threadIdx.x;
    if (idx < count)
    {
        dst[idx] = 0u;
    }
}

extern "C" __global__ void embed_fwd(
    const unsigned int* tokens,
    const float* params,
    float* out,
    unsigned int totalToks,
    unsigned int T,
    unsigned int D,
    unsigned int tokOff,
    unsigned int posOff)
{
    unsigned int idx = blockIdx.x * blockDim.x + threadIdx.x;
    unsigned int total = totalToks * D;
    if (idx >= total)
    {
        return;
    }
    unsigned int tokIdx = idx / D;
    unsigned int d = idx % D;
    unsigned int pos = tokIdx % T;
    unsigned int tok = tokens[tokIdx];
    out[idx] = params[tokOff + tok * D + d] + params[posOff + pos * D + d];
}

extern "C" __global__ void embed_tok_bwd(
    const unsigned int* tokens,
    const float* gradX,
    float* gradParams,
    unsigned int totalToks,
    unsigned int V,
    unsigned int D,
    unsigned int gradTokOff)
{
    unsigned int idx = blockIdx.x * blockDim.x + threadIdx.x;
    unsigned int total = V * D;
    if (idx >= total)
    {
        return;
    }
    unsigned int v = idx / D;
    unsigned int d = idx % D;
    float acc = 0.0f;
    for (unsigned int t = 0u; t < totalToks; ++t)
    {
        if (tokens[t] == v)
        {
            acc += gradX[t * D + d];
        }
    }
    gradParams[gradTokOff + idx] += acc;
}

extern "C" __global__ void embed_pos_bwd(
    const float* gradX,
    float* gradParams,
    unsigned int B,
    unsigned int T,
    unsigned int D,
    unsigned int gradPosOff)
{
    unsigned int idx = blockIdx.x * blockDim.x + threadIdx.x;
    unsigned int total = T * D;
    if (idx >= total)
    {
        return;
    }
    unsigned int pos = idx / D;
    unsigned int d = idx % D;
    float acc = 0.0f;
    for (unsigned int b = 0u; b < B; ++b)
    {
        acc += gradX[(b * T + pos) * D + d];
    }
    gradParams[gradPosOff + idx] += acc;
}

extern "C" __global__ void layernorm_fwd(
    const float* x,
    const float* params,
    float* out,
    float* xhat,
    float* rstdOut,
    unsigned int rows,
    unsigned int D,
    unsigned int gammaOff,
    unsigned int betaOff,
    unsigned int xOff,
    unsigned int outOff,
    unsigned int rstdOff,
    float eps)
{
    unsigned int r = blockIdx.x * blockDim.x + threadIdx.x;
    if (r >= rows)
    {
        return;
    }
    unsigned int xBase = xOff + r * D;
    unsigned int outBase = outOff + r * D;
    float mean = 0.0f;
    for (unsigned int j = 0u; j < D; ++j)
    {
        mean += x[xBase + j];
    }
    mean /= (float)D;
    float var = 0.0f;
    for (unsigned int j = 0u; j < D; ++j)
    {
        float diff = x[xBase + j] - mean;
        var += diff * diff;
    }
    var /= (float)D;
    float rstd = 1.0f / sqrtf(var + eps);
    rstdOut[rstdOff + r] = rstd;
    for (unsigned int j = 0u; j < D; ++j)
    {
        float xh = (x[xBase + j] - mean) * rstd;
        xhat[outBase + j] = xh;
        out[outBase + j] = xh * params[gammaOff + j] + params[betaOff + j];
    }
}

extern "C" __global__ void layernorm_bwd_stats(
    const float* gradOut,
    const float* xhat,
    const float* params,
    float* lnStats,
    unsigned int rows,
    unsigned int D,
    unsigned int gammaOff,
    unsigned int gradOutOff,
    unsigned int xhatOff)
{
    unsigned int r = blockIdx.x * blockDim.x + threadIdx.x;
    if (r >= rows)
    {
        return;
    }
    unsigned int goBase = gradOutOff + r * D;
    unsigned int xhBase = xhatOff + r * D;
    float sumDxhat = 0.0f;
    float sumDxhatXhat = 0.0f;
    for (unsigned int j = 0u; j < D; ++j)
    {
        float dxhat = gradOut[goBase + j] * params[gammaOff + j];
        sumDxhat += dxhat;
        sumDxhatXhat += dxhat * xhat[xhBase + j];
    }
    float invD = 1.0f / (float)D;
    lnStats[r * 2u] = sumDxhat * invD;
    lnStats[r * 2u + 1u] = sumDxhatXhat * invD;
}

extern "C" __global__ void layernorm_bwd_x(
    const float* gradOut,
    const float* xhat,
    const float* params,
    const float* rstdOut,
    const float* lnStats,
    float* gradX,
    unsigned int rows,
    unsigned int D,
    unsigned int gammaOff,
    unsigned int gradOutOff,
    unsigned int xhatOff,
    unsigned int rstdOff,
    unsigned int gradXOff,
    unsigned int accumulate)
{
    unsigned int idx = blockIdx.x * blockDim.x + threadIdx.x;
    unsigned int total = rows * D;
    if (idx >= total)
    {
        return;
    }
    unsigned int r = idx / D;
    unsigned int j = idx % D;
    float rstd = rstdOut[rstdOff + r];
    float xh = xhat[xhatOff + idx];
    float dxhat = gradOut[gradOutOff + idx] * params[gammaOff + j];
    float dx = rstd * (dxhat - lnStats[r * 2u] - xh * lnStats[r * 2u + 1u]);
    if (accumulate != 0u)
    {
        gradX[gradXOff + idx] += dx;
    }
    else
    {
        gradX[gradXOff + idx] = dx;
    }
}

extern "C" __global__ void layernorm_bwd_params(
    const float* gradOut,
    const float* xhat,
    float* gradParams,
    unsigned int rows,
    unsigned int D,
    unsigned int gradOutOff,
    unsigned int xhatOff,
    unsigned int gradGammaOff,
    unsigned int gradBetaOff)
{
    unsigned int j = blockIdx.x * blockDim.x + threadIdx.x;
    if (j >= D)
    {
        return;
    }
    float dg = 0.0f;
    float db = 0.0f;
    for (unsigned int r = 0u; r < rows; ++r)
    {
        float go = gradOut[gradOutOff + r * D + j];
        dg += go * xhat[xhatOff + r * D + j];
        db += go;
    }
    gradParams[gradGammaOff + j] += dg;
    gradParams[gradBetaOff + j] += db;
}

extern "C" __global__ void linear_fwd(
    const float* x,
    const float* params,
    float* out,
    unsigned int M,
    unsigned int N,
    unsigned int K,
    unsigned int xOff,
    unsigned int wOff,
    unsigned int bOff,
    unsigned int outOff)
{
    unsigned int idx = blockIdx.x * blockDim.x + threadIdx.x;
    unsigned int total = M * N;
    if (idx >= total)
    {
        return;
    }
    unsigned int m = idx / N;
    unsigned int n = idx % N;
    float acc = params[bOff + n];
    unsigned int xRow = xOff + m * K;
    unsigned int wRow = wOff + n * K;
    for (unsigned int k = 0u; k < K; ++k)
    {
        acc += x[xRow + k] * params[wRow + k];
    }
    out[outOff + idx] = acc;
}

extern "C" __global__ void linear_bwd_x(
    const float* gradY,
    const float* params,
    float* gradX,
    unsigned int M,
    unsigned int N,
    unsigned int K,
    unsigned int gradYOff,
    unsigned int wOff,
    unsigned int gradXOff,
    unsigned int accumulate)
{
    unsigned int idx = blockIdx.x * blockDim.x + threadIdx.x;
    unsigned int total = M * K;
    if (idx >= total)
    {
        return;
    }
    unsigned int m = idx / K;
    unsigned int k = idx % K;
    unsigned int gyRow = gradYOff + m * N;
    float acc = 0.0f;
    for (unsigned int n = 0u; n < N; ++n)
    {
        acc += gradY[gyRow + n] * params[wOff + n * K + k];
    }
    if (accumulate != 0u)
    {
        gradX[gradXOff + idx] += acc;
    }
    else
    {
        gradX[gradXOff + idx] = acc;
    }
}

extern "C" __global__ void linear_bwd_w(
    const float* gradY,
    const float* x,
    float* gradParams,
    unsigned int M,
    unsigned int N,
    unsigned int K,
    unsigned int gradYOff,
    unsigned int xOff,
    unsigned int gradWOff)
{
    unsigned int idx = blockIdx.x * blockDim.x + threadIdx.x;
    unsigned int total = N * K;
    if (idx >= total)
    {
        return;
    }
    unsigned int n = idx / K;
    unsigned int k = idx % K;
    float acc = 0.0f;
    for (unsigned int m = 0u; m < M; ++m)
    {
        acc += gradY[gradYOff + m * N + n] * x[xOff + m * K + k];
    }
    gradParams[gradWOff + idx] += acc;
}

extern "C" __global__ void linear_bwd_b(
    const float* gradY,
    float* gradParams,
    unsigned int M,
    unsigned int N,
    unsigned int gradYOff,
    unsigned int gradBOff)
{
    unsigned int n = blockIdx.x * blockDim.x + threadIdx.x;
    if (n >= N)
    {
        return;
    }
    float acc = 0.0f;
    for (unsigned int m = 0u; m < M; ++m)
    {
        acc += gradY[gradYOff + m * N + n];
    }
    gradParams[gradBOff + n] += acc;
}

extern "C" __global__ void relu_fwd(
    const float* x,
    float* out,
    unsigned int xOff,
    unsigned int outOff,
    unsigned int count)
{
    unsigned int idx = blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= count)
    {
        return;
    }
    float v = x[xOff + idx];
    unsigned int bits = __float_as_uint(v);
    if ((bits & 0x7fffffffu) > 0x7f800000u)
    {
        out[outOff + idx] = v;
    }
    else
    {
        out[outOff + idx] = v > 0.0f ? v : 0.0f;
    }
}

extern "C" __global__ void relu_bwd_inplace(
    const float* xPre,
    float* grad,
    unsigned int xPreOff,
    unsigned int gradOff,
    unsigned int count)
{
    unsigned int idx = blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= count)
    {
        return;
    }
    if (!(xPre[xPreOff + idx] > 0.0f))
    {
        grad[gradOff + idx] = 0.0f;
    }
}

extern "C" __global__ void vec_add(
    const float* a,
    const float* b,
    float* out,
    unsigned int aOff,
    unsigned int bOff,
    unsigned int outOff,
    unsigned int count)
{
    unsigned int idx = blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= count)
    {
        return;
    }
    out[outOff + idx] = a[aOff + idx] + b[bOff + idx];
}

extern "C" __global__ void vec_accum(
    const float* src,
    float* dst,
    unsigned int srcOff,
    unsigned int dstOff,
    unsigned int count)
{
    unsigned int idx = blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= count)
    {
        return;
    }
    dst[dstOff + idx] += src[srcOff + idx];
}

extern "C" __global__ void attn_fwd(
    const float* q,
    const float* k,
    const float* v,
    float* probs,
    float* out,
    unsigned int B,
    unsigned int T,
    unsigned int D,
    unsigned int H,
    unsigned int actOff,
    unsigned int probOff)
{
    unsigned int row = blockIdx.x * blockDim.x + threadIdx.x;
    unsigned int totalRows = B * H * T;
    if (row >= totalRows)
    {
        return;
    }
    unsigned int t = row % T;
    unsigned int rem = row / T;
    unsigned int h = rem % H;
    unsigned int b = rem / H;
    unsigned int hd = D / H;
    float scale = 1.0f / sqrtf((float)hd);
    unsigned int pBase = probOff + ((b * H + h) * T + t) * T;
    unsigned int qBase = actOff + (b * T + t) * D + h * hd;

    float maxScore = -1.0e30f;
    for (unsigned int s = 0u; s <= t; ++s)
    {
        unsigned int kBase = actOff + (b * T + s) * D + h * hd;
        float dot = 0.0f;
        for (unsigned int i = 0u; i < hd; ++i)
        {
            dot += q[qBase + i] * k[kBase + i];
        }
        float sc = dot * scale;
        probs[pBase + s] = sc;
        if (sc > maxScore)
        {
            maxScore = sc;
        }
    }
    for (unsigned int s = t + 1u; s < T; ++s)
    {
        probs[pBase + s] = 0.0f;
    }

    float sumExp = 0.0f;
    for (unsigned int s = 0u; s <= t; ++s)
    {
        float w = expf(probs[pBase + s] - maxScore);
        probs[pBase + s] = w;
        sumExp += w;
    }
    float invSum = 1.0f / sumExp;
    for (unsigned int s = 0u; s <= t; ++s)
    {
        probs[pBase + s] *= invSum;
    }

    unsigned int outBase = actOff + (b * T + t) * D + h * hd;
    for (unsigned int i = 0u; i < hd; ++i)
    {
        float acc = 0.0f;
        for (unsigned int s = 0u; s <= t; ++s)
        {
            unsigned int vBase = actOff + (b * T + s) * D + h * hd;
            acc += probs[pBase + s] * v[vBase + i];
        }
        out[outBase + i] = acc;
    }
}

extern "C" __global__ void attn_bwd_dscores(
    const float* gradOut,
    const float* v,
    const float* probs,
    float* dprobs,
    unsigned int B,
    unsigned int T,
    unsigned int D,
    unsigned int H,
    unsigned int actOff,
    unsigned int probOff)
{
    unsigned int row = blockIdx.x * blockDim.x + threadIdx.x;
    unsigned int totalRows = B * H * T;
    if (row >= totalRows)
    {
        return;
    }
    unsigned int t = row % T;
    unsigned int rem = row / T;
    unsigned int h = rem % H;
    unsigned int b = rem / H;
    unsigned int hd = D / H;
    float scale = 1.0f / sqrtf((float)hd);
    unsigned int pBase = probOff + ((b * H + h) * T + t) * T;
    unsigned int dpBase = ((b * H + h) * T + t) * T;
    unsigned int goBase = (b * T + t) * D + h * hd;

    float dotProd = 0.0f;
    for (unsigned int s = 0u; s <= t; ++s)
    {
        unsigned int vBase = actOff + (b * T + s) * D + h * hd;
        float dp = 0.0f;
        for (unsigned int i = 0u; i < hd; ++i)
        {
            dp += gradOut[goBase + i] * v[vBase + i];
        }
        dprobs[dpBase + s] = dp;
        dotProd += probs[pBase + s] * dp;
    }
    for (unsigned int s = 0u; s <= t; ++s)
    {
        float ds = probs[pBase + s] * (dprobs[dpBase + s] - dotProd) * scale;
        dprobs[dpBase + s] = ds;
    }
    for (unsigned int s = t + 1u; s < T; ++s)
    {
        dprobs[dpBase + s] = 0.0f;
    }
}

extern "C" __global__ void attn_bwd_q(
    const float* dprobs,
    const float* k,
    float* gradQ,
    unsigned int B,
    unsigned int T,
    unsigned int D,
    unsigned int H,
    unsigned int actOff)
{
    unsigned int idx = blockIdx.x * blockDim.x + threadIdx.x;
    unsigned int total = B * T * D;
    if (idx >= total)
    {
        return;
    }
    unsigned int d = idx % D;
    unsigned int bt = idx / D;
    unsigned int b = bt / T;
    unsigned int t = bt % T;
    unsigned int hd = D / H;
    unsigned int h = d / hd;
    unsigned int dpBase = ((b * H + h) * T + t) * T;
    float acc = 0.0f;
    for (unsigned int s = 0u; s <= t; ++s)
    {
        acc += dprobs[dpBase + s] * k[actOff + (b * T + s) * D + d];
    }
    gradQ[idx] = acc;
}

extern "C" __global__ void attn_bwd_kv(
    const float* probs,
    const float* dprobs,
    const float* q,
    const float* gradOut,
    float* gradK,
    float* gradV,
    unsigned int B,
    unsigned int T,
    unsigned int D,
    unsigned int H,
    unsigned int actOff,
    unsigned int probOff)
{
    unsigned int idx = blockIdx.x * blockDim.x + threadIdx.x;
    unsigned int total = B * T * D;
    if (idx >= total)
    {
        return;
    }
    unsigned int d = idx % D;
    unsigned int bs = idx / D;
    unsigned int b = bs / T;
    unsigned int s = bs % T;
    unsigned int hd = D / H;
    unsigned int h = d / hd;
    unsigned int pHead = probOff + (b * H + h) * T * T;
    unsigned int dpHead = (b * H + h) * T * T;
    float gk = 0.0f;
    float gv = 0.0f;
    for (unsigned int t = s; t < T; ++t)
    {
        unsigned int qIdx = (b * T + t) * D + d;
        gk += dprobs[dpHead + t * T + s] * q[actOff + qIdx];
        gv += probs[pHead + t * T + s] * gradOut[qIdx];
    }
    gradK[idx] = gk;
    gradV[idx] = gv;
}

extern "C" __global__ void cross_entropy_rows(
    const float* logits,
    const unsigned int* targets,
    float* gradLogits,
    float* rowLoss,
    unsigned int* status,
    unsigned int rows,
    unsigned int V,
    unsigned int ignoreTok)
{
    unsigned int r = blockIdx.x * blockDim.x + threadIdx.x;
    if (r >= rows)
    {
        return;
    }
    unsigned int target = targets[r];
    unsigned int base = r * V;
    if (target == ignoreTok)
    {
        for (unsigned int v = 0u; v < V; ++v)
        {
            gradLogits[base + v] = 0.0f;
        }
        rowLoss[r] = -1.0f;
        return;
    }
    if (target >= V)
    {
        for (unsigned int v = 0u; v < V; ++v)
        {
            gradLogits[base + v] = 0.0f;
        }
        rowLoss[r] = -1.0f;
        atomicOr(&status[3], 2u);
        return;
    }
    float maxL = logits[base];
    for (unsigned int v = 1u; v < V; ++v)
    {
        float lv = logits[base + v];
        if (lv > maxL)
        {
            maxL = lv;
        }
    }
    float sumExp = 0.0f;
    for (unsigned int v = 0u; v < V; ++v)
    {
        float ev = expf(logits[base + v] - maxL);
        gradLogits[base + v] = ev;
        sumExp += ev;
    }
    float invSum = 1.0f / sumExp;
    float targetProb = gradLogits[base + target] * invSum;
    for (unsigned int v = 0u; v < V; ++v)
    {
        float p = gradLogits[base + v] * invSum;
        gradLogits[base + v] = (v == target) ? (p - 1.0f) : p;
    }
    if ((__float_as_uint(sumExp) & 0x7f800000u) == 0x7f800000u || sumExp <= 0.0f)
    {
        atomicOr(&status[3], 1u);
    }
    float safeP = targetProb > 1.0e-12f ? targetProb : 1.0e-12f;
    rowLoss[r] = -logf(safeP);
}

extern "C" __global__ void cross_entropy_reduce(
    const float* rowLoss,
    unsigned int* status,
    unsigned int rows)
{
    if (blockIdx.x != 0u || threadIdx.x != 0u)
    {
        return;
    }
    float sumLoss = 0.0f;
    unsigned int validCount = 0u;
    for (unsigned int r = 0u; r < rows; ++r)
    {
        float rl = rowLoss[r];
        if (rl >= 0.0f || ((__float_as_uint(rl) & 0x7fffffffu) > 0x7f800000u))
        {
            sumLoss += rl;
            validCount += 1u;
        }
    }
    float meanLoss = validCount > 0u ? (sumLoss / (float)validCount) : 0.0f;
    float invValid = validCount > 0u ? (1.0f / (float)validCount) : 0.0f;
    status[0] = __float_as_uint(meanLoss);
    status[1] = __float_as_uint(invValid);
    status[2] = validCount;
    if (validCount == 0u)
    {
        atomicOr(&status[3], 4u);
    }
    if ((__float_as_uint(meanLoss) & 0x7f800000u) == 0x7f800000u)
    {
        atomicOr(&status[3], 1u);
    }
}

extern "C" __global__ void cross_entropy_scale(
    float* gradLogits,
    const unsigned int* status,
    unsigned int count)
{
    unsigned int idx = blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= count)
    {
        return;
    }
    float invValid = __uint_as_float(status[1]);
    gradLogits[idx] *= invValid;
}

extern "C" __global__ void sgd_candidate(
    const float* params,
    const float* grad,
    float* candidate,
    unsigned int* status,
    unsigned int count,
    float lr)
{
    unsigned int idx = blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= count)
    {
        return;
    }
    float p = params[idx];
    float g = grad[idx];
    float next = p - lr * g;
    unsigned int gBad = (__float_as_uint(g) & 0x7f800000u) == 0x7f800000u;
    unsigned int nBad = (__float_as_uint(next) & 0x7f800000u) == 0x7f800000u;
    if (gBad || nBad)
    {
        atomicOr(&status[3], 1u);
        return;
    }
    candidate[idx] = next;
}

extern "C" __global__ void kv_embed_tok(
    const float* params,
    float* out,
    unsigned int tok,
    unsigned int pos,
    unsigned int D,
    unsigned int tokOff,
    unsigned int posOff)
{
    unsigned int d = blockIdx.x * blockDim.x + threadIdx.x;
    if (d >= D)
    {
        return;
    }
    out[d] = params[tokOff + tok * D + d] + params[posOff + pos * D + d];
}

extern "C" __global__ void kv_attn_scores(
    const float* q,
    const float* kCache,
    float* scores,
    unsigned int kOff,
    unsigned int pos,
    unsigned int cap,
    unsigned int D,
    unsigned int H)
{
    unsigned int h = blockIdx.x * blockDim.x + threadIdx.x;
    if (h >= H)
    {
        return;
    }
    unsigned int hd = D / H;
    float scale = 1.0f / sqrtf((float)hd);
    unsigned int qBase = h * hd;
    unsigned int sBase = h * cap;

    float maxScore = -1.0e30f;
    for (unsigned int s = 0u; s <= pos; ++s)
    {
        unsigned int kBase = kOff + s * D + h * hd;
        float dot = 0.0f;
        for (unsigned int i = 0u; i < hd; ++i)
        {
            dot += q[qBase + i] * kCache[kBase + i];
        }
        float sc = dot * scale;
        scores[sBase + s] = sc;
        if (sc > maxScore)
        {
            maxScore = sc;
        }
    }
    float sumExp = 0.0f;
    for (unsigned int s = 0u; s <= pos; ++s)
    {
        float w = expf(scores[sBase + s] - maxScore);
        scores[sBase + s] = w;
        sumExp += w;
    }
    float invSum = 1.0f / sumExp;
    for (unsigned int s = 0u; s <= pos; ++s)
    {
        scores[sBase + s] *= invSum;
    }
}

extern "C" __global__ void kv_attn_out(
    const float* scores,
    const float* vCache,
    float* out,
    unsigned int vOff,
    unsigned int pos,
    unsigned int cap,
    unsigned int D,
    unsigned int H)
{
    unsigned int d = blockIdx.x * blockDim.x + threadIdx.x;
    if (d >= D)
    {
        return;
    }
    unsigned int hd = D / H;
    unsigned int h = d / hd;
    unsigned int sBase = h * cap;
    float acc = 0.0f;
    for (unsigned int s = 0u; s <= pos; ++s)
    {
        acc += scores[sBase + s] * vCache[vOff + s * D + d];
    }
    out[d] = acc;
}

extern "C" __global__ void kv_argmax_logits(
    const float* logits,
    unsigned int* outArgmax,
    unsigned int vocabSize)
{
    if (blockIdx.x != 0u || threadIdx.x != 0u)
    {
        return;
    }
    unsigned int bestIdx = 0u;
    float bestVal = -1.0e38f;
    unsigned int bad = 0u;
    for (unsigned int i = 0u; i < vocabSize; ++i)
    {
        float v = logits[i];
        if ((__float_as_uint(v) & 0x7f800000u) == 0x7f800000u)
        {
            bad = 1u;
            break;
        }
        if (v > bestVal)
        {
            bestVal = v;
            bestIdx = i;
        }
    }
    outArgmax[0] = bad ? 0xffffffffu : bestIdx;
}
