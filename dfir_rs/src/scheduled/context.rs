//! Module for the inline DFIR runtime context and execution engine.
//!
//! Provides [`Context`] (the lightweight operator context) and
//! [`Dfir`] (the dataflow execution wrapper).

use std::future::Future;
use std::marker::PhantomData;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::task::{Wake, Waker};

#[cfg(feature = "meta")]
use dfir_lang::diagnostic::{Diagnostic, Diagnostics, SerdeSpan};
#[cfg(feature = "meta")]
use dfir_lang::graph::DfirGraph;

use super::metrics::{DfirMetrics, DfirMetricsIntervals, MetricsState};
use crate::scheduled::ticks::TickInstant;

/// Coordinates waking between [`Context`] (inside the tick closure) and [`Dfir`]
/// (the external runner). Shared via `Arc` between both.
///
/// When external data arrives (e.g., a tokio stream receives a message), the [`ContextCore::waker`]
/// fires, which sets `can_start_tick` and wakes the [`Dfir::run`](Dfir::run) task so it starts a new tick.
/// Implements [`Wake`] directly so it can be used as a `Waker` without an extra wrapper.
#[doc(hidden)]
pub struct WakeState {
    /// Set to `true` when external data arrives, signaling that a new tick should run.
    /// Checked by [`Dfir::run_tick`](Dfir::run_tick) and [`Dfir::run_available`](Dfir::run_available).
    can_start_tick: std::sync::atomic::AtomicBool,
    /// Wakes the [`Dfir::run`](Dfir::run) task from its idle `poll_fn` sleep.
    task_waker: futures::task::AtomicWaker,
}

impl Default for WakeState {
    fn default() -> Self {
        Self {
            can_start_tick: std::sync::atomic::AtomicBool::new(false),
            task_waker: futures::task::AtomicWaker::new(),
        }
    }
}

impl Wake for WakeState {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.can_start_tick.store(true, Ordering::Relaxed);
        self.task_waker.wake();
    }
}

/// The state of a [`Context`] that operators use: the tick counter, the wake state, the metrics,
/// and the buffered tasks. Everything in a context but its I/O struct.
///
/// A [`Context`] dereferences to its `ContextCore`, so operator-generated code calls these methods
/// on both `df` (for prologues: `request_task`) and `context` (for iterators: `current_tick`,
/// `schedule_subgraph`, etc.) whether or not the context has I/O. A tick closure whose context has
/// I/O first splits it into the core and the I/O ([`Context::__split_io`]), so that operators can
/// borrow the core while also borrowing fields of the I/O mutably.
///
/// See [`Context`] for the `M` metrics typestate.
pub struct ContextCore<M: MetricsState = DfirMetrics> {
    /// Counter for number of ticks run.
    current_tick: TickInstant,
    /// Coordinates waking between [`Context`] (inside the tick closure) and [`Dfir`]
    /// (the external runner). Shared via `Arc` between both. Implements [`Wake`].
    wake_state: Arc<WakeState>,
    /// [`Waker`] over `wake_state`, built once at construction. Operators poll external
    /// streams every subgraph run, so [`Self::waker`] lends this out by reference instead of
    /// cloning the `Arc` per poll.
    waker: Waker,
    /// Live-updating DFIR runtime metrics via atomics (`Arc<DfirMetrics>`), or `()`
    /// when metrics are not tracked.
    metrics: M::Handle,
    /// Tasks buffered via [`Self::request_task`], spawned via [`tokio::spawn`] by
    /// [`Dfir::spawn_tasks`] once the runtime is running inside a tokio runtime.
    ///
    /// Futures are required to be `Send` so that `Context` (and therefore [`Dfir`]) can be moved
    /// between threads before being run, and so that the tasks can be spawned onto any tokio
    /// runtime (no `LocalSet` required).
    #[cfg(feature = "tokio")]
    tasks_to_spawn: Vec<Pin<Box<dyn Future<Output = ()> + Send + 'static>>>,
}

/// A lightweight context for inline codegen that avoids the overhead of the full
/// scheduled graph (no tokio channels, no scheduler queues, no loop machinery).
///
/// Dereferences to a [`ContextCore`], which exposes the methods that operator-generated code
/// calls on both `df` (for prologues: `request_task`) and `context` (for iterators:
/// `current_tick`, `schedule_subgraph`, etc.).
///
/// # Metrics typestate
///
/// The `M` type parameter is a [`MetricsState`] typestate which statically records whether this
/// context tracks runtime metrics:
///
/// - `Context<DfirMetrics>` (the default) is created via [`Context::new_with_metrics`] and holds
///   a shared `Arc<DfirMetrics>` handle, accessible via [`ContextCore::metrics`].
/// - `Context<()>` is created via [`Context::new`] and holds no metrics state whatsoever. The
///   `metrics()` accessor does not exist on it, so it is a compile error to try to read metrics
///   from a context which never tracked them.
///
/// # I/O
///
/// The `Io` type parameter is a struct through which the host exchanges data with the dataflow,
/// owned by the context (`()`, the default, for none). It is set via [`Context::with_io`]. Between
/// ticks the host fills its inputs and drains its outputs, via [`Dfir::io_mut`]; during a tick the
/// dataflow's operators read and write its fields.
pub struct Context<M: MetricsState = DfirMetrics, Io = ()> {
    /// Everything but the I/O.
    core: ContextCore<M>,
    /// The I/O struct.
    io: Io,
}

impl Context<()> {
    /// Create a new inline context with a fresh wake state and **no** metrics tracking.
    ///
    /// The returned `Context<()>` statically contains no metrics state. Use
    /// [`Context::new_with_metrics`] to create a `Context<DfirMetrics>` which tracks metrics.
    pub fn new() -> Self {
        Self::with_metrics_handle(())
    }
}

