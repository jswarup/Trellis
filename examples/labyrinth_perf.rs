// labyrinth_perf.rs --------------------------------------------------------------------------------
#![allow(non_snake_case)]
#![allow(clippy::needless_return)]

use std::alloc::{GlobalAlloc, Layout as AllocLayout, System};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use trellislib::labyrinth::{
    ByteCorpus, CudaDecoderInferenceSession, CudaDecoderTrainingSession, DecoderConfig,
    GenerationRequest, K_BOS_TOKEN, K_BYTE_VOCAB_SIZE, K_DEFAULT_LAYER_NORM_EPS,
    PreparedDecoderModel, WgpuDecoderInferenceSession, WgpuDecoderTrainingSession,
};
use trellislib::silo::{Arr, Buff, USeg};
use trellislib::swarm::cuda_engine::CudaOxideEngine;
use trellislib::swarm::wgpu_engine::WgpuComputeEngine;

// Executable decoder performance measurements with allocation accounting.

//-------------------------------------------------------------------------------------------------

/// Global allocator wrapper counting allocations during a performance example.
struct CountingAllocator;
static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
static ALLOCATED_BYTES: AtomicU64 = AtomicU64::new(0);
static LIVE_BYTES: AtomicU64 = AtomicU64::new(0);
static PEAK_LIVE_BYTES: AtomicU64 = AtomicU64::new(0);

// Update peak
fn UpdatePeak(live: u64)
{
    let mut prev = PEAK_LIVE_BYTES.load(Ordering::Relaxed);
    while live > prev
    {
        match PEAK_LIVE_BYTES.compare_exchange_weak(prev, live, Ordering::Relaxed, Ordering::Relaxed)
        {
            Ok(_) => break,
            Err(actual) => prev = actual,
        }
    }
}

unsafe impl GlobalAlloc for CountingAllocator
{
    // Allocate memory and update allocation counters
    unsafe fn alloc(&self, layout: AllocLayout) -> *mut u8
    {
        let sz = layout.size() as u64;
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        ALLOCATED_BYTES.fetch_add(sz, Ordering::Relaxed);
        let live = LIVE_BYTES.fetch_add(sz, Ordering::Relaxed) + sz;
        UpdatePeak(live);
        unsafe { System.alloc(layout) }
    }

    // Allocate zeroed
    unsafe fn alloc_zeroed(&self, layout: AllocLayout) -> *mut u8
    {
        let sz = layout.size() as u64;
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        ALLOCATED_BYTES.fetch_add(sz, Ordering::Relaxed);
        let live = LIVE_BYTES.fetch_add(sz, Ordering::Relaxed) + sz;
        UpdatePeak(live);
        unsafe { System.alloc_zeroed(layout) }
    }

    // Resize an allocation while recording its cost
    unsafe fn realloc(&self, ptr: *mut u8, layout: AllocLayout, size: usize) -> *mut u8
    {
        let oldSz = layout.size() as u64;
        let newSz = size as u64;
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        ALLOCATED_BYTES.fetch_add(newSz, Ordering::Relaxed);
        if newSz >= oldSz
        {
            let live = LIVE_BYTES.fetch_add(newSz - oldSz, Ordering::Relaxed) + (newSz - oldSz);
            UpdatePeak(live);
        }
        else
        {
            LIVE_BYTES.fetch_sub(oldSz - newSz, Ordering::Relaxed);
        }
        unsafe { System.realloc(ptr, layout, size) }
    }

