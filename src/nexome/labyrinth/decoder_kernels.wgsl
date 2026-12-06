// decoder_kernels.wgsl ---------------------------------------------------------------------------

struct Meta
{
    u0: u32,
    u1: u32,
    u2: u32,
    u32_3: u32,
    u4: u32,
    u5: u32,
    u6: u32,
    u7: u32,
    u8: u32,
    u9: u32,
    u10: u32,
    u11: u32,
    f0: f32,
    pad0: u32,
    pad1: u32,
    pad2: u32,
};

@group(0) @binding(0) var<uniform> m: Meta;
@group(0) @binding(1) var<storage, read> srcA: array<f32>;
@group(0) @binding(2) var<storage, read> srcB: array<f32>;
@group(0) @binding(3) var<storage, read> srcC: array<f32>;
@group(0) @binding(4) var<storage, read_write> dstA: array<f32>;
@group(0) @binding(5) var<storage, read_write> dstB: array<f32>;
@group(0) @binding(6) var<storage, read_write> dstC: array<f32>;
@group(0) @binding(7) var<storage, read> srcU32: array<u32>;
@group(0) @binding(8) var<storage, read_write> dstU32: array<atomic<u32>>;
@group(0) @binding(9) var<storage, read> srcD: array<f32>;
@group(0) @binding(10) var<storage, read> srcE: array<f32>;

@compute @workgroup_size(64)
fn fill_zero(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let idx = gid.x;
    if idx < m.u0 {
        dstA[idx] = 0.0;
    }
}

@compute @workgroup_size(64)
fn fill_zero_u32(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let idx = gid.x;
    if idx < m.u0 {
        atomicStore(&dstU32[idx], 0u);
    }
}

@compute @workgroup_size(64)
fn embed_fwd(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let totalToks = m.u0;
    let T = m.u1;
    let D = m.u2;
    let tokOff = m.u32_3;
    let posOff = m.u4;
    let idx = gid.x;
    if idx >= totalToks * D {
        return;
    }
    let tokIdx = idx / D;
    let d = idx % D;
    let pos = tokIdx % T;
    let tok = srcU32[tokIdx];
    dstA[idx] = srcA[tokOff + tok * D + d] + srcA[posOff + pos * D + d];
}

@compute @workgroup_size(64)
fn embed_tok_bwd(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let totalToks = m.u0;
    let V = m.u1;
    let D = m.u2;
    let gradTokOff = m.u32_3;
    let idx = gid.x;
    if idx >= V * D {
        return;
    }
    let v = idx / D;
    let d = idx % D;
    var acc: f32 = 0.0;
    for (var t: u32 = 0u; t < totalToks; t = t + 1u) {
        if srcU32[t] == v {
            acc = acc + srcA[t * D + d];
        }
    }
    dstA[gradTokOff + idx] = dstA[gradTokOff + idx] + acc;
}

@compute @workgroup_size(64)
fn embed_pos_bwd(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let B = m.u0;
    let T = m.u1;
    let D = m.u2;
    let gradPosOff = m.u32_3;
    let idx = gid.x;
    if idx >= T * D {
        return;
    }
    let pos = idx / D;
    let d = idx % D;
    var acc: f32 = 0.0;
    for (var b: u32 = 0u; b < B; b = b + 1u) {
        acc = acc + srcA[(b * T + pos) * D + d];
    }
    dstA[gradPosOff + idx] = dstA[gradPosOff + idx] + acc;
}