impl Default for Context<()> {
    fn default() -> Self {
        Self::new()
    }
}

impl Context<DfirMetrics> {
    /// Create a new inline context with a fresh wake state and the given (pre-populated) metrics.
    pub fn new_with_metrics(metrics: DfirMetrics) -> Self {
        Self::with_metrics_handle(Arc::new(metrics))
    }
}

impl<M: MetricsState> Context<M> {
    fn with_metrics_handle(metrics: M::Handle) -> Self {
        let wake_state = Arc::<WakeState>::default();
        let waker = Waker::from(Arc::clone(&wake_state));
        Self {
            core: ContextCore {
                current_tick: TickInstant::default(),
                wake_state,
                waker,
                metrics,
                #[cfg(feature = "tokio")]
                tasks_to_spawn: Vec::new(),
            },
            io: (),
        }
    }

    /// Gives this context the I/O struct `io`, through which the host exchanges data with the
    /// dataflow (see [`Context`]).
    pub fn with_io<Io>(self, io: Io) -> Context<M, Io> {
        Context {
            core: self.core,
            io,
        }
    }
}

impl<M: MetricsState, Io> Context<M, Io> {
    /// The I/O struct.
    pub fn io(&self) -> &Io {
        &self.io
    }

    /// The I/O struct, mutably.
    pub fn io_mut(&mut self) -> &mut Io {
        &mut self.io
    }

    /// Splits this context into its core and its I/O struct, so that both can be borrowed at
    /// once: operators borrow the core (`let context = &df;`) while also borrowing fields of the
    /// I/O mutably. Called first thing by generated tick closures whose context has I/O.
    #[doc(hidden)]
    pub fn __split_io(&mut self) -> (&mut ContextCore<M>, &mut Io) {
        (&mut self.core, &mut self.io)
    }
}

impl<M: MetricsState, Io> std::ops::Deref for Context<M, Io> {
    type Target = ContextCore<M>;

    fn deref(&self) -> &ContextCore<M> {
        &self.core
    }
}

impl<M: MetricsState, Io> std::ops::DerefMut for Context<M, Io> {
    fn deref_mut(&mut self) -> &mut ContextCore<M> {
        &mut self.core
    }
}

impl ContextCore<DfirMetrics> {
    /// Returns a reference to the runtime metrics.
    pub fn metrics(&self) -> &Arc<DfirMetrics> {
        &self.metrics
    }
}

impl<M: MetricsState> ContextCore<M> {
    // --- Methods called as `df.xxx()` in operator prologues ---

    /// Buffers an async task to be spawned later by `Dfir::spawn_tasks`.
    ///
    /// Tasks are deferred because `write_prologue` runs during graph construction,
    /// which may occur before a tokio runtime is entered. Buffered tasks are
    /// drained and spawned via [`tokio::spawn`] at the start of
    /// [`Dfir::run_tick`]. Tasks requested after that point remain buffered until
    /// the next call to [`Dfir::run_tick`].
    ///
    /// The future must be `Send` so that the `Context` remains `Send` and so the task can be
    /// spawned onto any tokio runtime.
    #[cfg(feature = "tokio")]
    pub fn request_task<Fut>(&mut self, future: Fut)
    where
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.tasks_to_spawn.push(Box::pin(future));
    }

    // --- Methods called as `context.xxx()` in operator iterators ---

    /// Gets the current tick count.
    pub fn current_tick(&self) -> TickInstant {
        self.current_tick
    }

    /// Signals that external data has arrived and a new tick should be started.
    pub fn schedule_subgraph(&self, is_external: bool) {
        if is_external {
            self.wake_state.wake_by_ref();
        }
    }

    /// Returns a waker that signals external data has arrived.
    ///
    /// The waker is built once per `Context` and lent out, so polling an external stream each
    /// subgraph run costs no `Arc` clone. Call [`Waker::clone`] to obtain an owned copy.
    pub fn waker(&self) -> &Waker {
        &self.waker
    }

    /// Increments the tick counter.
    /// Called by the generated tick closure at the end of each tick.
    #[doc(hidden)]
    pub fn __end_tick(&mut self) {
        self.current_tick += crate::scheduled::ticks::TickDuration::SINGLE_TICK;
    }
}

