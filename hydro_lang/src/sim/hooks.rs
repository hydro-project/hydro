//! Test-side API for **simulator hooks**: scripting the decisions of unsafe operators.
//!
//! A hook handle (see [`crate::sim_hooks`]) is created from the
//! [`FlowBuilder`](crate::compile::builder::FlowBuilder) via
//! [`FlowBuilder::sim_hook`](crate::compile::builder::FlowBuilder::sim_hook) and attached
//! to one specific unsafe operator with `nondet!(/** reason */ hook = handle)`. Inside a
//! simulation test body (under [`SimFlow::deterministic`](crate::sim::flow::SimFlow::deterministic),
//! [`fuzz`](crate::sim::flow::SimFlow::fuzz), or
//! [`exhaustive`](crate::sim::flow::SimFlow::exhaustive)), the handle scripts the
//! operator's decisions.
//!
//! # The script is a schedule
//!
//! Decision calls are `async`, and the sequence of calls in the test body is a
//! **schedule**, read in program order:
//!
//! - Consecutive decisions that target *different hooks of the same tick* form a
//!   **group**: one execution of that tick will consume all of them together.
//! - A decision that targets a different tick — or the *next execution* of the same tick
//!   (scripting a hook that already has a decision in the current group) — starts a new
//!   group. The `.await` on the first decision of a new group suspends the test until the
//!   previous group's tick execution has actually happened, so the test body advances in
//!   lockstep with the execution it describes. Decisions whose turn has already come
//!   return immediately without suspending.
//! - Output awaits are group barriers: an output await completes only after every
//!   decision scripted so far has been consumed.
//!
//! A decision may be scripted before its data exists (`release(3)` immediately after
//! `send_many([1, 2, 3])`): the tick simply fires at the first moment the decision can be
//! honored in full. A decision that can *never* be honored is reported when the
//! simulation runs out of other work, attributed to the test line that is suspended
//! waiting on it.
//!
//! # Holding data on purpose
//!
//! A hook with buffered data and no decision is an error the simulator reports at every
//! scheduling boundary. When buffering *is* the scenario, declare it with the `pause`
//! family ([`BatchHook::pause`], [`BatchHook::pause_while`],
//! [`BatchHook::pause_until_count`], [`BatchHook::auto_pause`], and the snapshot
//! equivalents).
//!
//! # Hooks on clusters
//!
//! A handle bound to an operator running on a cluster controls one independent hook
//! instance per member; its [`OnCluster`] scope requires selecting the instance to
//! script with `.on(member_id)` (e.g. `hook.on(0).release(2).await`). Decisions for
//! different members never share a group — each member's execution takes its own place
//! in the schedule — and every member's instance is independently subject to the
//! missing-decision error.

use std::future::Future;
use std::marker::PhantomData;
use std::pin::Pin;
use std::task::{Context, Poll};

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::live_collections::boundedness::{Bounded, Unbounded};
use crate::live_collections::stream::{
    AtLeastOnce, ExactlyOnce, NoOrder, Ordering, Retries, TotalOrder,
};
use crate::sim::compiled::{
    ScheduleDecision, script_ctx, script_stuck_error, script_unconsumed_description,
};
use crate::sim::runtime::{
    AtLeastOnceOrderingDecision, BatchDecision, InlineOrderingDecision, InlineRetriesDecision,
    KeyedBatchDecision, KeyedSnapshotDecision, LossDecision, MergeDecision, NoOrderRetriesDecision,
    OrderedLossDecision, OrderedRetriesDecision, ScriptDecision, SenderLossDecision,
    SenderOrderedLossDecision, SnapshotDecision, TopLevelOrderingDecision, UnorderedBatchDecision,
    UnorderedKeyedBatchDecision,
};
pub use crate::sim::runtime::{
    BatchStatus, KeyedSnapshotStatus, MergeStatus, OrderingStatus, SnapshotStatus,
};
pub use crate::sim_hooks::{
    BatchHook, BindableHookScope, KeyedBatchHook, KeyedMergeOrderedHook, KeyedOrderingHook,
    KeyedSnapshotHook, LossHook, MergeOrderedHook, OnCluster, OnMember, OnProcess, OrderingHook,
    PartialOrderingHook, RetriesHook, ScriptableHookScope, SimHook, SnapshotHook,
};

/// A scripted decision that has been issued but not yet installed into the schedule.
///
/// Awaiting it suspends the test until every previously scripted tick execution the
/// decision must come after has actually happened (see the module docs); it resolves once
/// the decision is installed for its tick's next execution. Panics (at the `.await`'s
/// location) if the decision can never take its place in the schedule.
#[must_use = "a scripted decision does nothing until awaited"]
pub struct DecisionFuture {
    hook_id: usize,
    /// The cluster member whose hook instance the decision targets (from `.on(..)` on
    /// the handle); `None` for hooks on processes.
    member: Option<u32>,
    /// The decision, MessagePack-serialized (the handle and the hook it is bound to
    /// statically know the same decision type). `None` once installed.
    blob: Option<Vec<u8>>,
}

impl DecisionFuture {
    fn new(hook_id: usize, member: Option<u32>, decision: &impl ScriptDecision) -> Self {
        DecisionFuture {
            hook_id,
            member,
            blob: Some(rmp_serde::to_vec_named(decision).unwrap()),
        }
    }
}

/// Panics (at the scripting call site) when a per-key decision names the same key more
/// than once, establishing the no-duplicate-keys invariant of the keyed decisions before
/// they are installed.
#[track_caller]
fn assert_distinct_keys<'a, K: std::hash::Hash + Eq + 'a>(
    keys: impl Iterator<Item = &'a K>,
    method: &str,
) {
    let mut seen: dfir_rs::rustc_hash::FxHashSet<&K> = Default::default();
    for (position, key) in keys.enumerate() {
        assert!(
            seen.insert(key),
            "{}: the same key appears more than once in a single decision (duplicate at entry {}); a key takes exactly one decision per tick",
            method,
            position
        );
    }
}

/// Panics (at the scripting call site) when a retries decision requests zero copies:
/// releasing an element zero times would be a *loss*, which `AtLeastOnce` does not
/// permit.
#[track_caller]
fn assert_copies_at_least_one(copies: usize) {
    assert!(
        copies >= 1,
        "the number of copies must be at least 1 (at-least-once permits duplicates, not losses)"
    );
}

impl Future for DecisionFuture {
    type Output = ();

    #[track_caller]
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        let Some(blob) = this.blob.take() else {
            return Poll::Ready(());
        };

        let ctx = script_ctx();
        match ctx.try_schedule_decision(this.hook_id, this.member, blob) {
            Ok(ScheduleDecision::Installed) => Poll::Ready(()),
            Ok(ScheduleDecision::Wait(blob)) => {
                this.blob = Some(blob);
                // While the script waits, the rest of the simulation does not: the
                // scheduler keeps freely choosing which *other* ticks run. The test body
                // is re-polled after every scheduler step; the waker is only needed for
                // the parked (quiescent) case.
                ctx.push_park_waker(cx.waker());
                Poll::Pending
            }
            Err(message) => panic!("{}", message),
        }
    }
}