@compute @workgroup_size(64)
fn layernorm_fwd(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let rows = m.u0;
    let D = m.u1;
    let gammaOff = m.u2;
    let betaOff = m.u32_3;
    let xOff = m.u4;
    let outOff = m.u5;
    let rstdOff = m.u6;
    let eps = m.f0;
    let r = gid.x;
    if r >= rows {
        return;
    }
    let xBase = xOff + r * D;
    let outBase = outOff + r * D;
    var mean: f32 = 0.0;
    for (var j: u32 = 0u; j < D; j = j + 1u) {
        mean = mean + srcA[xBase + j];
    }
    mean = mean / f32(D);
    var variance: f32 = 0.0;
    for (var j: u32 = 0u; j < D; j = j + 1u) {
        let diff = srcA[xBase + j] - mean;
        variance = variance + diff * diff;
    }
    variance = variance / f32(D);
    let rstd = 1.0 / sqrt(variance + eps);
    dstC[rstdOff + r] = rstd;
    for (var j: u32 = 0u; j < D; j = j + 1u) {
        let xh = (srcA[xBase + j] - mean) * rstd;
        dstB[outBase + j] = xh;
        dstA[outBase + j] = xh * srcB[gammaOff + j] + srcB[betaOff + j];
    }
}

@compute @workgroup_size(64)
fn layernorm_bwd_stats(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let rows = m.u0;
    let D = m.u1;
    let gammaOff = m.u2;
    let gradOutOff = m.u32_3;
    let xhatOff = m.u4;
    let r = gid.x;
    if r >= rows {
        return;
    }
    let goBase = gradOutOff + r * D;
    let xhBase = xhatOff + r * D;
    var sumDxhat: f32 = 0.0;
    var sumDxhatXhat: f32 = 0.0;
    for (var j: u32 = 0u; j < D; j = j + 1u) {
        let dxhat = srcA[goBase + j] * srcC[gammaOff + j];
        sumDxhat = sumDxhat + dxhat;
        sumDxhatXhat = sumDxhatXhat + dxhat * srcB[xhBase + j];
    }
    let invD = 1.0 / f32(D);
    dstA[r * 2u] = sumDxhat * invD;
    dstA[r * 2u + 1u] = sumDxhatXhat * invD;
}

@compute @workgroup_size(64)
fn layernorm_bwd_x(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let rows = m.u0;
    let D = m.u1;
    let gammaOff = m.u2;
    let gradOutOff = m.u32_3;
    let xhatOff = m.u4;
    let rstdOff = m.u5;
    let gradXOff = m.u6;
    let accumulate = m.u7;
    let idx = gid.x;
    if idx >= rows * D {
        return;
    }
    let r = idx / D;
    let j = idx % D;
    let rstd = srcD[rstdOff + r];
    let xh = srcB[xhatOff + idx];
    let dxhat = srcA[gradOutOff + idx] * srcC[gammaOff + j];
    let dx = rstd * (dxhat - srcE[r * 2u] - xh * srcE[r * 2u + 1u]);
    if accumulate != 0u {
        dstA[gradXOff + idx] = dstA[gradXOff + idx] + dx;
    } else {
        dstA[gradXOff + idx] = dx;
    }
}

@compute @workgroup_size(64)
fn layernorm_bwd_params(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let rows = m.u0;
    let D = m.u1;
    let gradOutOff = m.u2;
    let xhatOff = m.u32_3;
    let gradGammaOff = m.u4;
    let gradBetaOff = m.u5;
    let j = gid.x;
    if j >= D {
        return;
    }
    var dg: f32 = 0.0;
    var db: f32 = 0.0;
    for (var r: u32 = 0u; r < rows; r = r + 1u) {
        let go = srcA[gradOutOff + r * D + j];
        dg = dg + go * srcB[xhatOff + r * D + j];
        db = db + go;
    }
    dstA[gradGammaOff + j] = dstA[gradGammaOff + j] + dg;
    dstA[gradBetaOff + j] = dstA[gradBetaOff + j] + db;
}

@compute @workgroup_size(64)
fn linear_fwd(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let M = m.u0;
    let N = m.u1;
    let K = m.u2;
    let xOff = m.u32_3;
    let wOff = m.u4;
    let bOff = m.u5;
    let outOff = m.u6;
    let idx = gid.x;
    if idx >= M * N {
        return;
    }
    let row = idx / N;
    let n = idx % N;
    var acc: f32 = srcB[bOff + n];
    let xRow = xOff + row * K;
    let wRow = wOff + n * K;
    for (var k: u32 = 0u; k < K; k = k + 1u) {
        acc = acc + srcA[xRow + k] * srcB[wRow + k];
    }
    dstA[outOff + idx] = acc;
}