/// An executable DFIR dataflow, as created by
/// [`dfir_syntax!`](crate::dfir_syntax). Provides the [`Self::run`],
/// [`Self::run_available`], and [`Self::run_tick`] family of methods to
/// execute the dataflow.
///
/// # Design
///
/// The inline codegen generates an `async move |df: &mut Context<M, Io>|` closure that captures
/// dataflow-specific state (handoff buffers, source iterators) and receives the [`Context`]
/// (tick counter, metrics, I/O struct) by reference each tick. `Dfir` owns both the
/// closure and the context, and coordinates tick lifecycle and idle/wake behavior.
///
/// We use a single opaque closure rather than generating a bespoke struct per dataflow because:
/// - The closure naturally captures exactly the state it needs with correct lifetimes
/// - No codegen needed for struct definitions, field accessors, or initialization
/// - Rust's async closure machinery handles the complex state machine (suspend/resume across
///   `.await` points) that would be very difficult to replicate in a generated struct
///
/// The `Tick` type parameter is bounded by [`TickClosure`] (not `AsyncFnMut` directly) so
/// that the runners can be split by what the closure supports ([`TickClosureSync`] /
/// [`TickClosureAsync`]) and to support type erasure ([`TickClosureErasedSync`],
/// [`TickClosureErasedAsync`], [`TickClosureErased`]) for storing graphs of different concrete
/// types in one place (a struct field, or the sim runtime's `Vec` of locations). The concrete
/// (non-erased) path used by trybuild and embedded has zero overhead.
///
/// # Metrics
///
/// Whether this `Dfir` tracks runtime metrics is determined statically by
/// [`TickClosure::Metrics`] (see [`MetricsState`]). The [`Self::metrics`] and
/// [`Self::metrics_intervals`] accessors only exist when `Tick::Metrics = DfirMetrics`. When
/// returning a `Dfir` from a function via `impl TickClosureBoth`, use
/// `Dfir<impl TickClosureBoth<Metrics = DfirMetrics>>` if callers need to access the metrics.
///
/// # I/O
///
/// The context may own an I/O struct, of type [`TickClosure::Io`] (`()` for none), through which
/// the host exchanges data with the dataflow: between ticks it fills the struct's inputs and
/// drains its outputs via [`Self::io_mut`]. Name it in the return type, as in
/// `Dfir<impl TickClosureBoth<Metrics = (), Io = MyIo>>`, so callers can access it.
pub struct Dfir<Tick: TickClosure> {
    /// Closure which runs a single tick when called.
    tick_closure: Tick,
    /// Coordinates waking between [`Context`] (inside the tick closure) and [`Dfir`]
    /// (the external runner). Shared via `Arc` between both. Implements [`Wake`].
    wake_state: Arc<WakeState>,
    /// The inline context, owned by `Dfir` and passed to the tick closure by reference. Owns the
    /// I/O struct, if any (see [`Self::io_mut`]).
    context: Context<Tick::Metrics, Tick::Io>,
    /// See [`Self::meta_graph()`].
    ///
    /// Stored as the serialized JSON string rather than a deserialized [`DfirGraph`], since
    /// `DfirGraph` contains `proc_macro2` types which are `!Send`. Deserialized on demand.
    #[cfg(feature = "meta")]
    meta_graph_json: Option<String>,
    /// See [`Self::diagnostics()`].
    #[cfg(feature = "meta")]
    diagnostics: Option<Vec<Diagnostic<SerdeSpan>>>,
}

/// Base trait of the tick closure traits: names the [`MetricsState`] typestate of the context the
/// closure expects, so that [`Dfir<Tick>`] can be parameterized by the closure alone.
///
/// On its own, this bound gives access to a [`Dfir`]'s metadata ([`Dfir::meta_graph`],
/// [`Dfir::metrics`], ...) but not to any runner. The tick closure traits form a small hierarchy;
/// bound on the one that matches what you need to do with the graph:
///
/// - [`TickClosure`] (this trait): inspect only.
/// - [`TickClosureSync`]: run a tick synchronously ([`Dfir::run_tick_sync`],
///   [`Dfir::run_available_sync`]).
/// - [`TickClosureAsync`]: run a tick as a future ([`Dfir::run_tick`],
///   [`Dfir::run_available`], [`Dfir::run`]).
/// - [`TickClosureBoth`]: both. Implemented automatically for any type implementing the two above.
///   This is what functions returning a concrete generated graph promise:
///   `Dfir<impl TickClosureBoth<Metrics = ..>>`.
///
/// Concrete closures ([`TickClosureAsyncFn`] for `async` ones, [`TickClosureSyncFn`] for plain ones)
/// implement all of them. The type-erased wrappers implement
/// only what their vtable carries, so that erasing a graph for one kind of runner does not
/// instantiate the code for the other: [`TickClosureErasedSync`] is `Sync`-only,
/// [`TickClosureErasedAsync`] is `Async`-only, and [`TickClosureErased`] is both.
pub trait TickClosure {
    /// Whether the context passed to this closure tracks metrics. See [`MetricsState`].
    type Metrics: MetricsState;
    /// The I/O struct of the context passed to this closure (`()` for none). See [`Context`].
    type Io;
}

/// A tick closure that can run a tick synchronously. See [`TickClosure`] for the hierarchy.
///
/// The `&mut Context` parameter is owned by [`Dfir`] and lent to the closure each tick, avoiding
/// shared-ownership overhead for the context.
pub trait TickClosureSync: TickClosure {
    /// Run one tick to completion synchronously. Returns `true` if any subgraph received input
    /// data.
    ///
    /// For closures that are async underneath (e.g. [`TickClosureAsyncFn`]), this polls the tick's
    /// future exactly once on the stack and panics if it yields.
    #[doc(hidden)]
    fn call_tick_sync(&mut self, ctx: &mut Context<Self::Metrics, Self::Io>) -> bool;
}

/// A tick closure that can run a tick as a future. See [`TickClosure`] for the hierarchy.
///
/// The `&mut Context` parameter is owned by [`Dfir`] and lent to the closure each tick, avoiding
/// shared-ownership overhead for the context.
pub trait TickClosureAsync: TickClosure {
    /// Call the tick closure. Returns `true` if any subgraph received input data.
    #[doc(hidden)]
    fn call_tick<'a>(
        &'a mut self,
        ctx: &'a mut Context<Self::Metrics, Self::Io>,
    ) -> impl Future<Output = bool> + 'a;
}

/// A tick closure that supports both the sync and the async runners. Implemented automatically
/// for every type implementing both [`TickClosureSync`] and [`TickClosureAsync`]; see
/// [`TickClosure`] for the hierarchy.
///
/// This is what concrete generated graphs are: `Dfir<impl TickClosureBoth<Metrics = ..>>`.
pub trait TickClosureBoth: TickClosureSync + TickClosureAsync {}

impl<T: TickClosureSync + TickClosureAsync + ?Sized> TickClosureBoth for T {}

/// Polls `fut` exactly once on the stack, panicking if it yields. Shared by every
/// [`TickClosureSync`] implementation that is async underneath.
fn poll_tick_sync(fut: impl Future<Output = bool>) -> bool {
    let mut fut = std::pin::pin!(fut);
    let mut cx = std::task::Context::from_waker(Waker::noop());
    match fut.as_mut().poll(&mut cx) {
        std::task::Poll::Ready(result) => result,
        std::task::Poll::Pending => {
            panic!("Dfir::run_tick_sync: tick yielded asynchronously.")
        }
    }
}