/// A `pause_until` wait: resolves once the hook's pending-input status satisfies the
/// predicate, un-pausing the hook. The status is read from the hook **on demand** at every
/// poll (the test body is polled between every pair of scheduler steps), so the wait
/// resolves at the first scheduling point where the predicate holds. Panics (at the
/// `.await`'s location) if the simulation can no longer satisfy it.
#[must_use = "the pause is only released once this future is awaited"]
pub struct PauseUntilFuture<S, F> {
    hook_id: usize,
    /// The cluster member whose hook instance is paused; `None` for hooks on processes.
    member: Option<u32>,
    /// What the wait is called in error messages (e.g. `pause_until_count(3)`).
    label: String,
    predicate: F,
    _status: PhantomData<fn(S)>,
}

impl<S: DeserializeOwned, F: Fn(&S) -> bool + Unpin> Future for PauseUntilFuture<S, F> {
    type Output = ();

    #[track_caller]
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        let ctx = script_ctx();

        // A `pause_until` wait is a script barrier, like an output await: it must not
        // resolve (dropping the hold) while an earlier decision group is unconsumed,
        // or the next decision would spuriously overlap the outstanding group and the
        // boundary scan would see the exposed hook mid-group. And if that group is
        // stuck, it is the root cause — report it instead of blaming the predicate.
        if let Some(stuck) = script_unconsumed_description() {
            assert!(!ctx.is_quiescent(), "{}", script_stuck_error(&stuck));
            ctx.push_park_waker(cx.waker());
            return Poll::Pending;
        }

        let hook = ctx.control(this.hook_id, this.member);

        let status: S = rmp_serde::from_slice(&hook.borrow().status_blob())
            .expect("internal error: hook status blob did not match the handle's status type");

        if (this.predicate)(&status) {
            // The wait is satisfied; the hook is unpaused (the ordinary missing-decision
            // error applies from here on).
            hook.borrow_mut().release_hold();
            Poll::Ready(())
        } else if ctx.is_quiescent() {
            let hook = hook.borrow();
            let loc = hook.location_meta().location;
            let member = this
                .member
                .map(|m| format!(" (cluster member {m})"))
                .unwrap_or_default();
            panic!(
                "{} can never be satisfied: the hook at {}{} has {} and the simulation has no more work it can do",
                this.label,
                loc,
                member,
                hook.describe_pending()
                    .unwrap_or_else(|| "no pending input".to_owned()),
            );
        } else {
            ctx.push_park_waker(cx.waker());
            Poll::Pending
        }
    }
}

/// RAII guard for [`BatchHook::pause_while`] / [`SnapshotHook::pause_while`]: ends the
/// hold when dropped (even on panic), leaving a standing `auto_pause` hold in place.
struct PauseGuard {
    hook_id: usize,
    member: Option<u32>,
}

impl Drop for PauseGuard {
    fn drop(&mut self) {
        let ctx = script_ctx();
        let hook = ctx.control(self.hook_id, self.member);
        hook.borrow_mut().release_hold();
    }
}

macro_rules! pause_family {
    ($status:ty) => {
        /// Declares that buffering at this operator is intended: while paused, the hook is
        /// exempt from the missing-decision error, never causes its tick to run, and — if
        /// its tick runs anyway because *other* hooks feed it — contributes its "nothing
        /// new" behavior each time. Scripting any decision implicitly resumes the hook.
        ///
        /// A pause takes its place in the script like everything else: requested while a
        /// decision is still pending, the hold begins once that decision has been
        /// consumed.
        pub fn pause(&self) {
            let ctx = script_ctx();
            ctx.control(self.id, self.member)
                .borrow_mut()
                .set_hold(true);
        }

        /// Ends a [`Self::pause`] (and clears [`Self::auto_pause`] mode).
        pub fn resume(&self) {
            let ctx = script_ctx();
            let hook = ctx.control(self.id, self.member);
            let mut hook = hook.borrow_mut();
            hook.set_auto_pause(false);
            hook.set_hold(false);
        }

        /// Sets a standing mode where this hook only ever acts when scripted: it holds
        /// immediately, and every scripted decision leaves a fresh hold in place behind
        /// it.
        ///
        /// This deliberately opts out of the forgotten-hook protection: if the test
        /// forgets a step, the operator silently holds its data instead of failing. The
        /// one `auto_pause()` line at the top of a test is the reviewer-visible marker
        /// that this hook's timing is entirely script-driven, missed steps and all.
        pub fn auto_pause(&self) {
            let ctx = script_ctx();
            let hook = ctx.control(self.id, self.member);
            let mut hook = hook.borrow_mut();
            hook.set_auto_pause(true);
            hook.set_hold(true);
        }

        /// Pauses the hook exactly for the duration of `body` (resuming even on panic), so
        /// a bracketed buffering phase cannot leak a paused hook.
        pub async fn pause_while<Fut: Future>(&self, body: Fut) -> Fut::Output {
            self.pause();
            let _guard = PauseGuard {
                hook_id: self.id,
                member: self.member,
            };
            body.await
        }

        /// Pauses the hook and returns a future that resolves once the hook's
        /// pending-input status satisfies `predicate` — a synchronization point for
        /// scripts where the right decision is not knowable upfront. The status is read
        /// on demand at every scheduling point. After the future resolves, the hook is
        /// unpaused; the ordinary missing-decision error applies from there on.
        pub fn pause_until(
            &self,
            predicate: impl Fn(&$status) -> bool + Unpin,
        ) -> PauseUntilFuture<$status, impl Fn(&$status) -> bool + Unpin> {
            self.pause_until_labeled("pause_until(..)".to_owned(), predicate)
        }

        fn pause_until_labeled<F: Fn(&$status) -> bool + Unpin>(
            &self,
            label: String,
            predicate: F,
        ) -> PauseUntilFuture<$status, F> {
            let ctx = script_ctx();
            ctx.control(self.id, self.member)
                .borrow_mut()
                .set_hold(true);
            PauseUntilFuture {
                hook_id: self.id,
                member: self.member,
                label,
                predicate,
                _status: PhantomData,
            }
        }
    };
}

impl<T, O: Ordering, R: Retries, Scope: ScriptableHookScope> BatchHook<T, O, R, Scope> {
    pause_family!(BatchStatus);

    /// Pauses the hook and returns a future that resolves once at least `n` elements are
    /// buffered; see [`Self::pause_until`].
    pub fn pause_until_count(
        &self,
        n: usize,
    ) -> PauseUntilFuture<BatchStatus, impl Fn(&BatchStatus) -> bool + Unpin> {
        self.pause_until_labeled(format!("pause_until_count({})", n), move |status| {
            status.buffered >= n
        })
    }
}