@compute @workgroup_size(64)
fn linear_bwd_x(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let M = m.u0;
    let N = m.u1;
    let K = m.u2;
    let gradYOff = m.u32_3;
    let wOff = m.u4;
    let gradXOff = m.u5;
    let accumulate = m.u6;
    let idx = gid.x;
    if idx >= M * K {
        return;
    }
    let row = idx / K;
    let k = idx % K;
    let gyRow = gradYOff + row * N;
    var acc: f32 = 0.0;
    for (var n: u32 = 0u; n < N; n = n + 1u) {
        acc = acc + srcA[gyRow + n] * srcB[wOff + n * K + k];
    }
    if accumulate != 0u {
        dstA[gradXOff + idx] = dstA[gradXOff + idx] + acc;
    } else {
        dstA[gradXOff + idx] = acc;
    }
}

@compute @workgroup_size(64)
fn linear_bwd_w(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let M = m.u0;
    let N = m.u1;
    let K = m.u2;
    let gradYOff = m.u32_3;
    let xOff = m.u4;
    let gradWOff = m.u5;
    let idx = gid.x;
    if idx >= N * K {
        return;
    }
    let n = idx / K;
    let k = idx % K;
    var acc: f32 = 0.0;
    for (var row: u32 = 0u; row < M; row = row + 1u) {
        acc = acc + srcA[gradYOff + row * N + n] * srcB[xOff + row * K + k];
    }
    dstA[gradWOff + idx] = dstA[gradWOff + idx] + acc;
}

@compute @workgroup_size(64)
fn linear_bwd_b(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let M = m.u0;
    let N = m.u1;
    let gradYOff = m.u2;
    let gradBOff = m.u32_3;
    let n = gid.x;
    if n >= N {
        return;
    }
    var acc: f32 = 0.0;
    for (var row: u32 = 0u; row < M; row = row + 1u) {
        acc = acc + srcA[gradYOff + row * N + n];
    }
    dstA[gradBOff + n] = dstA[gradBOff + n] + acc;
}

@compute @workgroup_size(64)
fn relu_fwd(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let xOff = m.u0;
    let outOff = m.u1;
    let count = m.u2;
    let idx = gid.x;
    if idx >= count {
        return;
    }
    let v = srcA[xOff + idx];
    let bits = bitcast<u32>(v);
    if (bits & 0x7fffffffu) > 0x7f800000u {
        dstA[outOff + idx] = v;
    } else if v > 0.0 {
        dstA[outOff + idx] = v;
    } else {
        dstA[outOff + idx] = 0.0;
    }
}

@compute @workgroup_size(64)
fn relu_bwd_inplace(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let xPreOff = m.u0;
    let gradOff = m.u1;
    let count = m.u2;
    let idx = gid.x;
    if idx >= count {
        return;
    }
    if !(srcA[xPreOff + idx] > 0.0) {
        dstA[gradOff + idx] = 0.0;
    }
}

@compute @workgroup_size(64)
fn vec_add(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let aOff = m.u0;
    let bOff = m.u1;
    let outOff = m.u2;
    let count = m.u32_3;
    let idx = gid.x;
    if idx >= count {
        return;
    }
    dstA[outOff + idx] = srcA[aOff + idx] + srcB[bOff + idx];
}

@compute @workgroup_size(64)
fn vec_accum(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let srcOff = m.u0;
    let dstOff = m.u1;
    let count = m.u2;
    let idx = gid.x;
    if idx >= count {
        return;
    }
    dstA[dstOff + idx] = dstA[dstOff + idx] + srcA[srcOff + idx];
}