/// Wraps an `AsyncFnMut(&mut Context<M, Io>) -> bool` closure as a [`TickClosureBoth`].
///
/// [`TickClosureSync::call_tick_sync`] polls the closure's future once on the stack and panics if
/// it yields; see [`TickClosureSyncFn`] for closures which are synchronous to begin with.
///
/// A blanket `impl<M, F: AsyncFnMut(&mut Context<M>)> TickClosureAsync for F` is not allowed
/// since `M` (and `Io`) would only be constrained via the `AsyncFnMut` bound (E0207), so the
/// generated code wraps the tick closure in this newtype which carries them explicitly.
#[doc(hidden)]
pub struct TickClosureAsyncFn<M, F, Io = ()> {
    func: F,
    _metrics: PhantomData<fn() -> (M, Io)>,
}

impl<M, F, Io> TickClosureAsyncFn<M, F, Io>
where
    M: MetricsState,
    F: for<'a> AsyncFnMut(&'a mut Context<M, Io>) -> bool,
{
    /// Wrap the given async tick closure.
    pub fn new(func: F) -> Self {
        Self {
            func,
            _metrics: PhantomData,
        }
    }
}

impl<M, F, Io> TickClosure for TickClosureAsyncFn<M, F, Io>
where
    M: MetricsState,
    F: for<'a> AsyncFnMut(&'a mut Context<M, Io>) -> bool,
{
    type Metrics = M;
    type Io = Io;
}

impl<M, F, Io> TickClosureAsync for TickClosureAsyncFn<M, F, Io>
where
    M: MetricsState,
    F: for<'a> AsyncFnMut(&'a mut Context<M, Io>) -> bool,
{
    fn call_tick<'a>(&'a mut self, ctx: &'a mut Context<M, Io>) -> impl Future<Output = bool> + 'a {
        (self.func)(ctx)
    }
}

impl<M, F, Io> TickClosureSync for TickClosureAsyncFn<M, F, Io>
where
    M: MetricsState,
    F: for<'a> AsyncFnMut(&'a mut Context<M, Io>) -> bool,
{
    fn call_tick_sync(&mut self, ctx: &mut Context<M, Io>) -> bool {
        poll_tick_sync((self.func)(ctx))
    }
}

/// Wraps a plain `FnMut(&mut Context<M, Io>) -> bool` closure as a [`TickClosureBoth`].
///
/// The synchronous counterpart of [`TickClosureAsyncFn`], for dataflows whose ticks never need to
/// suspend: [`TickClosureSync::call_tick_sync`] is a direct call, with no future and no state
/// machine, and [`TickClosureAsync::call_tick`] just wraps the result in
/// [`std::future::ready`], so the closure still runs on the async runners.
///
/// Like [`TickClosureAsyncFn`], this newtype exists to carry `M` and `Io` explicitly, since a
/// blanket impl over `F: FnMut(&mut Context<M>)` could not constrain `M` (E0207).
#[doc(hidden)]
pub struct TickClosureSyncFn<M, F, Io = ()> {
    func: F,
    _metrics: PhantomData<fn() -> (M, Io)>,
}

impl<M, F, Io> TickClosureSyncFn<M, F, Io>
where
    M: MetricsState,
    F: FnMut(&mut Context<M, Io>) -> bool,
{
    /// Wrap the given synchronous tick closure.
    pub fn new(func: F) -> Self {
        Self {
            func,
            _metrics: PhantomData,
        }
    }
}

impl<M, F, Io> TickClosure for TickClosureSyncFn<M, F, Io>
where
    M: MetricsState,
    F: FnMut(&mut Context<M, Io>) -> bool,
{
    type Metrics = M;
    type Io = Io;
}

impl<M, F, Io> TickClosureSync for TickClosureSyncFn<M, F, Io>
where
    M: MetricsState,
    F: FnMut(&mut Context<M, Io>) -> bool,
{
    fn call_tick_sync(&mut self, ctx: &mut Context<M, Io>) -> bool {
        (self.func)(ctx)
    }
}

impl<M, F, Io> TickClosureAsync for TickClosureSyncFn<M, F, Io>
where
    M: MetricsState,
    F: FnMut(&mut Context<M, Io>) -> bool,
{
    // Lazy (runs on first poll, not on construction) like any other future, so wrappers that
    // instrument or guard polling (e.g. the sim's panic guard) see the tick's work.
    async fn call_tick(&mut self, ctx: &mut Context<M, Io>) -> bool {
        (self.func)(ctx)
    }
}

/// No-op `TickClosureBoth`. Used by `dfir_syntax!` as a stand-in when codegen fails, so its
/// `Metrics` matches the macro's default (metrics tracking enabled).
#[doc(hidden)]
pub struct NullTickClosure;

impl TickClosure for NullTickClosure {
    type Metrics = DfirMetrics;
    type Io = ();
}

impl TickClosureAsync for NullTickClosure {
    fn call_tick<'a>(
        &'a mut self,
        _ctx: &'a mut Context<DfirMetrics>,
    ) -> impl Future<Output = bool> + 'a {
        std::future::ready(false)
    }
}

impl TickClosureSync for NullTickClosure {
    fn call_tick_sync(&mut self, _ctx: &mut Context<DfirMetrics>) -> bool {
        false
    }
}

// --- Type erasure ---
//
// Each erased wrapper boxes a private object-safe trait whose vtable carries exactly the entry
// points that wrapper supports. [`TickClosureAsync::call_tick`] returns `impl Future` (not
// object-safe), so the async vtable entry returns `Pin<Box<dyn Future + '_>>` instead: the future
// borrows the trait object which owns the closure, and has nowhere else to live across `.await`
// points. The sync vtable entry needs no allocation: the concrete side pins and polls the future
// on its own stack.

