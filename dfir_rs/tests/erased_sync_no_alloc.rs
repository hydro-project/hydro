//! `DfirErasedSync::run_available_sync` must not allocate per tick.
//!
//! The async path of a type-erased tick closure has to box its future (an erased future has nowhere
//! else to live across `.await` points), but the sync path pins and polls the future on the
//! concrete side of the vtable, so it should be allocation-free. This test pins that down with a
//! counting global allocator; it lives in its own integration-test binary so the allocator does not
//! see other tests' allocations.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use dfir_rs::dfir_syntax;
use dfir_rs::scheduled::context::DfirErasedSync;

struct Counting;

static ALLOCS: AtomicUsize = AtomicUsize::new(0);

// SAFETY: forwards everything to `System`, only counting calls.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: same contract as `System::alloc`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: same contract as `System::dealloc`.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

#[test]
fn erased_run_available_sync_does_not_allocate() {
    // A graph whose per-tick work itself allocates nothing once warmed up: the input is already
    // exhausted, so each tick only polls the closure and returns.
    let df = dfir_syntax! {
        source_iter(0..0u32) -> for_each(|x| { std::hint::black_box(x); });
    };
    let mut df: DfirErasedSync = df.into_erased_sync();

    // Warm up: first tick may initialize operator state.
    df.run_available_sync();

    let before = ALLOCS.load(Ordering::Relaxed);
    for _ in 0..1_000 {
        df.run_available_sync();
    }
    let after = ALLOCS.load(Ordering::Relaxed);

    assert_eq!(
        after - before,
        0,
        "DfirErasedSync::run_available_sync allocated {} times over 1000 runs",
        after - before
    );
}