impl<T, R: Retries, Scope: ScriptableHookScope> BatchHook<T, TotalOrder, R, Scope>
where
    T: Serialize + DeserializeOwned + PartialEq,
{
    /// Scripts the next batch to be exactly the next `n` buffered elements. The tick
    /// fires at the first moment the decision can be honored in full.
    pub fn release(&self, n: usize) -> DecisionFuture {
        DecisionFuture::new(self.id, self.member, &BatchDecision::<T>::Prefix(n))
    }

    /// Scripts the next batch to be exactly this sequence of values. Values must match the
    /// buffered prefix in order: a mismatching available value panics immediately, while a
    /// matching but incomplete prefix waits for the remaining values to arrive.
    pub fn release_values(&self, values: impl IntoIterator<Item = T>) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &BatchDecision::Values(values.into_iter().collect()),
        )
    }

    /// Scripts the next batch to be everything that has arrived by the time the tick
    /// fires. Under fuzzing, the released contents co-vary with the schedule being
    /// explored; use [`Self::release`] to name them exactly.
    pub fn release_all(&self) -> DecisionFuture {
        DecisionFuture::new(self.id, self.member, &BatchDecision::<T>::All)
    }

    /// Scripts the next batch to be empty, holding everything buffered. Shorthand for
    /// [`Self::release`]`(0)`.
    pub fn release_empty(&self) -> DecisionFuture {
        self.release(0)
    }
}

impl<T, Scope: ScriptableHookScope> BatchHook<T, TotalOrder, AtLeastOnce, Scope>
where
    T: Serialize + DeserializeOwned + PartialEq,
{
    /// Like [`Self::release`], but the last released element stays buffered, so it is
    /// delivered again as the first element of the next batch.
    ///
    /// # Panics
    /// If `n` is zero.
    #[track_caller]
    pub fn release_keep_last(&self, n: usize) -> DecisionFuture {
        assert!(
            n >= 1,
            "release_keep_last: at least one element must be released to keep its last"
        );
        DecisionFuture::new(self.id, self.member, &BatchDecision::<T>::PrefixKeepLast(n))
    }

    /// Like [`Self::release_values`], but the last released element stays buffered; see
    /// [`Self::release_keep_last`].
    ///
    /// # Panics
    /// If `values` is empty.
    #[track_caller]
    pub fn release_values_keep_last(&self, values: impl IntoIterator<Item = T>) -> DecisionFuture {
        let values: Vec<T> = values.into_iter().collect();
        assert!(
            !values.is_empty(),
            "release_values_keep_last: at least one value must be released to keep its last"
        );
        DecisionFuture::new(self.id, self.member, &BatchDecision::ValuesKeepLast(values))
    }
}

impl<T, R: Retries, Scope: ScriptableHookScope> BatchHook<T, NoOrder, R, Scope>
where
    T: Serialize + DeserializeOwned + PartialEq,
{
    /// Scripts the next batch to contain exactly this multiset of buffered values. Values
    /// are matched independently of arrival order; duplicates request the corresponding
    /// number of equal buffered items. The tick fires once every requested value exists.
    pub fn release_values(&self, values: impl IntoIterator<Item = T>) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &UnorderedBatchDecision::Values(values.into_iter().collect()),
        )
    }

    /// Scripts the next batch to be everything that has arrived by the time the tick
    /// fires. Under fuzzing, the released contents co-vary with the schedule being
    /// explored; use [`Self::release_values`] to name them exactly.
    pub fn release_all(&self) -> DecisionFuture {
        DecisionFuture::new(self.id, self.member, &UnorderedBatchDecision::<T>::All)
    }

    /// Scripts the next batch to be empty, holding everything buffered. Shorthand for
    /// [`Self::release_values`] with no values.
    pub fn release_empty(&self) -> DecisionFuture {
        self.release_values([])
    }
}

impl<T, Scope: ScriptableHookScope> BatchHook<T, NoOrder, AtLeastOnce, Scope>
where
    T: Serialize + DeserializeOwned + PartialEq,
{
    /// Like [`Self::release_values`], but the elements matching `keep` (a subset of
    /// `values`) stay buffered, so they are delivered again in a later batch.
    pub fn release_values_keep(
        &self,
        values: impl IntoIterator<Item = T>,
        keep: impl IntoIterator<Item = T>,
    ) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &UnorderedBatchDecision::ValuesKeep(
                values.into_iter().collect(),
                keep.into_iter().collect(),
            ),
        )
    }
}

impl<T, Scope: ScriptableHookScope> OrderingHook<T, Unbounded, ExactlyOnce, Scope>
where
    T: Serialize + DeserializeOwned,
{
    /// Scripts a top-level `assume_ordering` action to release the buffered element equal
    /// to `value`. Exactly one element is released, preserving opportunities for ticks and
    /// feedback to interleave with the remaining buffered input.
    pub fn next(&self, value: T) -> DecisionFuture {
        DecisionFuture::new(self.id, self.member, &TopLevelOrderingDecision::Next(value))
    }

    pause_family!(OrderingStatus);

    /// Pauses a top-level ordering hook until at least `n` elements are buffered; see
    /// [`Self::pause_until`].
    pub fn pause_until_count(
        &self,
        n: usize,
    ) -> PauseUntilFuture<OrderingStatus, impl Fn(&OrderingStatus) -> bool + Unpin> {
        self.pause_until_labeled(format!("pause_until_count({})", n), move |status| {
            status.buffered >= n
        })
    }
}

impl<T, Scope: ScriptableHookScope> OrderingHook<T, Bounded, ExactlyOnce, Scope>
where
    T: Serialize + DeserializeOwned,
{
    /// Scripts an in-tick `assume_ordering` observation to consume its complete input in
    /// exactly this order. The supplied values must be a permutation of all values received
    /// by the operator during that tick.
    pub fn order(&self, values: impl IntoIterator<Item = T>) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &InlineOrderingDecision::Order(values.into_iter().collect()),
        )
    }
}

impl<T, Scope: ScriptableHookScope> OrderingHook<T, Unbounded, AtLeastOnce, Scope>
where
    T: Serialize + DeserializeOwned,
{
    /// Scripts a top-level `assume_ordering` action on an at-least-once stream to release
    /// one **slot** for the value `value`, *keeping* it buffered: later decisions may
    /// emit it again (a delayed redelivery, still `AtLeastOnce`), after other elements
    /// have taken slots in between.
    ///
    /// The value remains pending input, so the script must eventually retire it with
    /// [`Self::emit_final`] (or declare the buffering with the pause family). The
    /// immediately-following decision may name the same value again only when two or
    /// more buffered elements share it (the adjacent slots then belong to different
    /// elements): a sole element in adjacent slots would be a redundant duplicate —
    /// adjacent duplicate slots denote the same at-least-once collection, and per-slot
    /// *cardinality* belongs to the downstream `assume_retries` observation.
    pub fn emit(&self, value: T) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &AtLeastOnceOrderingDecision::Emit(value),
        )
    }

    /// Scripts a top-level `assume_ordering` action on an at-least-once stream to release
    /// the *last* slot for the value `value`, consuming **every** buffered element equal
    /// to it (the script names values, not individual elements, so retirement is
    /// value-level). Because each buffered element must occupy at least one slot,
    /// retiring a value that several buffered elements share requires enough prior
    /// [`Self::emit`]s: `k` equal buffered elements need at least `k` slots in total. A
    /// value that was never emitted before simply occupies a single slot.
    pub fn emit_final(&self, value: T) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &AtLeastOnceOrderingDecision::EmitFinal(value),
        )
    }

    pause_family!(OrderingStatus);

    /// Pauses a top-level ordering hook until at least `n` elements are buffered; see
    /// [`Self::pause_until`].
    pub fn pause_until_count(
        &self,
        n: usize,
    ) -> PauseUntilFuture<OrderingStatus, impl Fn(&OrderingStatus) -> bool + Unpin> {
        self.pause_until_labeled(format!("pause_until_count({})", n), move |status| {
            status.buffered >= n
        })
    }
}