/// Type-erased [`TickClosureSync`] (only). Created via [`Dfir::into_erased_sync`].
///
/// Its vtable carries only `call_tick_sync`, so erasing a graph this way never instantiates the
/// boxed-future async path, and running it allocates nothing per tick.
#[doc(hidden)]
pub struct TickClosureErasedSync<M: MetricsState = DfirMetrics, Io = ()>(
    Box<dyn TickClosureErasedSyncInner<M, Io>>,
);

trait TickClosureErasedSyncInner<M: MetricsState, Io> {
    fn call_tick_sync(&mut self, ctx: &mut Context<M, Io>) -> bool;
}

impl<Tick: TickClosureSync> TickClosureErasedSyncInner<Tick::Metrics, Tick::Io> for Tick {
    fn call_tick_sync(&mut self, ctx: &mut Context<Tick::Metrics, Tick::Io>) -> bool {
        TickClosureSync::call_tick_sync(self, ctx)
    }
}

impl<M: MetricsState, Io> TickClosure for TickClosureErasedSync<M, Io> {
    type Metrics = M;
    type Io = Io;
}

impl<M: MetricsState, Io> TickClosureSync for TickClosureErasedSync<M, Io> {
    fn call_tick_sync(&mut self, ctx: &mut Context<M, Io>) -> bool {
        self.0.call_tick_sync(ctx)
    }
}

/// Type-erased [`TickClosureAsync`] (only). Created via [`Dfir::into_erased_async`].
///
/// Its vtable carries only `call_tick`, which boxes the tick's future (one allocation per tick).
#[doc(hidden)]
pub struct TickClosureErasedAsync<M: MetricsState = DfirMetrics, Io = ()>(
    Box<dyn TickClosureErasedAsyncInner<M, Io>>,
);

trait TickClosureErasedAsyncInner<M: MetricsState, Io> {
    fn call_tick<'a>(
        &'a mut self,
        ctx: &'a mut Context<M, Io>,
    ) -> Pin<Box<dyn Future<Output = bool> + 'a>>;
}

impl<Tick: TickClosureAsync> TickClosureErasedAsyncInner<Tick::Metrics, Tick::Io> for Tick {
    fn call_tick<'a>(
        &'a mut self,
        ctx: &'a mut Context<Tick::Metrics, Tick::Io>,
    ) -> Pin<Box<dyn Future<Output = bool> + 'a>> {
        Box::pin(TickClosureAsync::call_tick(self, ctx))
    }
}

impl<M: MetricsState, Io> TickClosure for TickClosureErasedAsync<M, Io> {
    type Metrics = M;
    type Io = Io;
}

impl<M: MetricsState, Io> TickClosureAsync for TickClosureErasedAsync<M, Io> {
    fn call_tick<'a>(&'a mut self, ctx: &'a mut Context<M, Io>) -> impl Future<Output = bool> + 'a {
        self.0.call_tick(ctx)
    }
}

/// Type-erased [`TickClosureBoth`] (both sync and async). Created via [`Dfir::into_erased`].
///
/// Its vtable carries both `call_tick_sync` (allocation-free) and `call_tick` (boxes the future).
/// Prefer [`TickClosureErasedSync`] or [`TickClosureErasedAsync`] when only one kind of runner is
/// used, so the other path is not instantiated.
#[doc(hidden)]
pub struct TickClosureErased<M: MetricsState = DfirMetrics, Io = ()>(
    Box<dyn TickClosureErasedInner<M, Io>>,
);

trait TickClosureErasedInner<M: MetricsState, Io>:
    TickClosureErasedSyncInner<M, Io> + TickClosureErasedAsyncInner<M, Io>
{
}

impl<Tick: TickClosureBoth> TickClosureErasedInner<Tick::Metrics, Tick::Io> for Tick {}

impl<M: MetricsState, Io> TickClosure for TickClosureErased<M, Io> {
    type Metrics = M;
    type Io = Io;
}

impl<M: MetricsState, Io> TickClosureSync for TickClosureErased<M, Io> {
    fn call_tick_sync(&mut self, ctx: &mut Context<M, Io>) -> bool {
        TickClosureErasedSyncInner::call_tick_sync(&mut *self.0, ctx)
    }
}

impl<M: MetricsState, Io> TickClosureAsync for TickClosureErased<M, Io> {
    fn call_tick<'a>(&'a mut self, ctx: &'a mut Context<M, Io>) -> impl Future<Output = bool> + 'a {
        TickClosureErasedAsyncInner::call_tick(&mut *self.0, ctx)
    }
}

/// A type-erased [`Dfir`] that supports only the sync runners ([`Dfir::run_tick_sync`],
/// [`Dfir::run_available_sync`]). Created via [`Dfir::into_erased_sync`].
///
/// This is the type to store a generated graph as when driving it synchronously, e.g. from an
/// embedding application's own event loop: it is nameable, allocation-free per tick, and its
/// vtable carries nothing for the async path.
///
/// `M` is the [`MetricsState`] of the erased dataflow: `DfirMetrics` (the default) if metrics
/// are tracked, or `()` if not. `Io` is its I/O struct (`()`, the default, for none).
pub type DfirErasedSync<M = DfirMetrics, Io = ()> = Dfir<TickClosureErasedSync<M, Io>>;

/// A type-erased [`Dfir`] that supports only the async runners ([`Dfir::run_tick`],
/// [`Dfir::run_available`], [`Dfir::run`]). Created via [`Dfir::into_erased_async`].
///
/// `M` is the [`MetricsState`] of the erased dataflow: `DfirMetrics` (the default) if metrics
/// are tracked, or `()` if not. `Io` is its I/O struct (`()`, the default, for none).
pub type DfirErasedAsync<M = DfirMetrics, Io = ()> = Dfir<TickClosureErasedAsync<M, Io>>;