@compute @workgroup_size(64)
fn attn_fwd(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let B = m.u0;
    let T = m.u1;
    let D = m.u2;
    let H = m.u32_3;
    let actOff = m.u4;
    let probOff = m.u5;
    let row = gid.x;
    if row >= B * H * T {
        return;
    }
    let t = row % T;
    let rem = row / T;
    let h = rem % H;
    let b = rem / H;
    let hd = D / H;
    let scale = 1.0 / sqrt(f32(hd));
    let pBase = probOff + ((b * H + h) * T + t) * T;
    let qBase = actOff + (b * T + t) * D + h * hd;

    var maxScore: f32 = -1.0e30;
    for (var s: u32 = 0u; s <= t; s = s + 1u) {
        let kBase = actOff + (b * T + s) * D + h * hd;
        var dot: f32 = 0.0;
        for (var i: u32 = 0u; i < hd; i = i + 1u) {
            dot = dot + srcA[qBase + i] * srcB[kBase + i];
        }
        let sc = dot * scale;
        dstA[pBase + s] = sc;
        if sc > maxScore {
            maxScore = sc;
        }
    }
    for (var s: u32 = t + 1u; s < T; s = s + 1u) {
        dstA[pBase + s] = 0.0;
    }

    var sumExp: f32 = 0.0;
    for (var s: u32 = 0u; s <= t; s = s + 1u) {
        let w = exp(dstA[pBase + s] - maxScore);
        dstA[pBase + s] = w;
        sumExp = sumExp + w;
    }
    let invSum = 1.0 / sumExp;
    for (var s: u32 = 0u; s <= t; s = s + 1u) {
        dstA[pBase + s] = dstA[pBase + s] * invSum;
    }

    let outBase = actOff + (b * T + t) * D + h * hd;
    for (var i: u32 = 0u; i < hd; i = i + 1u) {
        var acc: f32 = 0.0;
        for (var s: u32 = 0u; s <= t; s = s + 1u) {
            let vBase = actOff + (b * T + s) * D + h * hd;
            acc = acc + dstA[pBase + s] * srcC[vBase + i];
        }
        dstB[outBase + i] = acc;
    }
}

@compute @workgroup_size(64)
fn attn_bwd_dscores(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let B = m.u0;
    let T = m.u1;
    let D = m.u2;
    let H = m.u32_3;
    let actOff = m.u4;
    let probOff = m.u5;
    let row = gid.x;
    if row >= B * H * T {
        return;
    }
    let t = row % T;
    let rem = row / T;
    let h = rem % H;
    let b = rem / H;
    let hd = D / H;
    let scale = 1.0 / sqrt(f32(hd));
    let pBase = probOff + ((b * H + h) * T + t) * T;
    let dpBase = ((b * H + h) * T + t) * T;
    let goBase = (b * T + t) * D + h * hd;

    var dotProd: f32 = 0.0;
    for (var s: u32 = 0u; s <= t; s = s + 1u) {
        let vBase = actOff + (b * T + s) * D + h * hd;
        var dp: f32 = 0.0;
        for (var i: u32 = 0u; i < hd; i = i + 1u) {
            dp = dp + srcA[goBase + i] * srcB[vBase + i];
        }
        dstA[dpBase + s] = dp;
        dotProd = dotProd + srcC[pBase + s] * dp;
    }
    for (var s: u32 = 0u; s <= t; s = s + 1u) {
        dstA[dpBase + s] = srcC[pBase + s] * (dstA[dpBase + s] - dotProd) * scale;
    }
    for (var s: u32 = t + 1u; s < T; s = s + 1u) {
        dstA[dpBase + s] = 0.0;
    }
}

@compute @workgroup_size(64)
fn attn_bwd_q(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let B = m.u0;
    let T = m.u1;
    let D = m.u2;
    let H = m.u32_3;
    let actOff = m.u4;
    let idx = gid.x;
    if idx >= B * T * D {
        return;
    }
    let d = idx % D;
    let bt = idx / D;
    let b = bt / T;
    let t = bt % T;
    let hd = D / H;
    let h = d / hd;
    let dpBase = ((b * H + h) * T + t) * T;
    var acc: f32 = 0.0;
    for (var s: u32 = 0u; s <= t; s = s + 1u) {
        acc = acc + srcA[dpBase + s] * srcB[actOff + (b * T + s) * D + d];
    }
    dstA[idx] = acc;
}

