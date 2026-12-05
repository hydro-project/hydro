//! Push-based stream combinators for dataflow pipelines.
//!
//! This module provides push-based operators that mirror the pull-based operators
//! in the parent module, but work in the opposite direction: items are pushed into
//! a pipeline rather than pulled from it.
use core::borrow::BorrowMut;
use core::pin::Pin;
use core::task::Waker;

use crate::{Context, Toggle};

mod accumulate;
mod fanout;
mod filter;
mod filter_map;
mod filter_map_async;
mod flat_map;
mod flat_map_stream;
mod flatten;
mod flatten_stream;
#[cfg(feature = "std")]
#[cfg_attr(docsrs, doc(cfg(feature = "std")))]
mod fold_keyed;
mod for_each;
mod inspect;
mod map;
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
mod persist;
#[cfg(feature = "std")]
#[cfg_attr(docsrs, doc(cfg(feature = "std")))]
mod reduce_keyed;
mod resolve_futures;
mod sink;
mod sink_compat;
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
mod sort;
#[cfg(feature = "lattices")]
#[cfg_attr(docsrs, doc(cfg(feature = "lattices")))]
mod state_push;
mod unzip;
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
mod vec_push;

#[cfg(test)]
pub(crate) mod test_utils;

#[cfg(feature = "variadics")]
#[cfg_attr(docsrs, doc(cfg(feature = "variadics")))]
pub mod demux_var;

pub use accumulate::Accumulate;
#[cfg(feature = "variadics")]
#[cfg_attr(docsrs, doc(cfg(feature = "variadics")))]
pub use demux_var::{DemuxVar, PushVariadic, demux_var};
pub use fanout::Fanout;
pub use filter::Filter;
pub use filter_map::FilterMap;
pub use filter_map_async::FilterMapAsync;
pub use flat_map::FlatMap;
pub use flat_map_stream::FlatMapStream;
pub use flatten::Flatten;
pub use flatten_stream::FlattenStream;
#[cfg(feature = "std")]
#[cfg_attr(docsrs, doc(cfg(feature = "std")))]
pub use fold_keyed::FoldKeyed;
pub use for_each::ForEach;
use futures_core::FusedStream;
pub use inspect::Inspect;
pub use map::Map;
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
pub use persist::Persist;
#[cfg(feature = "std")]
#[cfg_attr(docsrs, doc(cfg(feature = "std")))]
pub use reduce_keyed::ReduceKeyed;
pub use resolve_futures::ResolveFutures;
pub use sink::Sink;
pub use sink_compat::SinkCompat;
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
pub use sort::Sort;
#[cfg(feature = "lattices")]
#[cfg_attr(docsrs, doc(cfg(feature = "lattices")))]
pub use state_push::{StatePush, state_push};
pub use unzip::Unzip;
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
pub use vec_push::VecPush;

#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
#[doc(inline)]
pub use crate::accum::SortState;
#[doc(inline)]
pub use crate::accum::{AccumState, FoldState, ReduceState};

/// The result of pushing an item into a [`Push`].
///
/// `PushStep` represents the two possible outcomes when pushing into a pipeline:
/// - `Done`: The item was successfully consumed.
/// - `Pending(can_pend)`: The push could not accept the item yet (async backpressure).
///
/// The `CanPend` type parameter uses [`Toggle`] to statically encode whether pending
/// is possible. When `CanPend = No`, the `Pending` variant cannot be constructed,
/// and the push is guaranteed to always accept items immediately.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum PushStep<CanPend>
where
    CanPend: Toggle,
{
    /// The item was successfully consumed.
    Done,
    /// The push is not ready yet (only possible when `CanPend = Yes`).
    Pending(CanPend),
}

impl<CanPend> PushStep<CanPend>
where
    CanPend: Toggle,
{
    /// Creates a new `PushStep::Pending`, or panics if `CanPend = No`.
    pub fn pending() -> Self {
        PushStep::Pending(Toggle::create())
    }

    /// Returns `true` if the step is [`PushStep::Done`].
    pub const fn is_done(&self) -> bool {
        matches!(self, PushStep::Done)
    }

    /// Returns `true` if the step is [`PushStep::Pending`].
    pub const fn is_pending(&self) -> bool {
        matches!(self, PushStep::Pending(_))
    }

    /// Tries to convert the `CanPend` type parameter, returning `None` if the conversion is invalid.
    pub fn try_convert_into<NewPend>(self) -> Option<PushStep<NewPend>>
    where
        NewPend: Toggle,
    {
        Some(match self {
            PushStep::Done => PushStep::Done,
            PushStep::Pending(_) => PushStep::Pending(Toggle::try_create()?),
        })
    }

    /// Converts the `CanPend` type parameter, panicking if the conversion is invalid.
    pub fn convert_into<NewPend>(self) -> PushStep<NewPend>
    where
        NewPend: Toggle,
    {
        match self {
            PushStep::Done => PushStep::Done,
            PushStep::Pending(_) => PushStep::pending(),
        }
    }
}