/// A type-erased [`Dfir`] that supports both the sync and the async runners. Created via
/// [`Dfir::into_erased`]. Prefer [`DfirErasedSync`] or [`DfirErasedAsync`] when only one is
/// needed.
///
/// `M` is the [`MetricsState`] of the erased dataflow: `DfirMetrics` (the default) if metrics
/// are tracked, or `()` if not. `Io` is its I/O struct (`()`, the default, for none).
pub type DfirErased<M = DfirMetrics, Io = ()> = Dfir<TickClosureErased<M, Io>>;

impl<Tick: TickClosure> Dfir<Tick> {
    /// Create a new `Dfir` from a tick closure, inline context,
    /// and meta graph / diagnostics JSON strings.
    #[doc(hidden)]
    pub fn new(
        tick_closure: Tick,
        context: Context<Tick::Metrics, Tick::Io>,
        meta_graph_json: Option<&str>,
        diagnostics_json: Option<&str>,
    ) -> Self {
        #[cfg(not(feature = "meta"))]
        let _ = (meta_graph_json, diagnostics_json);
        Self {
            tick_closure,
            wake_state: context.core.wake_state.clone(),
            context,
            #[cfg(feature = "meta")]
            meta_graph_json: meta_graph_json.map(str::to_owned),
            #[cfg(feature = "meta")]
            diagnostics: diagnostics_json.map(|json| {
                serde_json::from_str(json).expect("Failed to deserialize diagnostics.")
            }),
        }
    }

    /// Returns the meta graph, if set.
    ///
    /// The graph is deserialized from its JSON representation on each call, so callers which need
    /// it multiple times should store the result.
    #[cfg(feature = "meta")]
    #[cfg_attr(docsrs, doc(cfg(feature = "meta")))]
    pub fn meta_graph(&self) -> Option<DfirGraph> {
        self.meta_graph_json.as_deref().map(|json| {
            let mut meta_graph: DfirGraph =
                serde_json::from_str(json).expect("Failed to deserialize graph.");
            let mut op_inst_diagnostics = Diagnostics::new();
            meta_graph.insert_node_op_insts_all(&mut op_inst_diagnostics);
            assert!(
                op_inst_diagnostics.is_empty(),
                "Expected no diagnostics, got: {:#?}",
                op_inst_diagnostics
            );
            meta_graph
        })
    }

    /// Returns any diagnostics generated by the surface syntax macro.
    #[cfg(feature = "meta")]
    #[cfg_attr(docsrs, doc(cfg(feature = "meta")))]
    pub fn diagnostics(&self) -> Option<&[Diagnostic<SerdeSpan>]> {
        self.diagnostics.as_deref()
    }

    /// Gets the current tick (local time) count.
    pub fn current_tick(&self) -> TickInstant {
        self.context.current_tick()
    }

    /// The I/O struct through which the host exchanges data with the dataflow (see [`Context`]).
    pub fn io(&self) -> &Tick::Io {
        self.context.io()
    }

    /// The I/O struct, mutably: between ticks, the host fills its inputs and drains its outputs
    /// through it.
    ///
    /// Touching the I/O does **not** wake or schedule the dataflow: after filling inputs, the host
    /// runs the ticks that process them itself, via [`Self::run_tick_sync`] /
    /// [`Self::run_available_sync`] (or their async counterparts).
    pub fn io_mut(&mut self) -> &mut Tick::Io {
        self.context.io_mut()
    }
}

/// Metrics accessors, only available when metrics tracking is enabled (`Tick::Metrics = DfirMetrics`).
impl<Tick: TickClosure<Metrics = DfirMetrics>> Dfir<Tick> {
    /// Returns a reference-counted handle to the continually-updated runtime metrics for this DFIR instance.
    ///
    /// Only available when metrics tracking is enabled, see [`MetricsState`].
    pub fn metrics(&self) -> Arc<DfirMetrics> {
        Arc::clone(self.context.metrics())
    }

    /// Returns a [`DfirMetricsIntervals`] handle where each call to
    /// [`DfirMetricsIntervals::take_interval`] ends the current interval and returns its metrics.
    ///
    /// The first call to `take_interval` returns metrics since this DFIR instance was created. Each subsequent call to
    /// `take_interval` returns metrics since the previous call.
    ///
    /// Cloning the handle "forks" it from the original, as afterwards each interval may return different metrics
    /// depending on when exactly `take_interval` is called.
    ///
    /// Only available when metrics tracking is enabled, see [`MetricsState`].
    pub fn metrics_intervals(&self) -> DfirMetricsIntervals {
        DfirMetricsIntervals {
            curr: self.metrics(),
            prev: None,
        }
    }
}

impl<Tick: TickClosure> Dfir<Tick> {
    /// Spawns all tasks buffered via [`ContextCore::request_task`] onto the current tokio runtime.
    ///
    /// This drains the buffer, so subsequent calls are no-ops until new tasks are requested.
    ///
    /// # Panics
    ///
    /// Panics if there are buffered tasks and this is called outside of a tokio runtime.
    #[cfg(feature = "tokio")]
    fn spawn_tasks(&mut self) {
        for task in self.context.core.tasks_to_spawn.drain(..) {
            tokio::spawn(task);
        }
    }

    /// Bookkeeping before the tick closure runs. Returns whether external data had arrived.
    fn begin_tick(&mut self) -> bool {
        #[cfg(feature = "tokio")]
        self.spawn_tasks();
        self.wake_state
            .can_start_tick
            .swap(false, Ordering::Relaxed)
    }