    // Release the allocation and update allocation accounting
    unsafe fn dealloc(&self, ptr: *mut u8, layout: AllocLayout)
    {
        LIVE_BYTES.fetch_sub(layout.size() as u64, Ordering::Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

//-------------------------------------------------------------------------------------------------

// Reset counters
fn ResetCounters()
{
    ALLOCATIONS.store(0, Ordering::Relaxed);
    ALLOCATED_BYTES.store(0, Ordering::Relaxed);
    PEAK_LIVE_BYTES.store(LIVE_BYTES.load(Ordering::Relaxed), Ordering::Relaxed);
}

// Statistics ms
fn StatsMs(samples: &[Duration]) -> (f64, f64, f64)
{
    let mut ms: Vec<f64> = samples.iter().map(|d| d.as_secs_f64() * 1000.0).collect();
    ms.sort_by(|a, b| a.total_cmp(b));
    let min = *ms.first().unwrap_or(&0.0);
    let max = *ms.last().unwrap_or(&0.0);
    let med = ms[ms.len() / 2];
    return (med, min, max);
}

// Bench training
fn BenchTraining(name: &str, config: DecoderConfig, steps: u32, runs: usize)
{
    let corpus = ByteCorpus::DefaultFixture(config.context_len).unwrap();
    let model = PreparedDecoderModel::Prepare(config).unwrap();
    let totalToks = config.batch_size * config.context_len;
    let mut inputs = Buff::FromDispenser(steps * totalToks, |_| 0u32);
    let mut targets = Buff::FromDispenser(steps * totalToks, |_| 0u32);
    let mut cur = 0u32;
    USeg::FromLen(steps).Traverse(|s| {
        let off = s * totalToks;
        let mut iMut = inputs.MutArr();
        let mut tMut = targets.MutArr();
        cur = corpus
            .FillOrderedBatch(false, cur, config.batch_size, iMut.Slice(off, totalToks), tMut.Slice(off, totalToks))
            .unwrap();
    });
    let tokensPerRun = (steps as f64) * (totalToks as f64);

    println!("\n=== Training {name} (B={}, T={}, D={}, L={}, steps={steps}, params={}) ===",
        config.batch_size, config.context_len, config.model_width, config.num_layers, model.TotalParams());

    let mut cpuTimes = Vec::with_capacity(runs);
    let mut cpuLoss = 0.0f32;
    ResetCounters();
    for _ in 0..runs
    {
        let mut run = model.AllocInit(42).unwrap();
        let t0 = Instant::now();
        USeg::FromLen(steps).Traverse(|s| {
            let off = s * totalToks;
            let rep = run
                .StepBatch(inputs.Arr().Slice(off, totalToks), targets.Arr().Slice(off, totalToks), cur, None)
                .unwrap();
            cpuLoss = rep.loss;
        });
        cpuTimes.push(t0.elapsed());
    }
    let (med, min, max) = StatsMs(&cpuTimes);
    let tokPerSec = tokensPerRun / (med / 1000.0);
    println!(
        "  CPU : median={med:.2} ms (range {min:.2}..{max:.2} ms), {tokPerSec:.0} tok/s, loss={cpuLoss:.4}, allocs={}, peakKB={}",
        ALLOCATIONS.load(Ordering::Relaxed),
        PEAK_LIVE_BYTES.load(Ordering::Relaxed) / 1024
    );

    if let Ok(engine) = WgpuComputeEngine::New()
    {
        let initRun = model.AllocInit(42).unwrap();
        let prepStart = Instant::now();
        let mut sess = WgpuDecoderTrainingSession::NewFromRun(&engine, &initRun).unwrap();
        let prepMs = prepStart.elapsed().as_secs_f64() * 1000.0;
        let mut times = Vec::with_capacity(runs);
        let mut loss = 0.0f32;
        let tBefore = sess.Telemetry();
        for _ in 0..runs
        {
            sess = WgpuDecoderTrainingSession::NewFromRun(&engine, &initRun).unwrap();
            let t0 = Instant::now();
            USeg::FromLen(steps).Traverse(|s| {
                let off = s * totalToks;
                let rep = sess
                    .TrainStep(
                        inputs.Arr().Slice(off, totalToks),
                        targets.Arr().Slice(off, totalToks),
                        config.batch_size,
                        config.context_len,
                        cur,
                        None,
                    )
                    .unwrap();
                loss = rep.loss;
            });
            times.push(t0.elapsed());
        }
        let tAfter = sess.Telemetry();
        let dtohPerStep = (tAfter.device_to_host_bytes.saturating_sub(tBefore.device_to_host_bytes)) / (steps as u64);
        let (med, min, max) = StatsMs(&times);
        let tokPerSec = tokensPerRun / (med / 1000.0);
        println!(
            "  WGPU: median={med:.2} ms (range {min:.2}..{max:.2} ms), prep={prepMs:.2} ms, {tokPerSec:.0} tok/s, loss={loss:.4}, resKB={}, DtoH/step={dtohPerStep} B",
            tAfter.resident_device_bytes / 1024,
        );
    }

    if let Ok(engine) = CudaOxideEngine::New()
    {
        let initRun = model.AllocInit(42).unwrap();
        let prepStart = Instant::now();
        let mut sess = CudaDecoderTrainingSession::NewFromRun(&engine, &initRun).unwrap();
        let prepMs = prepStart.elapsed().as_secs_f64() * 1000.0;
        let mut times = Vec::with_capacity(runs);
        let mut loss = 0.0f32;
        let mut dtohPerStep = 0u64;
        for _ in 0..runs
        {
            sess = CudaDecoderTrainingSession::NewFromRun(&engine, &initRun).unwrap();
            let b0 = sess.Telemetry();
            let t0 = Instant::now();
            USeg::FromLen(steps).Traverse(|s| {
                let off = s * totalToks;
                let rep = sess
                    .TrainStep(
                        inputs.Arr().Slice(off, totalToks),
                        targets.Arr().Slice(off, totalToks),
                        config.batch_size,
                        config.context_len,
                        cur,
                        None,
                    )
                    .unwrap();
                loss = rep.loss;
            });
            times.push(t0.elapsed());
            dtohPerStep = (sess.Telemetry().device_to_host_bytes - b0.device_to_host_bytes) / (steps as u64);
        }
        let tel = sess.Telemetry();
        let (med, min, max) = StatsMs(&times);
        let tokPerSec = tokensPerRun / (med / 1000.0);
        println!(
            "  CUDA: median={med:.2} ms (range {min:.2}..{max:.2} ms), prep={prepMs:.2} ms, {tokPerSec:.0} tok/s, loss={loss:.4}, resKB={}, DtoH/step={dtohPerStep} B",
            tel.resident_device_bytes / 1024,
        );
    }
}

// Bench inference
fn BenchInference(config: DecoderConfig, promptLen: u32, genTokens: u32, runs: usize)
{
    let model = PreparedDecoderModel::Prepare(config).unwrap();
    let run = model.AllocInit(99).unwrap();
    let mut prompt = Vec::with_capacity(promptLen as usize);
    prompt.push(K_BOS_TOKEN);
    for i in 1..promptLen
    {
        prompt.push(u32::from(b'a') + (i % 26));
    }

    println!("\n=== KV-Cache Inference (T={}, D={}, L={}, prompt={}, gen={}) ===",
        config.context_len, config.model_width, config.num_layers, promptLen, genTokens);

    let mut prefillTimes = Vec::with_capacity(runs);
    let mut ttftTimes = Vec::with_capacity(runs);
    let mut decodeTimes = Vec::with_capacity(runs);
    for _ in 0..runs
    {
        let mut sess = run.AllocInference(config.context_len).unwrap();
        let t0 = Instant::now();
        sess.Prefill(Arr::from(&prompt[..]), None).unwrap();
        let p = t0.elapsed();
        prefillTimes.push(p);

        let t1 = Instant::now();
        sess.Generate(GenerationRequest {
            request_id: 1,
            max_new_tokens: 1,
            context_limit: config.context_len,
        }, None).unwrap();
        ttftTimes.push(p + t1.elapsed());

        let t2 = Instant::now();
        sess.Generate(GenerationRequest {
            request_id: 2,
            max_new_tokens: genTokens.saturating_sub(1),
            context_limit: config.context_len,
        }, None).unwrap();
        decodeTimes.push(t2.elapsed());
    }
    let (pMed, _, _) = StatsMs(&prefillTimes);
    let (ttftMed, _, _) = StatsMs(&ttftTimes);
    let (dMed, dMin, dMax) = StatsMs(&decodeTimes);
    let tokS = ((genTokens.saturating_sub(1)) as f64) / (dMed / 1000.0);
    println!("  CPU : prefill={pMed:.3} ms, TTFT={ttftMed:.3} ms, decode={}tok={dMed:.3} ms ({dMin:.3}..{dMax:.3}), {tokS:.0} tok/s",
        genTokens.saturating_sub(1));

    if let Ok(engine) = WgpuComputeEngine::New()
    {
        let mut prefill = Vec::with_capacity(runs);
        let mut ttft = Vec::with_capacity(runs);
        let mut decode = Vec::with_capacity(runs);
        for _ in 0..runs
        {
            let mut sess = WgpuDecoderInferenceSession::NewFromRun(&engine, &run).unwrap();
            let t0 = Instant::now();
            let mut next = sess.PrefillSync(Arr::from(&prompt[..])).unwrap();
            let p = t0.elapsed();
            prefill.push(p);

            let t1 = Instant::now();
            next = sess.StepTokenSync(next).unwrap();
            ttft.push(p + t1.elapsed());

            let t2 = Instant::now();
            for _ in 1..genTokens
            {
                next = sess.StepTokenSync(next).unwrap();
            }
            decode.push(t2.elapsed());
        }
        let (pMed, _, _) = StatsMs(&prefill);
        let (ttftMed, _, _) = StatsMs(&ttft);
        let (dMed, dMin, dMax) = StatsMs(&decode);
        let tokS = ((genTokens.saturating_sub(1)) as f64) / (dMed / 1000.0);
        println!("  WGPU (logits): prefill={pMed:.3} ms, TTFT={ttftMed:.3} ms, decode={}tok={dMed:.3} ms ({dMin:.3}..{dMax:.3}), {tokS:.0} tok/s",
            genTokens.saturating_sub(1));

        let mut fastPrefill = Vec::with_capacity(runs);
        let mut fastTtft = Vec::with_capacity(runs);
        let mut fastDecode = Vec::with_capacity(runs);
        let mut fastDtoH = 0u64;
        for _ in 0..runs
        {
            let mut sess = WgpuDecoderInferenceSession::NewFromRun(&engine, &run).unwrap();
            let t0 = Instant::now();
            let mut next = sess.PrefillFastSync(Arr::from(&prompt[..])).unwrap();
            let p = t0.elapsed();
            fastPrefill.push(p);

            let t1 = Instant::now();
            next = sess.StepTokenFastSync(next).unwrap();
            fastTtft.push(p + t1.elapsed());

            let b0 = sess.DeviceToHostBytes();
            let t2 = Instant::now();
            for _ in 1..genTokens
            {
                next = sess.StepTokenFastSync(next).unwrap();
            }
            fastDecode.push(t2.elapsed());
            fastDtoH = (sess.DeviceToHostBytes() - b0) / u64::from(genTokens.saturating_sub(1).max(1));
        }
        let (pMed, _, _) = StatsMs(&fastPrefill);
        let (ttftMed, _, _) = StatsMs(&fastTtft);
        let (dMed, dMin, dMax) = StatsMs(&fastDecode);
        let tokS = ((genTokens.saturating_sub(1)) as f64) / (dMed / 1000.0);
        println!("  WGPU (4B max): prefill={pMed:.3} ms, TTFT={ttftMed:.3} ms, decode={}tok={dMed:.3} ms ({dMin:.3}..{dMax:.3}), {tokS:.0} tok/s, DtoH={fastDtoH} B/tok",
            genTokens.saturating_sub(1));
    }

    if let Ok(engine) = CudaOxideEngine::New()
    {
        let mut prefill = Vec::with_capacity(runs);
        let mut ttft = Vec::with_capacity(runs);
        let mut decode = Vec::with_capacity(runs);
        for _ in 0..runs
        {
            let mut sess = CudaDecoderInferenceSession::NewFromRun(&engine, &run).unwrap();
            let t0 = Instant::now();
            let mut next = sess.PrefillSync(Arr::from(&prompt[..])).unwrap();
            let p = t0.elapsed();
            prefill.push(p);

            let t1 = Instant::now();
            next = sess.StepTokenSync(next).unwrap();
            ttft.push(p + t1.elapsed());

            let t2 = Instant::now();
            for _ in 1..genTokens
            {
                next = sess.StepTokenSync(next).unwrap();
            }
            decode.push(t2.elapsed());
        }
        let (pMed, _, _) = StatsMs(&prefill);
        let (ttftMed, _, _) = StatsMs(&ttft);
        let (dMed, dMin, dMax) = StatsMs(&decode);
        let tokS = ((genTokens.saturating_sub(1)) as f64) / (dMed / 1000.0);
        println!("  CUDA (logits): prefill={pMed:.3} ms, TTFT={ttftMed:.3} ms, decode={}tok={dMed:.3} ms ({dMin:.3}..{dMax:.3}), {tokS:.0} tok/s",
            genTokens.saturating_sub(1));

        let mut fastPrefill = Vec::with_capacity(runs);
        let mut fastTtft = Vec::with_capacity(runs);
        let mut fastDecode = Vec::with_capacity(runs);
        let mut fastDtoH = 0u64;
        for _ in 0..runs
        {
            let mut sess = CudaDecoderInferenceSession::NewFromRun(&engine, &run).unwrap();
            let t0 = Instant::now();
            let mut next = sess.PrefillFastSync(Arr::from(&prompt[..])).unwrap();
            let p = t0.elapsed();
            fastPrefill.push(p);

            let t1 = Instant::now();
            next = sess.StepTokenFastSync(next).unwrap();
            fastTtft.push(p + t1.elapsed());

            let b0 = sess.DeviceToHostBytes();
            let t2 = Instant::now();
            for _ in 1..genTokens
            {
                next = sess.StepTokenFastSync(next).unwrap();
            }
            fastDecode.push(t2.elapsed());
            fastDtoH = (sess.DeviceToHostBytes() - b0) / u64::from(genTokens.saturating_sub(1).max(1));
        }
        let (pMed, _, _) = StatsMs(&fastPrefill);
        let (ttftMed, _, _) = StatsMs(&fastTtft);
        let (dMed, dMin, dMax) = StatsMs(&fastDecode);
        let tokS = ((genTokens.saturating_sub(1)) as f64) / (dMed / 1000.0);
        println!("  CUDA (4B max): prefill={pMed:.3} ms, TTFT={ttftMed:.3} ms, decode={}tok={dMed:.3} ms ({dMin:.3}..{dMax:.3}), {tokS:.0} tok/s, DtoH={fastDtoH} B/tok",
            genTokens.saturating_sub(1));
    }
}

// Run the program entry point
fn main()
{
    let runs = 5usize;
    println!("Labyrinth matched benchmark suite (runs={runs})");

    BenchTraining(
        "Decoder-M",
        DecoderConfig {
            vocab_size:     K_BYTE_VOCAB_SIZE,
            context_len:    32,
            model_width:    64,
            num_heads:      4,
            num_layers:     2,
            ffn_width:      256,
            batch_size:     8,
            learning_rate:  0.1,
            layer_norm_eps: K_DEFAULT_LAYER_NORM_EPS,
        },
        4,
        runs,
    );

    BenchInference(
        DecoderConfig {
            vocab_size:     K_BYTE_VOCAB_SIZE,
            context_len:    32,
            model_width:    64,
            num_heads:      4,
            num_layers:     2,
            ffn_width:      256,
            batch_size:     1,
            learning_rate:  0.1,
            layer_norm_eps: K_DEFAULT_LAYER_NORM_EPS,
        },
        8,
        16,
        runs,
    );
}