@compute @workgroup_size(64)
fn attn_bwd_kv(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let B = m.u0;
    let T = m.u1;
    let D = m.u2;
    let H = m.u32_3;
    let actOff = m.u4;
    let probOff = m.u5;
    let idx = gid.x;
    if idx >= B * T * D {
        return;
    }
    let d = idx % D;
    let bs = idx / D;
    let b = bs / T;
    let s = bs % T;
    let hd = D / H;
    let h = d / hd;
    let pHead = probOff + (b * H + h) * T * T;
    let dpHead = (b * H + h) * T * T;
    var gk: f32 = 0.0;
    var gv: f32 = 0.0;
    for (var t: u32 = s; t < T; t = t + 1u) {
        let qIdx = (b * T + t) * D + d;
        gk = gk + srcB[dpHead + t * T + s] * srcC[actOff + qIdx];
        gv = gv + srcA[pHead + t * T + s] * srcD[qIdx];
    }
    dstA[idx] = gk;
    dstB[idx] = gv;
}

@compute @workgroup_size(64)
fn cross_entropy_rows(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let rows = m.u0;
    let V = m.u1;
    let ignoreTok = m.u2;
    let r = gid.x;
    if r >= rows {
        return;
    }
    let tgt = srcU32[r];
    let base = r * V;
    if tgt == ignoreTok {
        for (var v: u32 = 0u; v < V; v = v + 1u) {
            dstA[base + v] = 0.0;
        }
        dstB[r] = -1.0;
        return;
    }
    if tgt >= V {
        for (var v: u32 = 0u; v < V; v = v + 1u) {
            dstA[base + v] = 0.0;
        }
        dstB[r] = -1.0;
        atomicOr(&dstU32[3], 2u);
        return;
    }
    var maxL: f32 = srcA[base];
    for (var v: u32 = 1u; v < V; v = v + 1u) {
        let lv = srcA[base + v];
        if lv > maxL {
            maxL = lv;
        }
    }
    var sumExp: f32 = 0.0;
    for (var v: u32 = 0u; v < V; v = v + 1u) {
        let ev = exp(srcA[base + v] - maxL);
        dstA[base + v] = ev;
        sumExp = sumExp + ev;
    }
    let invSum = 1.0 / sumExp;
    let targetProb = dstA[base + tgt] * invSum;
    for (var v: u32 = 0u; v < V; v = v + 1u) {
        let p = dstA[base + v] * invSum;
        if v == tgt {
            dstA[base + v] = p - 1.0;
        } else {
            dstA[base + v] = p;
        }
    }
    if (bitcast<u32>(sumExp) & 0x7f800000u) == 0x7f800000u || sumExp <= 0.0 {
        atomicOr(&dstU32[3], 1u);
    }
    let safeP = max(targetProb, 1.0e-12);
    dstB[r] = -log(safeP);
}

@compute @workgroup_size(1)
fn cross_entropy_reduce(@builtin(global_invocation_id) gid: vec3<u32>)
{
    if gid.x != 0u {
        return;
    }
    let rows = m.u0;
    var sumLoss: f32 = 0.0;
    var validCount: u32 = 0u;
    for (var r: u32 = 0u; r < rows; r = r + 1u) {
        let rl = srcA[r];
        let bits = bitcast<u32>(rl);
        if rl >= 0.0 || ((bits & 0x7fffffffu) > 0x7f800000u) {
            sumLoss = sumLoss + rl;
            validCount = validCount + 1u;
        }
    }
    var meanLoss: f32 = 0.0;
    var invValid: f32 = 0.0;
    if validCount > 0u {
        meanLoss = sumLoss / f32(validCount);
        invValid = 1.0 / f32(validCount);
    }
    atomicStore(&dstU32[0], bitcast<u32>(meanLoss));
    atomicStore(&dstU32[1], bitcast<u32>(invValid));
    atomicStore(&dstU32[2], validCount);
    if validCount == 0u {
        atomicOr(&dstU32[3], 4u);
    }
    if (bitcast<u32>(meanLoss) & 0x7f800000u) == 0x7f800000u {
        atomicOr(&dstU32[3], 1u);
    }
}