    /// Bookkeeping after the tick closure ran. Returns whether work was done.
    fn end_tick(&self, had_external: bool, tick_had_work: bool) -> bool {
        had_external || tick_had_work || self.wake_state.can_start_tick.load(Ordering::Relaxed)
    }

    /// Replaces the tick closure with `f(tick_closure)`, keeping the rest of the dataflow (its
    /// context, wake state and meta graph). Lets a runner wrap every tick, e.g. to catch panics
    /// raised by the dataflow at the boundary of the code that compiled it.
    #[doc(hidden)]
    pub fn map_tick_closure<Tick2: TickClosure<Metrics = Tick::Metrics, Io = Tick::Io>>(
        self,
        f: impl FnOnce(Tick) -> Tick2,
    ) -> Dfir<Tick2> {
        Dfir {
            tick_closure: f(self.tick_closure),
            wake_state: self.wake_state,
            context: self.context,
            #[cfg(feature = "meta")]
            meta_graph_json: self.meta_graph_json,
            #[cfg(feature = "meta")]
            diagnostics: self.diagnostics,
        }
    }
}

/// The async runners. Available when the tick closure is [`TickClosureAsync`].
impl<Tick: TickClosureAsync> Dfir<Tick> {
    /// Run a single tick. Returns `true` if any subgraph received input data.
    ///
    /// Checks both handoff buffers (via `work_done` flag set in generated recv port code)
    /// and external events (via `can_start_tick` set by `waker`/`schedule_subgraph`).
    pub async fn run_tick(&mut self) -> bool {
        let had_external = self.begin_tick();
        let tick_had_work = self.tick_closure.call_tick(&mut self.context).await;
        self.end_tick(had_external, tick_had_work)
    }

    /// Run ticks as long as work is available, then return.
    #[cfg(feature = "tokio")]
    pub async fn run_available(&mut self) {
        // Always run at least one tick.
        self.wake_state
            .can_start_tick
            .store(false, Ordering::Relaxed);
        loop {
            self.run_tick().await;
            let can_start_tick = self
                .wake_state
                .can_start_tick
                .swap(false, Ordering::Relaxed);
            if !can_start_tick {
                break;
            }
            // Yield between each tick to receive more events.
            tokio::task::yield_now().await;
        }
    }

    /// Run forever, processing ticks when work is available and yielding when idle.
    #[cfg(feature = "tokio")]
    pub async fn run(&mut self) -> crate::Never {
        loop {
            self.run_available().await;
            // Wait for an external event to wake us.
            std::future::poll_fn(|cx| {
                // Register waker first to avoid race: if an event fires between
                // the check and the register, the waker is already in place.
                self.wake_state.task_waker.register(cx.waker());
                if self.wake_state.can_start_tick.load(Ordering::Relaxed) {
                    std::task::Poll::Ready(())
                } else {
                    std::task::Poll::Pending
                }
            })
            .await;
        }
    }
}

/// The sync runners. Available when the tick closure is [`TickClosureSync`].
impl<Tick: TickClosureSync> Dfir<Tick> {
    /// Run a single tick synchronously. Panics if the tick yields (async suspension).
    /// Returns `true` if work was done (see [`Self::run_tick`]).
    ///
    /// Goes through [`TickClosureSync::call_tick_sync`], which stays allocation-free even for the
    /// type-erased [`DfirErasedSync`] / [`DfirErased`].
    pub fn run_tick_sync(&mut self) -> bool {
        let had_external = self.begin_tick();
        let tick_had_work = self.tick_closure.call_tick_sync(&mut self.context);
        self.end_tick(had_external, tick_had_work)
    }

    /// [`Self::run_available`] but panics if any tick yields asynchronously.
    pub fn run_available_sync(&mut self) {
        self.wake_state
            .can_start_tick
            .store(false, Ordering::Relaxed);
        loop {
            self.run_tick_sync();
            let can_start_tick = self
                .wake_state
                .can_start_tick
                .swap(false, Ordering::Relaxed);
            if !can_start_tick {
                break;
            }
        }
    }
}

/// Type erasure. Each option keeps the [`MetricsState`] typestate and gives the graph a nameable
/// type, so it can be stored in a struct field or a heterogeneous collection. They differ in which
/// runners the result supports and, accordingly, in what its vtable carries; see
/// [`TickClosure`].
impl<Tick: TickClosure + 'static> Dfir<Tick> {
    /// Type-erase for the sync runners only: the result is [`DfirErasedSync`].
    ///
    /// Allocation-free per tick. Use this to store a graph that is driven synchronously, e.g.
    /// from an embedding application's own event loop.
    pub fn into_erased_sync(self) -> DfirErasedSync<Tick::Metrics, Tick::Io>
    where
        Tick: TickClosureSync,
    {
        self.map_tick_closure(|tick| TickClosureErasedSync(Box::new(tick)))
    }

    /// Type-erase for the async runners only: the result is [`DfirErasedAsync`].
    ///
    /// Boxes the tick's future, one allocation per tick. Use this for graphs driven by
    /// [`Dfir::run_tick`] / [`Dfir::run_available`] / [`Dfir::run`], e.g. the sim runtime.
    pub fn into_erased_async(self) -> DfirErasedAsync<Tick::Metrics, Tick::Io>
    where
        Tick: TickClosureAsync,
    {
        self.map_tick_closure(|tick| TickClosureErasedAsync(Box::new(tick)))
    }

    /// Type-erase keeping both the sync and the async runners: the result is [`DfirErased`].
    ///
    /// Prefer [`Self::into_erased_sync`] or [`Self::into_erased_async`] when only one kind of
    /// runner is used, so the other path is not instantiated.
    pub fn into_erased(self) -> DfirErased<Tick::Metrics, Tick::Io>
    where
        Tick: TickClosureBoth,
    {
        self.map_tick_closure(|tick| TickClosureErased(Box::new(tick)))
    }
}