/// The `Push` trait represents a push-based pipeline that items can be sent into.
///
/// This is the dual of [`crate::pull::Pull`]: where `Pull` allows you to request items from
/// a source, `Push` allows you to send items into a sink. Push operators form
/// chains where each operator transforms items and passes them downstream.
///
/// The protocol is:
/// 1. Call [`Push::poll_ready`] to check if the push can accept an item.
/// 2. If ready, call [`Push::start_send`] to send the item.
/// 3. Call [`Push::poll_finalize`] to signal end-of-epoch and drain deferred output.
pub trait Push<Item, Meta>
where
    Meta: Copy,
{
    /// The context type required to push into this pipeline.
    type Ctx<'ctx>: Context<'ctx>;

    /// Whether this push can return [`PushStep::Pending`].
    type CanPend: Toggle;

    /// Check if this push is ready to accept an item.
    fn poll_ready(self: Pin<&mut Self>, ctx: &mut Self::Ctx<'_>) -> PushStep<Self::CanPend>;

    /// Send an item into this push pipeline.
    ///
    /// Must only be called after [`Push::poll_ready`] returns [`PushStep::Done`].
    fn start_send(self: Pin<&mut Self>, item: Item, meta: Meta);

    /// Finalizes this push pipeline, signaling that no more items will be sent.
    ///
    /// Deferred operators (e.g. sort, fold, reduce) emit their accumulated output
    /// during this call. Buffering operators drain any remaining internal state
    /// downstream. This is a one-shot operation — the pipeline should not be
    /// reused after `poll_finalize` returns [`PushStep::Done`].
    fn poll_finalize(self: Pin<&mut Self>, ctx: &mut Self::Ctx<'_>) -> PushStep<Self::CanPend>;

    /// Informs this push how many items are about to be sent.
    ///
    /// The semantics match [`crate::pull::Pull::size_hint`] / [`Iterator::size_hint`]:
    /// the first element is a lower bound, the second is an optional upper bound.
    ///
    /// Combinators should propagate this downstream, adjusting bounds where
    /// appropriate (e.g. [`Filter`] sets the lower bound to 0).
    ///
    /// Under normal usage expect this to be called once before items are pushed. However
    /// this may be called multiple times or never at all. It is an error to call this multiple
    /// times with size hints that conflict--each size hint should match or narrow the estimated
    /// range (after accounting for already-sent items).
    fn size_hint(self: Pin<&mut Self>, hint: (usize, Option<usize>));
}

impl<P, Item, Meta> Push<Item, Meta> for &mut P
where
    P: Push<Item, Meta> + Unpin + ?Sized,
    Meta: Copy,
{
    type Ctx<'ctx> = P::Ctx<'ctx>;

    type CanPend = P::CanPend;

    fn poll_ready(mut self: Pin<&mut Self>, ctx: &mut Self::Ctx<'_>) -> PushStep<Self::CanPend> {
        Pin::new(&mut **self).poll_ready(ctx)
    }

    fn start_send(mut self: Pin<&mut Self>, item: Item, meta: Meta) {
        Pin::new(&mut **self).start_send(item, meta)
    }

    fn poll_finalize(mut self: Pin<&mut Self>, ctx: &mut Self::Ctx<'_>) -> PushStep<Self::CanPend> {
        Pin::new(&mut **self).poll_finalize(ctx)
    }

    fn size_hint(mut self: Pin<&mut Self>, hint: (usize, Option<usize>)) {
        Pin::new(&mut **self).size_hint(hint)
    }
}

/// Evaluates a [`PushStep`] expression and returns [`PushStep::Pending`] if it is pending.
/// Analogous to [`core::task::ready!`] but for [`PushStep`].
macro_rules! ready {
    ($e:expr $(,)?) => {
        match $e {
            PushStep::Done => (),
            PushStep::Pending(_) => return PushStep::pending(),
        }
    };
}
use ready;

/// Evaluates both [`PushStep`] expressions and returns [`PushStep::Pending`] if either is pending.
/// Both expressions are always evaluated so that both sides can do work and/or register wakers.
macro_rules! ready_both {
    ($a:expr, $b:expr $(,)?) => {{
        let a = $a;
        let b = $b;
        $crate::push::ready!(a);
        $crate::push::ready!(b);
    }};
}
use ready_both;

/// Creates a [`Fanout`] push that clones each item and sends to both downstream pushes.
pub const fn fanout<P0, P1>(push0: P0, push1: P1) -> Fanout<P0, P1> {
    Fanout::new(push0, push1)
}

/// Creates a [`Filter`] push that filters items based on a predicate.
pub const fn filter<Func, Item, Next>(func: Func, next: Next) -> Filter<Next, Func>
where
    Func: FnMut(&Item) -> bool,
{
    Filter::new(func, next)
}

/// Creates a [`FilterMap`] push that filters and maps items in one step.
pub const fn filter_map<Func, In, Out, Next>(func: Func, next: Next) -> FilterMap<Next, Func>
where
    Func: FnMut(In) -> Option<Out>,
{
    FilterMap::new(func, next)
}

/// Creates a [`FilterMapAsync`] push that applies an async filter-map function.
pub const fn filter_map_async<Func, In, Out, Fut, Next>(
    func: Func,
    next: Next,
) -> FilterMapAsync<Next, Func, Fut, Out, ()>
where
    Func: FnMut(In) -> Fut,
    Fut: Future<Output = Option<Out>>,
{
    FilterMapAsync::new(func, next)
}

/// Creates a [`FlatMap`] push that maps each item to an iterator and flattens the results.
pub const fn flat_map<Func, In, IntoIter, Meta, Next>(
    func: Func,
    next: Next,
) -> FlatMap<Next, Func, IntoIter, Meta>
where
    Func: FnMut(In) -> IntoIter,
    IntoIter: IntoIterator,
    Meta: Copy,
    Next: Push<IntoIter::Item, Meta>,
{
    FlatMap::new(func, next)
}

/// Creates a [`FlatMapStream`] push that maps each item to a stream and flattens the results.
pub const fn flat_map_stream<Func, In, St, Meta, Next>(
    func: Func,
    next: Next,
) -> FlatMapStream<Next, Func, St, Meta>
where
    Func: FnMut(In) -> St,
    St: futures_core::Stream,
    Meta: Copy,
    Next: Push<St::Item, Meta>,
{
    FlatMapStream::new(func, next)
}

/// Creates a [`Flatten`] push that flattens items that are iterators.
pub const fn flatten<IntoIter, Meta, Next>(next: Next) -> Flatten<Next, IntoIter, Meta>
where
    IntoIter: IntoIterator,
    Meta: Copy,
    Next: Push<IntoIter::Item, Meta>,
{
    Flatten::new(next)
}

/// Creates a [`FlattenStream`] push that flattens items that are streams.
pub const fn flatten_stream<St, Meta, Next>(next: Next) -> FlattenStream<Next, St, Meta>
where
    St: futures_core::Stream,
    Meta: Copy,
    Next: Push<St::Item, Meta>,
{
    FlattenStream::new(next)
}

/// Creates a fold push that accumulates all items via a fold function, then emits
/// the accumulated value downstream on finalize.
pub const fn fold<AccRef, CombFn, Acc, Item, Next>(
    acc_ref: AccRef,
    comb_fn: CombFn,
    next: Next,
) -> Accumulate<FoldState<AccRef, CombFn, Acc, Item>, Next>
where
    AccRef: BorrowMut<Acc>,
    CombFn: FnMut(&mut Acc, Item),
    Next: Push<AccRef, ()>,
{
    Accumulate::new(FoldState::new(acc_ref, comb_fn), next)
}

/// Creates a reduce push (owned mode) that reduces all items into a single value,
/// then emits it downstream on finalize. If `acc` is `None` and no items were
/// received, nothing is emitted. If `acc` is `Some(initial)`, the initial value
/// is used as the starting accumulator and will be emitted even if no items arrive.
pub const fn reduce<ReduceFn, Next, Item>(
    acc: Option<Item>,
    reduce_fn: ReduceFn,
    next: Next,
) -> Accumulate<ReduceState<Option<Item>, ReduceFn, Item>, Next>
where
    ReduceFn: FnMut(&mut Item, Item),
    Next: Push<Item, ()>,
{
    Accumulate::new(ReduceState::new(acc, reduce_fn), next)
}

/// Creates a reduce push (borrowed/persistent mode) that reduces all items into
/// externally-owned state. Emits `&mut Item` downstream on finalize (or nothing
/// if no items were received). The value persists across ticks.
pub const fn reduce_ref<'a, ReduceFn, Next, Item>(
    acc: &'a mut Option<Item>,
    reduce_fn: ReduceFn,
    next: Next,
) -> Accumulate<ReduceState<&'a mut Option<Item>, ReduceFn, Item>, Next>
where
    ReduceFn: FnMut(&mut Item, Item),
    Next: Push<&'a mut Item, ()>,
{
    Accumulate::new(ReduceState::new(acc, reduce_fn), next)
}

/// Creates an [`Accumulate`] push combinator with the given [`AccumState`].
///
/// This is the unified accumulator constructor. Use specific state types
/// ([`FoldState`], [`ReduceState`], [`SortState`], etc.) to get different behaviors.
pub const fn accumulate<State, Next>(state: State, next: Next) -> Accumulate<State, Next>
where
    State: AccumState,
    Next: Push<State::Output, ()>,
{
    Accumulate::new(state, next)
}

/// Creates a [`Sort`] push that collects all items, sorts them, then emits them
/// downstream in sorted order on finalize.
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
pub const fn sort<Item, Next>(next: Next) -> Sort<Item, Next>
where
    Item: Ord,
    Next: Push<Item, ()>,
{
    Sort::new(next)
}

/// Creates a [`ForEach`] terminal push that consumes each item with a function.
pub const fn for_each<Func, Item>(func: Func) -> ForEach<Func>
where
    Func: FnMut(Item),
{
    ForEach::new(func)
}

/// Creates an [`Inspect`] push that inspects each item without modifying it.
pub const fn inspect<Func, Item, Next>(func: Func, next: Next) -> Inspect<Next, Func>
where
    Func: FnMut(&Item),
{
    Inspect::new(func, next)
}

/// Creates a [`Map`] push that applies a function to each item.
pub const fn map<Func, In, Out, Next>(func: Func, next: Next) -> Map<Next, Func>
where
    Func: FnMut(In) -> Out,
{
    Map::new(func, next)
}

/// Creates a [`Persist`] using an external `Vec` state for buffering items.
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
pub fn persist_state<Item, Next>(
    buf: &mut alloc::vec::Vec<Item>,
    replay: bool,
    next: Next,
) -> Persist<Next, &mut alloc::vec::Vec<Item>>
where
    Item: Clone,
    Next: Push<Item, ()>,
{
    Persist::new(buf, replay, next)
}

/// Creates a [`ResolveFutures`] push that resolves futures and sends their outputs.
///
/// The futures queue is supplied as external state.
///
/// `Queue` is generally expected to be either `futures_util::stream::FuturesUnordered`
/// or `futures_util::stream::FuturesOrdered`.
pub const fn resolve_futures_state<'q, 'w, Queue, Fut, Next>(
    queue: &'q mut Queue,
    subgraph_waker: Option<&'w Waker>,
    next: Next,
) -> ResolveFutures<'w, Next, &'q mut Queue, Queue>
where
    Queue: Default + Extend<Fut> + FusedStream<Item = Fut::Output> + Unpin,
    Fut: Future,
    Next: Push<Fut::Output, ()>,
{
    ResolveFutures::new(queue, subgraph_waker, next)
}

/// Creates a [`Sink`] push that wraps a [`futures_sink::Sink`].
pub const fn sink<Si, Item>(si: Si) -> Sink<Si>
where
    Si: futures_sink::Sink<Item>,
{
    Sink::new(si)
}

/// Creates a [`SinkCompat`] adapter that wraps a [`Push`] and implements [`futures_sink::Sink`].
pub const fn sink_compat<Psh, Item>(push: Psh) -> SinkCompat<Psh>
where
    Psh: Push<Item, ()>,
{
    SinkCompat::new(push)
}

/// Creates an [`Unzip`] push that splits tuple items into two separate pushes.
pub const fn unzip<P0, P1>(push0: P0, push1: P1) -> Unzip<P0, P1> {
    Unzip::new(push0, push1)
}

/// Creates a [`VecPush`] that pushes items into the given `Vec`.
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
pub const fn vec_push<Item>(
    buf: &mut alloc::vec::Vec<Item>,
) -> VecPush<&mut alloc::vec::Vec<Item>> {
    VecPush::new(buf)
}