impl<T, Scope: ScriptableHookScope> OrderingHook<T, Bounded, AtLeastOnce, Scope>
where
    T: Serialize + DeserializeOwned,
{
    /// Scripts an in-tick `assume_ordering` observation on an at-least-once stream to
    /// consume its complete input in exactly this slot sequence. Every value received by
    /// the operator during that tick must be emitted into at least one slot, and a value
    /// may occupy several **non-adjacent** slots — each extra slot is a delayed
    /// redelivery, still `AtLeastOnce`. Only received values may appear, and adjacent
    /// equal slots are accepted only when the tick received at least two equal instances
    /// of that value (a sole instance in adjacent slots would be a redundant duplicate —
    /// per-slot cardinality belongs to the downstream `assume_retries`).
    pub fn order(&self, values: impl IntoIterator<Item = T>) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &InlineOrderingDecision::Order(values.into_iter().collect()),
        )
    }
}

impl<T, O: Ordering, Scope: ScriptableHookScope> RetriesHook<T, O, Unbounded, Scope> {
    pause_family!(OrderingStatus);

    /// Pauses a top-level retries hook until at least `n` elements are buffered; see
    /// [`Self::pause_until`].
    pub fn pause_until_count(
        &self,
        n: usize,
    ) -> PauseUntilFuture<OrderingStatus, impl Fn(&OrderingStatus) -> bool + Unpin> {
        self.pause_until_labeled(format!("pause_until_count({})", n), move |status| {
            status.buffered >= n
        })
    }
}

impl<T, Scope: ScriptableHookScope> RetriesHook<T, NoOrder, Unbounded, Scope>
where
    T: Serialize + DeserializeOwned,
{
    /// Scripts a top-level `assume_retries` action to release `copies` copies of the
    /// buffered element equal to `value`, consuming it. This is where the simulator
    /// injects the duplicates the `AtLeastOnce` input type says downstream must
    /// tolerate; `copies` is the *total* number of deliveries, so `release(v, 1)`
    /// observes `v` exactly once, with no duplicate.
    ///
    /// Any buffered element may be named — the copies' placement is unobservable on a
    /// `NoOrder` output, so the cardinality is the entire decision.
    ///
    /// # Panics
    /// Panics immediately if `copies` is zero: releasing an element zero times would be
    /// a *loss*, which `AtLeastOnce` does not permit.
    #[track_caller]
    pub fn release(&self, value: T, copies: usize) -> DecisionFuture {
        assert_copies_at_least_one(copies);
        DecisionFuture::new(
            self.id,
            self.member,
            &NoOrderRetriesDecision::Release(value, copies),
        )
    }
}

impl<T, Scope: ScriptableHookScope> RetriesHook<T, TotalOrder, Unbounded, Scope>
where
    T: Serialize + DeserializeOwned,
{
    /// Scripts a top-level `assume_retries` action to release these values, which must
    /// match a prefix of the buffered queue in arrival order, where a value may be
    /// repeated back-to-back to simulate retries. This is where the simulator injects
    /// the duplicates the `AtLeastOnce` input type says downstream must tolerate. The
    /// decision fires only once it can be honored in full; matched elements before the
    /// last value are consumed (a later value can only start once the earlier one's
    /// copies ended).
    ///
    /// This is the **non-final** form: the trailing value's element stays buffered with
    /// its copies left open, so later decisions may release more copies of it —
    /// scripting `release` never over-commits to an element being done. The element
    /// remains pending input until a [`Self::release_final`] consumes it (or the
    /// buffering is declared with the pause family). Elements left un-released by a
    /// partial decision likewise stay pending, and downstream tick-input hooks batch
    /// independently of how releases are grouped into decisions.
    ///
    /// # Panics
    /// Panics immediately if `values` is empty: a decision must release something (use
    /// the pause family to hold data on purpose).
    #[track_caller]
    pub fn release(&self, values: impl IntoIterator<Item = T>) -> DecisionFuture {
        let values: Vec<T> = values.into_iter().collect();
        assert!(
            !values.is_empty(),
            "release: at least one value must be released (declare intentional buffering with the pause family instead)"
        );
        DecisionFuture::new(
            self.id,
            self.member,
            &OrderedRetriesDecision::Release(values),
        )
    }

    /// Like [`Self::release`], but **final**: the trailing value's element is consumed
    /// along with the rest of the matched prefix, declaring that no more copies of it
    /// will be observed. With no values, finalizes a front element whose copies were
    /// all released by earlier `release` decisions, delivering nothing more.
    pub fn release_final(&self, values: impl IntoIterator<Item = T>) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &OrderedRetriesDecision::ReleaseFinal(values.into_iter().collect()),
        )
    }

    /// Scripts a top-level `assume_retries` action to release `copies` copies of the
    /// front of the buffered queue, whatever it is, consuming it (waiting for an
    /// element to arrive if the queue is empty). Unlike [`Self::release_final`], this
    /// does not assert the released value; prefer the value-naming forms, which fail
    /// loudly when the script falls out of sync with the program.
    ///
    /// # Panics
    /// Panics immediately if `copies` is zero: releasing an element zero times would be
    /// a *loss*, which `AtLeastOnce` does not permit.
    #[track_caller]
    pub fn release_next(&self, copies: usize) -> DecisionFuture {
        assert_copies_at_least_one(copies);
        DecisionFuture::new(
            self.id,
            self.member,
            &OrderedRetriesDecision::<T>::ReleaseNext(copies),
        )
    }
}

impl<T, O: Ordering, Scope: ScriptableHookScope> RetriesHook<T, O, Bounded, Scope>
where
    T: Serialize + DeserializeOwned,
{
    /// Scripts an in-tick `assume_retries` observation to consume its complete input and
    /// release exactly these values. Every value received by the operator during that
    /// tick must be released at least once, and only received values may appear.
    ///
    /// On a `TotalOrder` stream the scripted sequence must follow the input order, where
    /// a value may repeat only back-to-back (a repeat cannot come after a different
    /// value). On a `NoOrder` stream only the multiset of scripted values matters.
    pub fn release(&self, values: impl IntoIterator<Item = T>) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &InlineRetriesDecision::Release(values.into_iter().collect()),
        )
    }
}

