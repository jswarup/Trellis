//! Scoped zero-allocation regression gate for hot-path Trellis kernels.
#![allow(non_snake_case)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use trellislib::fresco::{EvalWorkspace, ExprRepos};
use trellislib::silo::{MutArr, USeg};
use trellislib::swarm::{
    BackendKind, BufferUsage, StandardOpCpuKernelFn, SwarmEngine, WorkgroupDim,
};
use trellislib::symph::{CollatzElem, DoubleElem, StandardOp, VectorAddElem};

struct CountingAlloc;

thread_local! {
    static ALLOC_DEPTH: Cell<usize> = const { Cell::new(0) };
    static ALLOC_COUNT: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: delegates directly to `System` while counting allocations on the active test thread.
unsafe impl GlobalAlloc for CountingAlloc
{
    unsafe fn alloc(&self, layout: Layout) -> *mut u8
    {
        ALLOC_DEPTH.with(|d| {
            if d.get() > 0 {
                ALLOC_COUNT.with(|c| c.set(c.get() + 1));
            }
        });
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout)
    {
        unsafe { System.dealloc(ptr, layout) };
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

fn CountAllocs<T>(f: impl FnOnce() -> T) -> (T, usize)
{
    ALLOC_COUNT.with(|c| c.set(0));
    ALLOC_DEPTH.with(|d| d.set(d.get() + 1));
    let out = f();
    ALLOC_DEPTH.with(|d| d.set(d.get() - 1));
    let count = ALLOC_COUNT.with(|c| c.get());
    (out, count)
}

#[test]
fn HotPathKernelsZeroAlloc()
{
    // 1. Symph CollatzElem, DoubleElem & VectorAddElem inner loops
    let a = [1.0f32, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0];
    let b = [10.0f32, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0];
    let mut out = [0.0f32; 8];
    let mut dbl_out = [1.0f32, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0];
    let mut collatz_out = [0u32; 8];
    let collatz_in = [3u32, 7, 9, 15, 27, 31, 42, 63];

    let (_, allocs) = CountAllocs(|| {
        USeg::FromLen(8).Traverse(|i| {
            VectorAddElem(i, (&a).into(), (&b).into(), (&mut out).into());
            DoubleElem(i, (&mut dbl_out).into());
            CollatzElem(i, (&collatz_in).into(), (&mut collatz_out).into());
        });
    });
    assert_eq!(allocs, 0, "Symph VectorAddElem/DoubleElem/CollatzElem inner loop must not allocate");

    // 2. Swarm CPU device StandardOp::Double kernel lookup + bounded dispatch
    let kernel_fn = StandardOpCpuKernelFn(StandardOp::Double);
    let mut dbl_bytes = [0u8; 32];
    dbl_bytes.copy_from_slice(bytemuck::cast_slice(&a));
    let (_, kernel_allocs) = CountAllocs(|| {
        USeg::FromLen(8).Traverse(|i| {
            let mut out_view = [MutArr::from(dbl_bytes.as_mut_slice())];
            kernel_fn((&[]).into(), (&mut out_view).into(), i, 0, 8);
        });
    });
    assert_eq!(kernel_allocs, 0, "Swarm StandardOpCpuKernelFn inner loop must not allocate");

    let engine = SwarmEngine::New(BackendKind::Cpu);
    let dev = engine.Device();
    let in_buf = dev.CreateBufferInit("in_out", bytemuck::cast_slice(&a).into(), BufferUsage::Storage());
    let (_, dispatch_allocs) = CountAllocs(|| {
        engine
            .ExecuteWith(
                dev,
                StandardOp::Double,
                (&[&in_buf]).into(),
                WorkgroupDim::Linear(1),
            )
            .unwrap();
    });
    assert!(
        dispatch_allocs <= 8,
        "Swarm CPU StandardOp::Double dispatch allocations ({dispatch_allocs}) exceeded bound"
    );

    // 3. Fresco scalar evaluation on pre-parsed Expr with warmed EvalWorkspace
    let mut repos = ExprRepos::New();
    let x_sym = repos.VarCreate("x".into(), true);
    let y_sym = repos.VarCreate("y".into(), true);
    let expr = repos.ParseExpr("x * x + 2.0 * y - 1.0").unwrap();
    let mut ws = EvalWorkspace::New();
    let max_idx = x_sym.max(y_sym) as usize + 1;
    let mut bindings = vec![0.0f64; max_idx];
    bindings[x_sym as usize] = 3.5;
    bindings[y_sym as usize] = 1.25;
    // Warm up workspace capacity once before measuring steady-state eval
    let _ = ws.Evaluate(&repos, expr, bindings.as_slice().into()).unwrap();
    let (val, eval_allocs) =
        CountAllocs(|| ws.Evaluate(&repos, expr, bindings.as_slice().into()).unwrap());
    assert!((val - (3.5 * 3.5 + 2.5 - 1.0)).abs() < 1e-12);
    assert_eq!(eval_allocs, 0, "Fresco EvalWorkspace::Evaluate must not allocate");
}