@compute @workgroup_size(64)
fn cross_entropy_scale(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let count = m.u0;
    let idx = gid.x;
    if idx >= count {
        return;
    }
    let invValid = bitcast<f32>(atomicLoad(&dstU32[1]));
    dstA[idx] = dstA[idx] * invValid;
}

@compute @workgroup_size(64)
fn sgd_candidate(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let count = m.u0;
    let lr = m.f0;
    let idx = gid.x;
    if idx >= count {
        return;
    }
    let p = srcA[idx];
    let g = srcB[idx];
    let next = p - lr * g;
    let gBad = (bitcast<u32>(g) & 0x7f800000u) == 0x7f800000u;
    let nBad = (bitcast<u32>(next) & 0x7f800000u) == 0x7f800000u;
    if gBad || nBad {
        atomicOr(&dstU32[3], 1u);
        return;
    }
    dstA[idx] = next;
}

@compute @workgroup_size(64)
fn kv_embed_tok(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let tok = m.u0;
    let pos = m.u1;
    let D = m.u2;
    let tokOff = m.u32_3;
    let posOff = m.u4;
    let d = gid.x;
    if d >= D {
        return;
    }
    dstA[d] = srcA[tokOff + tok * D + d] + srcA[posOff + pos * D + d];
}

@compute @workgroup_size(64)
fn kv_attn_scores(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let kOff = m.u0;
    let pos = m.u1;
    let cap = m.u2;
    let D = m.u32_3;
    let H = m.u4;
    let h = gid.x;
    if h >= H {
        return;
    }
    let hd = D / H;
    let scale = 1.0 / sqrt(f32(hd));
    let qBase = h * hd;
    let sBase = h * cap;

    var maxScore: f32 = -1.0e30;
    for (var s: u32 = 0u; s <= pos; s = s + 1u) {
        let kBase = kOff + s * D + h * hd;
        var dot: f32 = 0.0;
        for (var i: u32 = 0u; i < hd; i = i + 1u) {
            dot = dot + srcA[qBase + i] * srcB[kBase + i];
        }
        let sc = dot * scale;
        dstA[sBase + s] = sc;
        if sc > maxScore {
            maxScore = sc;
        }
    }
    var sumExp: f32 = 0.0;
    for (var s: u32 = 0u; s <= pos; s = s + 1u) {
        let w = exp(dstA[sBase + s] - maxScore);
        dstA[sBase + s] = w;
        sumExp = sumExp + w;
    }
    let invSum = 1.0 / sumExp;
    for (var s: u32 = 0u; s <= pos; s = s + 1u) {
        dstA[sBase + s] = dstA[sBase + s] * invSum;
    }
}

@compute @workgroup_size(64)
fn kv_attn_out(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let vOff = m.u0;
    let pos = m.u1;
    let cap = m.u2;
    let D = m.u32_3;
    let H = m.u4;
    let d = gid.x;
    if d >= D {
        return;
    }
    let hd = D / H;
    let h = d / hd;
    let sBase = h * cap;
    var acc: f32 = 0.0;
    for (var s: u32 = 0u; s <= pos; s = s + 1u) {
        acc = acc + srcA[sBase + s] * srcB[vOff + s * D + d];
    }
    dstA[d] = acc;
}

@compute @workgroup_size(1)
fn kv_argmax_logits(@builtin(global_invocation_id) gid: vec3<u32>)
{
    let vocabSize = m.u0;
    var bestIdx: u32 = 0u;
    var bestVal: f32 = -1.0e38;
    var bad: bool = false;
    for (var i: u32 = 0u; i < vocabSize; i = i + 1u) {
        let v = srcA[i];
        if ((bitcast<u32>(v) & 0x7f800000u) == 0x7f800000u) {
            bad = true;
            break;
        }
        if (v > bestVal) {
            bestVal = v;
            bestIdx = i;
        }
    }
    atomicStore(&dstU32[0], select(bestIdx, 0xffffffffu, bad));
}