impl<T, O: Ordering, Sender, Scope: ScriptableHookScope> LossHook<T, O, Sender, Scope> {
    pause_family!(OrderingStatus);

    /// Pauses a loss hook until at least `n` messages are in flight (buffered at the
    /// channel); see [`Self::pause_until`].
    pub fn pause_until_count(
        &self,
        n: usize,
    ) -> PauseUntilFuture<OrderingStatus, impl Fn(&OrderingStatus) -> bool + Unpin> {
        self.pause_until_labeled(format!("pause_until_count({})", n), move |status| {
            status.buffered >= n
        })
    }
}

impl<T, P, Scope: ScriptableHookScope> LossHook<T, NoOrder, OnProcess<P>, Scope>
where
    T: Serialize + DeserializeOwned,
{
    /// Scripts a lossy network channel to **deliver** the in-flight message equal to
    /// `value`, consuming it. The transport is unordered (`UDP.lossy`), so any buffered
    /// message may be named — delivery order is part of the decision.
    pub fn deliver(&self, value: T) -> DecisionFuture {
        DecisionFuture::new(self.id, self.member, &LossDecision::Deliver(value))
    }

    /// Scripts a lossy network channel to **drop** the in-flight message equal to
    /// `value`, consuming it without delivering anything to the destination. This is
    /// where the simulator injects the losses the channel's fault model says the
    /// program must tolerate.
    pub fn lose(&self, value: T) -> DecisionFuture {
        DecisionFuture::new(self.id, self.member, &LossDecision::Lose(value))
    }
}

impl<T, P, Scope: ScriptableHookScope> LossHook<T, TotalOrder, OnProcess<P>, Scope>
where
    T: Serialize + DeserializeOwned,
{
    /// Scripts a lossy network channel to **deliver** the front of its in-flight queue,
    /// which must equal `value`, consuming it. The transport preserves the order of
    /// delivered messages (`TCP.lossy` injects only losses), so messages are resolved in
    /// send order and a mismatching front is a permanent error.
    pub fn deliver(&self, value: T) -> DecisionFuture {
        DecisionFuture::new(self.id, self.member, &OrderedLossDecision::Deliver(value))
    }

    /// Scripts a lossy network channel to **drop** the front of its in-flight queue,
    /// which must equal `value`, consuming it without delivering anything to the
    /// destination. This is where the simulator injects the losses the channel's fault
    /// model says the program must tolerate; a mismatching front is a permanent error
    /// (messages are resolved in send order).
    pub fn lose(&self, value: T) -> DecisionFuture {
        DecisionFuture::new(self.id, self.member, &OrderedLossDecision::Lose(value))
    }

    /// Scripts a lossy network channel to **deliver** the front of its in-flight queue,
    /// whatever it is (waiting for a message to arrive if the queue is empty). Unlike
    /// [`Self::deliver`], this does not assert the delivered value; prefer
    /// `deliver(value)`, which names the message it means and fails loudly when the
    /// script falls out of sync with the program.
    pub fn deliver_next(&self) -> DecisionFuture {
        DecisionFuture::new(self.id, self.member, &OrderedLossDecision::<T>::DeliverNext)
    }

    /// Scripts a lossy network channel to **drop** the front of its in-flight queue,
    /// whatever it is; see [`Self::deliver_next`]. Prefer `lose(value)`, which names the
    /// message it means and fails loudly on mis-synchronization.
    pub fn lose_next(&self) -> DecisionFuture {
        DecisionFuture::new(self.id, self.member, &OrderedLossDecision::<T>::LoseNext)
    }
}

impl<T, C, Scope: ScriptableHookScope> LossHook<T, NoOrder, OnCluster<C>, Scope>
where
    T: Serialize + DeserializeOwned,
{
    /// Scripts a lossy network channel from a cluster to **deliver** the in-flight
    /// message from cluster member `sender` equal to `value`, consuming it. The
    /// transport is unordered (`UDP.lossy`), so any of the sender's buffered messages
    /// may be named — delivery order is part of the decision.
    pub fn deliver(&self, sender: u32, value: T) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &SenderLossDecision::Deliver(sender, value),
        )
    }

    /// Scripts a lossy network channel from a cluster to **drop** the in-flight message
    /// from cluster member `sender` equal to `value`, consuming it without delivering
    /// anything to the destination. This is where the simulator injects the losses the
    /// channel's fault model says the program must tolerate.
    pub fn lose(&self, sender: u32, value: T) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &SenderLossDecision::Lose(sender, value),
        )
    }
}

impl<T, C, Scope: ScriptableHookScope> LossHook<T, TotalOrder, OnCluster<C>, Scope>
where
    T: Serialize + DeserializeOwned,
{
    /// Scripts a lossy network channel from a cluster to **deliver** the front of
    /// cluster member `sender`'s in-flight queue, which must equal `value`, consuming
    /// it. Each sender's delivered messages preserve that sender's send order
    /// (`TCP.lossy` injects only losses over each member's connection), so a sender's
    /// messages are resolved in send order — a mismatching front is a permanent error —
    /// while the interleaving *across* senders is part of the decision.
    pub fn deliver(&self, sender: u32, value: T) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &SenderOrderedLossDecision::Deliver(sender, value),
        )
    }

    /// Scripts a lossy network channel from a cluster to **drop** the front of cluster
    /// member `sender`'s in-flight queue, which must equal `value`, consuming it
    /// without delivering anything to the destination. This is where the simulator
    /// injects the losses the channel's fault model says the program must tolerate; a
    /// mismatching front is a permanent error (each sender's messages are resolved in
    /// send order).
    pub fn lose(&self, sender: u32, value: T) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &SenderOrderedLossDecision::Lose(sender, value),
        )
    }

    /// Scripts a lossy network channel from a cluster to **deliver** the front of
    /// cluster member `sender`'s in-flight queue, whatever it is (waiting for one of
    /// that sender's messages to arrive if its queue is empty). Unlike
    /// [`Self::deliver`], this does not assert the delivered value; prefer
    /// `deliver(sender, value)`, which names the message it means and fails loudly when
    /// the script falls out of sync with the program.
    pub fn deliver_next(&self, sender: u32) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &SenderOrderedLossDecision::<T>::DeliverNext(sender),
        )
    }

    /// Scripts a lossy network channel from a cluster to **drop** the front of cluster
    /// member `sender`'s in-flight queue, whatever it is; see [`Self::deliver_next`].
    /// Prefer `lose(sender, value)`, which names the message it means and fails loudly
    /// on mis-synchronization.
    pub fn lose_next(&self, sender: u32) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &SenderOrderedLossDecision::<T>::LoseNext(sender),
        )
    }
}