#[cfg(test)]
mod tests {
    use std::future::ready;

    use static_assertions::assert_impl_all;

    use super::{
        Context, Dfir, NullTickClosure, TickClosure, TickClosureAsync, TickClosureSync,
        TickClosureSyncFn,
    };
    use crate::scheduled::metrics::{
        AtomicCount, AtomicDuration, DfirMetrics, DfirMetricsIntervals,
    };

    struct SendTick;

    impl TickClosure for SendTick {
        type Metrics = ();
        type Io = ();
    }

    impl TickClosureAsync for SendTick {
        fn call_tick<'a>(
            &'a mut self,
            _ctx: &'a mut Context<()>,
        ) -> impl Future<Output = bool> + 'a {
            ready(false)
        }
    }

    impl TickClosureSync for SendTick {
        fn call_tick_sync(&mut self, _ctx: &mut Context<()>) -> bool {
            false
        }
    }

    // Without metrics tracking.
    assert_impl_all!(Context<()>: Send);
    assert_impl_all!(Dfir<SendTick>: Send);

    // With metrics tracking (`NullTickClosure` has `Metrics = DfirMetrics`).
    assert_impl_all!(AtomicCount: Send, Sync);
    assert_impl_all!(AtomicDuration: Send, Sync);
    assert_impl_all!(DfirMetrics: Send, Sync);
    assert_impl_all!(DfirMetricsIntervals: Send);
    assert_impl_all!(Context<DfirMetrics>: Send);
    assert_impl_all!(Dfir<NullTickClosure>: Send);

    // A sync closure is `Send` iff its captures are.
    assert_impl_all!(Dfir<TickClosureSyncFn<(), fn(&mut Context<()>) -> bool>>: Send);

    /// A `Dfir` over a plain `FnMut` tick, counting its calls so each runner can be checked.
    fn counting_sync_dfir() -> Dfir<TickClosureSyncFn<(), impl FnMut(&mut Context<()>) -> bool>> {
        let mut calls = 0usize;
        Dfir::new(
            TickClosureSyncFn::new(move |ctx: &mut Context<()>| {
                calls += 1;
                // Request one more tick on the first two calls, then settle.
                if calls <= 2 {
                    ctx.schedule_subgraph(true);
                }
                true
            }),
            Context::new(),
            None,
            None,
        )
    }

    #[test]
    fn sync_fn_runs_on_sync_runners() {
        let mut df = counting_sync_dfir();
        assert!(df.run_tick_sync());
        df.run_available_sync();

        // And after each kind of erasure.
        let mut erased = counting_sync_dfir().into_erased_sync();
        erased.run_available_sync();
        let mut erased = counting_sync_dfir().into_erased();
        erased.run_available_sync();
    }

    #[cfg(feature = "tokio")]
    #[tokio::test]
    async fn sync_fn_runs_on_async_runners() {
        let mut df = counting_sync_dfir();
        assert!(df.run_tick().await);
        df.run_available().await;

        let mut erased = counting_sync_dfir().into_erased_async();
        erased.run_available().await;
        let mut erased = counting_sync_dfir().into_erased();
        erased.run_available().await;
    }

    /// The I/O struct of [`io_dfir`]'s context.
    #[derive(Default)]
    struct TestIo {
        input: Vec<u32>,
        output: Vec<u32>,
    }

    /// A `Dfir` whose context owns a [`TestIo`]. Each tick moves (doubled) inputs to the output,
    /// borrowing the core and the I/O fields at once, as generated tick closures do.
    fn io_dfir() -> Dfir<impl TickClosureSync<Metrics = (), Io = TestIo>> {
        Dfir::new(
            TickClosureSyncFn::new(|df: &mut Context<(), TestIo>| {
                let (df, io) = df.__split_io();
                let TestIo { input, output } = io;
                let context = &*df;
                let _ = context.current_tick();
                output.extend(input.drain(..).map(|x| x * 2));
                df.__end_tick();
                true
            }),
            Context::new().with_io(TestIo::default()),
            None,
            None,
        )
    }

    #[test]
    fn io_is_exchanged_between_ticks() {
        let mut df = io_dfir();
        df.io_mut().input.extend([1, 2]);
        df.run_tick_sync();
        assert!(df.io().input.is_empty());
        assert_eq!(std::mem::take(&mut df.io_mut().output), [2, 4]);

        // Filling the I/O does not schedule a tick; the host runs it.
        df.io_mut().input.push(3);
        assert_eq!(df.io().output, [] as [u32; 0]);
        df.run_tick_sync();
        assert_eq!(df.io().output, [6]);

        // Erasing keeps the I/O type.
        let mut erased: super::DfirErasedSync<(), TestIo> = io_dfir().into_erased_sync();
        erased.io_mut().input.push(5);
        erased.run_available_sync();
        assert_eq!(erased.io().output, [10]);
    }

    /// The async adapter of a sync closure must do its work in `poll`, not when the future is
    /// created, so wrappers that guard or instrument polling observe it.
    #[test]
    fn sync_fn_call_tick_is_lazy() {
        let calls = std::cell::Cell::new(0usize);
        let mut tick = TickClosureSyncFn::new(|_ctx: &mut Context<()>| {
            calls.set(calls.get() + 1);
            true
        });
        let mut ctx = Context::new();

        drop(tick.call_tick(&mut ctx));
        assert_eq!(
            0,
            calls.get(),
            "constructing the future must not run the tick"
        );

        let waker = std::task::Waker::noop();
        let mut cx = std::task::Context::from_waker(waker);
        let fut = std::pin::pin!(tick.call_tick(&mut ctx));
        assert_eq!(std::task::Poll::Ready(true), fut.poll(&mut cx));
        assert_eq!(1, calls.get());
    }
}