impl<T, Scope: ScriptableHookScope> SnapshotHook<T, Scope> {
    /// Scripts the next tick execution to observe the buffered version equal to `value`:
    /// scans forward from the currently-revealed version through the buffered ones and
    /// releases the first equal version, skipping over earlier versions.
    ///
    /// This is a combined assertion and release, and the recommended way to script
    /// snapshots: a script written with positional decisions breaks silently when the
    /// program changes how often the state updates, while `reveal(value)` names the state
    /// it means and any mis-synchronization fails loudly at the reveal.
    pub fn reveal(&self, value: T) -> DecisionFuture
    where
        T: Serialize + DeserializeOwned,
    {
        DecisionFuture::new(self.id, self.member, &SnapshotDecision::Reveal(value))
    }

    /// Scripts the next tick execution to observe the next buffered version.
    pub fn reveal_next(&self) -> DecisionFuture
    where
        T: Serialize + DeserializeOwned,
    {
        DecisionFuture::new(self.id, self.member, &SnapshotDecision::<T>::RevealNext)
    }

    /// Scripts the next tick execution to observe the newest version that has arrived by
    /// the time the tick fires. Under fuzzing, which version is newest co-varies with the
    /// schedule being explored; use [`Self::reveal`] to name it exactly.
    pub fn reveal_latest(&self) -> DecisionFuture
    where
        T: Serialize + DeserializeOwned,
    {
        DecisionFuture::new(self.id, self.member, &SnapshotDecision::<T>::RevealLatest)
    }

    /// Scripts the next tick execution to observe the previously revealed version again.
    pub fn keep(&self) -> DecisionFuture
    where
        T: Serialize + DeserializeOwned,
    {
        DecisionFuture::new(self.id, self.member, &SnapshotDecision::<T>::Keep)
    }

    pause_family!(SnapshotStatus);

    /// Pauses the hook and returns a future that resolves once at least `n` newer
    /// versions are buffered; see [`Self::pause_until`].
    pub fn pause_until_versions(
        &self,
        n: usize,
    ) -> PauseUntilFuture<SnapshotStatus, impl Fn(&SnapshotStatus) -> bool + Unpin> {
        self.pause_until_labeled(format!("pause_until_versions({})", n), move |status| {
            status.newer_versions >= n
        })
    }
}

impl<K, V, O: Ordering, R: Retries, Scope: ScriptableHookScope> KeyedBatchHook<K, V, O, R, Scope> {
    pause_family!(BatchStatus);

    /// Pauses the hook and returns a future that resolves once at least `n` entries are
    /// buffered (in total, across all keys); see [`Self::pause_until`].
    pub fn pause_until_count(
        &self,
        n: usize,
    ) -> PauseUntilFuture<BatchStatus, impl Fn(&BatchStatus) -> bool + Unpin> {
        self.pause_until_labeled(format!("pause_until_count({})", n), move |status| {
            status.buffered >= n
        })
    }
}

impl<K, V, R: Retries, Scope: ScriptableHookScope> KeyedBatchHook<K, V, TotalOrder, R, Scope>
where
    K: Serialize + DeserializeOwned + PartialEq,
    V: Serialize + DeserializeOwned + PartialEq,
{
    /// Scripts the next batch to be exactly the next `count` buffered values of each
    /// named key. The tick fires at the first moment the decision can be honored in
    /// full.
    ///
    /// # Panics
    /// Panics immediately if `counts` names the same key more than once.
    #[track_caller]
    pub fn release(&self, counts: impl IntoIterator<Item = (K, usize)>) -> DecisionFuture
    where
        K: std::hash::Hash + Eq,
    {
        let counts: Vec<(K, usize)> = counts.into_iter().collect();
        assert_distinct_keys(counts.iter().map(|(key, _)| key), "release");
        DecisionFuture::new(
            self.id,
            self.member,
            &KeyedBatchDecision::<K, V>::Prefixes(counts),
        )
    }

    /// Scripts the next batch to be exactly these `(key, value)` entries. Each key's
    /// values must match that key's buffered prefix in order (the interleaving of
    /// *different* keys in the scripted sequence is irrelevant): a mismatching available
    /// value panics immediately, while a matching but incomplete prefix waits for the
    /// remaining values to arrive.
    pub fn release_values(&self, entries: impl IntoIterator<Item = (K, V)>) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &KeyedBatchDecision::Values(entries.into_iter().collect()),
        )
    }

    /// Scripts the next batch to be everything that has arrived by the time the tick
    /// fires. Under fuzzing, the released contents co-vary with the schedule being
    /// explored; use [`Self::release_values`] to name them exactly.
    pub fn release_all(&self) -> DecisionFuture {
        DecisionFuture::new(self.id, self.member, &KeyedBatchDecision::<K, V>::All)
    }

    /// Scripts the next batch to be empty, holding everything buffered. Shorthand for
    /// [`Self::release_values`] with no entries.
    pub fn release_empty(&self) -> DecisionFuture {
        self.release_values([])
    }
}

impl<K, V, Scope: ScriptableHookScope> KeyedBatchHook<K, V, TotalOrder, AtLeastOnce, Scope>
where
    K: Serialize + DeserializeOwned + PartialEq,
    V: Serialize + DeserializeOwned + PartialEq,
{
    /// Like [`Self::release`], but each key's last released value stays buffered, so it
    /// is delivered again as that key's first value in the next batch.
    ///
    /// # Panics
    /// If `counts` names the same key more than once, or any count is zero.
    #[track_caller]
    pub fn release_keep_last(&self, counts: impl IntoIterator<Item = (K, usize)>) -> DecisionFuture
    where
        K: std::hash::Hash + Eq,
    {
        let counts: Vec<(K, usize)> = counts.into_iter().collect();
        assert_distinct_keys(counts.iter().map(|(key, _)| key), "release_keep_last");
        assert!(
            counts.iter().all(|(_, count)| *count >= 1),
            "release_keep_last: every named key must release at least one value to keep its last"
        );
        DecisionFuture::new(
            self.id,
            self.member,
            &KeyedBatchDecision::<K, V>::PrefixesKeepLast(counts),
        )
    }

    /// Like [`Self::release_values`], but each key's last released value stays buffered;
    /// see [`Self::release_keep_last`].
    ///
    /// # Panics
    /// If `entries` is empty.
    #[track_caller]
    pub fn release_values_keep_last(
        &self,
        entries: impl IntoIterator<Item = (K, V)>,
    ) -> DecisionFuture {
        let entries: Vec<(K, V)> = entries.into_iter().collect();
        assert!(
            !entries.is_empty(),
            "release_values_keep_last: at least one entry must be released to keep its last"
        );
        DecisionFuture::new(
            self.id,
            self.member,
            &KeyedBatchDecision::ValuesKeepLast(entries),
        )
    }
}

impl<K, V, R: Retries, Scope: ScriptableHookScope> KeyedBatchHook<K, V, NoOrder, R, Scope>
where
    K: Serialize + DeserializeOwned + PartialEq,
    V: Serialize + DeserializeOwned + PartialEq,
{
    /// Scripts the next batch to contain exactly these `(key, value)` entries. Values are
    /// matched per key as multisets (independently of arrival order); duplicates request
    /// the corresponding number of equal buffered items. The tick fires once every
    /// requested entry exists.
    pub fn release_values(&self, entries: impl IntoIterator<Item = (K, V)>) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &UnorderedKeyedBatchDecision::Values(entries.into_iter().collect()),
        )
    }

    /// Scripts the next batch to be everything that has arrived by the time the tick
    /// fires. Under fuzzing, the released contents co-vary with the schedule being
    /// explored; use [`Self::release_values`] to name them exactly.
    pub fn release_all(&self) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &UnorderedKeyedBatchDecision::<K, V>::All,
        )
    }

    /// Scripts the next batch to be empty, holding everything buffered. Shorthand for
    /// [`Self::release_values`] with no entries.
    pub fn release_empty(&self) -> DecisionFuture {
        self.release_values([])
    }
}

impl<K, V, Scope: ScriptableHookScope> KeyedBatchHook<K, V, NoOrder, AtLeastOnce, Scope>
where
    K: Serialize + DeserializeOwned + PartialEq,
    V: Serialize + DeserializeOwned + PartialEq,
{
    /// Like [`Self::release_values`], but the entries matching `keep` (a subset of
    /// `entries`) stay buffered, so they are delivered again in a later batch.
    pub fn release_values_keep(
        &self,
        entries: impl IntoIterator<Item = (K, V)>,
        keep: impl IntoIterator<Item = (K, V)>,
    ) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &UnorderedKeyedBatchDecision::ValuesKeep(
                entries.into_iter().collect(),
                keep.into_iter().collect(),
            ),
        )
    }
}

impl<K, V, Scope: ScriptableHookScope> KeyedSnapshotHook<K, V, Scope> {
    /// Scripts the next tick execution to observe, for each named key, the buffered
    /// version equal to the named value: scans forward from that key's currently-revealed
    /// version through the buffered ones and releases the first equal version, skipping
    /// over earlier versions. Keys that are not named observe their previously revealed
    /// version again (or stay absent if they have never been revealed).
    ///
    /// This is a combined assertion and release, and the recommended way to script keyed
    /// snapshots: naming the state each key means makes any mis-synchronization fail
    /// loudly at the reveal.
    ///
    /// # Panics
    /// Panics immediately if `entries` names the same key more than once: a key observes
    /// exactly one version per tick execution.
    #[track_caller]
    pub fn reveal(&self, entries: impl IntoIterator<Item = (K, V)>) -> DecisionFuture
    where
        K: Serialize + DeserializeOwned + std::hash::Hash + Eq,
        V: Serialize + DeserializeOwned,
    {
        let entries: Vec<(K, V)> = entries.into_iter().collect();
        assert_distinct_keys(entries.iter().map(|(key, _)| key), "reveal");
        DecisionFuture::new(
            self.id,
            self.member,
            &KeyedSnapshotDecision::Reveal(entries),
        )
    }

    /// Scripts the next tick execution to observe, for every key, the newest version that
    /// has arrived by the time the tick fires (keys with nothing newer observe their
    /// previously revealed version again). Under fuzzing, which versions are newest
    /// co-varies with the schedule being explored; use [`Self::reveal`] to name them
    /// exactly.
    pub fn reveal_latest(&self) -> DecisionFuture
    where
        K: Serialize + DeserializeOwned,
        V: Serialize + DeserializeOwned,
    {
        DecisionFuture::new(
            self.id,
            self.member,
            &KeyedSnapshotDecision::<K, V>::RevealLatest,
        )
    }

    /// Scripts the next tick execution to observe every key's previously revealed version
    /// again.
    pub fn keep(&self) -> DecisionFuture
    where
        K: Serialize + DeserializeOwned,
        V: Serialize + DeserializeOwned,
    {
        DecisionFuture::new(self.id, self.member, &KeyedSnapshotDecision::<K, V>::Keep)
    }

    pause_family!(KeyedSnapshotStatus);

    /// Pauses the hook and returns a future that resolves once at least `n` newer
    /// versions are buffered (in total, across all keys); see [`Self::pause_until`].
    pub fn pause_until_versions(
        &self,
        n: usize,
    ) -> PauseUntilFuture<KeyedSnapshotStatus, impl Fn(&KeyedSnapshotStatus) -> bool + Unpin> {
        self.pause_until_labeled(format!("pause_until_versions({})", n), move |status| {
            status.newer_versions >= n
        })
    }
}

impl<K, V, Scope: ScriptableHookScope> KeyedOrderingHook<K, V, Unbounded, Scope>
where
    K: Serialize + DeserializeOwned,
    V: Serialize + DeserializeOwned,
{
    /// Scripts a top-level keyed `assume_ordering` action to release the buffered entry
    /// under `key` equal to `value`. Exactly one entry is released, preserving
    /// opportunities for ticks and feedback to interleave with the remaining buffered
    /// input.
    pub fn next(&self, key: K, value: V) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &TopLevelOrderingDecision::Next((key, value)),
        )
    }

    pause_family!(OrderingStatus);

    /// Pauses a top-level keyed ordering hook until at least `n` entries are buffered (in
    /// total, across all keys); see [`Self::pause_until`].
    pub fn pause_until_count(
        &self,
        n: usize,
    ) -> PauseUntilFuture<OrderingStatus, impl Fn(&OrderingStatus) -> bool + Unpin> {
        self.pause_until_labeled(format!("pause_until_count({})", n), move |status| {
            status.buffered >= n
        })
    }
}

impl<K, V, Scope: ScriptableHookScope> KeyedOrderingHook<K, V, Bounded, Scope>
where
    K: Serialize + DeserializeOwned,
    V: Serialize + DeserializeOwned,
{
    /// Scripts an in-tick keyed `assume_ordering` observation to consume its complete
    /// input with each key's values in exactly the scripted per-key order. The supplied
    /// entries must contain exactly all `(key, value)` entries received by the operator
    /// during that tick; the relative order of *different* keys in the scripted sequence
    /// is irrelevant (a keyed stream carries no cross-key ordering).
    pub fn order(&self, entries: impl IntoIterator<Item = (K, V)>) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &InlineOrderingDecision::Order(entries.into_iter().collect()),
        )
    }
}

impl<K, V, Scope: ScriptableHookScope> PartialOrderingHook<K, V, Unbounded, Scope>
where
    K: Serialize + DeserializeOwned,
    V: Serialize + DeserializeOwned,
{
    /// Scripts a top-level `entries_partially_ordered` action to release the front entry
    /// of `key`'s buffer, which must equal `value` (within-key order is preserved, so a
    /// mismatch panics). Exactly one entry is released, preserving opportunities for
    /// ticks and feedback to interleave with the remaining buffered input.
    pub fn next(&self, key: K, value: V) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &TopLevelOrderingDecision::Next((key, value)),
        )
    }

    pause_family!(OrderingStatus);

    /// Pauses a top-level partially-ordered hook until at least `n` entries are buffered
    /// (in total, across all keys); see [`Self::pause_until`].
    pub fn pause_until_count(
        &self,
        n: usize,
    ) -> PauseUntilFuture<OrderingStatus, impl Fn(&OrderingStatus) -> bool + Unpin> {
        self.pause_until_labeled(format!("pause_until_count({})", n), move |status| {
            status.buffered >= n
        })
    }
}

impl<K, V, Scope: ScriptableHookScope> PartialOrderingHook<K, V, Bounded, Scope>
where
    K: Serialize + DeserializeOwned,
    V: Serialize + DeserializeOwned,
{
    /// Scripts an in-tick `entries_partially_ordered` observation to consume its complete
    /// input in exactly this interleaving. The supplied entries must be a permutation of
    /// all `(key, value)` entries received by the operator during that tick that preserves
    /// each key's within-key order.
    pub fn order(&self, entries: impl IntoIterator<Item = (K, V)>) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &InlineOrderingDecision::Order(entries.into_iter().collect()),
        )
    }
}

impl<T, Scope: ScriptableHookScope> MergeOrderedHook<T, Unbounded, Scope>
where
    T: Serialize + DeserializeOwned,
{
    /// Scripts a top-level `merge_ordered` action to release the front element of the
    /// *first* input's buffer, which must equal `value` (per-input order is preserved, so
    /// a mismatch panics). Exactly one element is released, preserving opportunities for
    /// ticks and feedback to interleave with the remaining buffered input.
    pub fn next_first(&self, value: T) -> DecisionFuture {
        DecisionFuture::new(self.id, self.member, &MergeDecision::<T>::First(value))
    }

    /// Scripts a top-level `merge_ordered` action to release the front element of the
    /// *second* input's buffer, which must equal `value`; see [`Self::next_first`].
    pub fn next_second(&self, value: T) -> DecisionFuture {
        DecisionFuture::new(self.id, self.member, &MergeDecision::<T>::Second(value))
    }

    /// Scripts a top-level `merge_ordered` action to release the front element of the
    /// *first* input's buffer, whatever it is (waiting for one to arrive if that input is
    /// empty). Unlike [`Self::next_first`], this does not assert the released value; use
    /// `next_first(value)` to name it exactly and fail loudly on mis-synchronization.
    pub fn advance_first(&self) -> DecisionFuture {
        DecisionFuture::new(self.id, self.member, &MergeDecision::<T>::FirstNext(()))
    }

    /// Scripts a top-level `merge_ordered` action to release the front element of the
    /// *second* input's buffer, whatever it is; see [`Self::advance_first`].
    pub fn advance_second(&self) -> DecisionFuture {
        DecisionFuture::new(self.id, self.member, &MergeDecision::<T>::SecondNext(()))
    }

    pause_family!(MergeStatus);

    /// Pauses a top-level merge hook until at least `n` elements are buffered (in total,
    /// across both inputs); see [`Self::pause_until`].
    pub fn pause_until_count(
        &self,
        n: usize,
    ) -> PauseUntilFuture<MergeStatus, impl Fn(&MergeStatus) -> bool + Unpin> {
        self.pause_until_labeled(format!("pause_until_count({})", n), move |status| {
            status.first_buffered + status.second_buffered >= n
        })
    }
}

impl<T, Scope: ScriptableHookScope> MergeOrderedHook<T, Bounded, Scope>
where
    T: Serialize + DeserializeOwned,
{
    /// Scripts an in-tick `merge_ordered` observation to consume its complete input in
    /// exactly this interleaving, with each value labeled by the input it is drawn from
    /// (`false` = first/left, `true` = second/right). Each input's labeled values must be
    /// exactly that input's tick-local batch, in order.
    pub fn order(&self, values: impl IntoIterator<Item = (bool, T)>) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &InlineOrderingDecision::Order(values.into_iter().collect()),
        )
    }
}

impl<K, V, Scope: ScriptableHookScope> KeyedMergeOrderedHook<K, V, Unbounded, Scope>
where
    K: Serialize + DeserializeOwned,
    V: Serialize + DeserializeOwned,
{
    /// Scripts a top-level keyed `merge_ordered` action to release the front entry of
    /// `key`'s buffer in the *first* input, which must equal `value` (per-input
    /// within-key order is preserved, so a mismatch panics). Exactly one entry is
    /// released, preserving opportunities for ticks and feedback to interleave with the
    /// remaining buffered input.
    pub fn next_first(&self, key: K, value: V) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &MergeDecision::<(K, V), K>::First((key, value)),
        )
    }

    /// Scripts a top-level keyed `merge_ordered` action to release the front entry of
    /// `key`'s buffer in the *second* input, which must equal `value`; see
    /// [`Self::next_first`].
    pub fn next_second(&self, key: K, value: V) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &MergeDecision::<(K, V), K>::Second((key, value)),
        )
    }

    /// Scripts a top-level keyed `merge_ordered` action to release the front entry of
    /// `key`'s buffer in the *first* input, whatever its value (waiting for one to arrive
    /// if that key's buffer is empty). Unlike [`Self::next_first`], this does not assert
    /// the released value; use `next_first(key, value)` to name it exactly and fail
    /// loudly on mis-synchronization.
    pub fn advance_first(&self, key: K) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &MergeDecision::<(K, V), K>::FirstNext(key),
        )
    }

    /// Scripts a top-level keyed `merge_ordered` action to release the front entry of
    /// `key`'s buffer in the *second* input, whatever its value; see
    /// [`Self::advance_first`].
    pub fn advance_second(&self, key: K) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &MergeDecision::<(K, V), K>::SecondNext(key),
        )
    }

    pause_family!(MergeStatus);

    /// Pauses a top-level keyed merge hook until at least `n` entries are buffered (in
    /// total, across both inputs and all keys); see [`Self::pause_until`].
    pub fn pause_until_count(
        &self,
        n: usize,
    ) -> PauseUntilFuture<MergeStatus, impl Fn(&MergeStatus) -> bool + Unpin> {
        self.pause_until_labeled(format!("pause_until_count({})", n), move |status| {
            status.first_buffered + status.second_buffered >= n
        })
    }
}

impl<K, V, Scope: ScriptableHookScope> KeyedMergeOrderedHook<K, V, Bounded, Scope>
where
    K: Serialize + DeserializeOwned,
    V: Serialize + DeserializeOwned,
{
    /// Scripts an in-tick keyed `merge_ordered` observation to consume its complete input
    /// in exactly this interleaving, with each `(key, value)` entry labeled by the input
    /// it is drawn from (`false` = first/left, `true` = second/right). Each input's
    /// labeled entries must be exactly that input's tick-local batch, with every key's
    /// values in order; the relative order of *different* keys is irrelevant (a keyed
    /// stream carries no cross-key ordering).
    pub fn order(&self, entries: impl IntoIterator<Item = (bool, K, V)>) -> DecisionFuture {
        DecisionFuture::new(
            self.id,
            self.member,
            &InlineOrderingDecision::Order(
                entries
                    .into_iter()
                    .map(|(from_second, key, value)| (from_second, (key, value)))
                    .collect(),
            ),
        )
    }
}
