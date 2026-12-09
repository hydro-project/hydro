//! Tests for simulator hooks: scripting the decisions of unsafe operators.
//!
//! These tests cover forgotten and *temporarily* forgotten hooks, boundary-scan
//! placement, the safety of implicit decisions (the T1/T2 scenario), schedule-dependent
//! decisions like `release_all`, and the script-as-schedule group model.

use stageleft::q;

use crate::live_collections::sliced::sliced;
use crate::live_collections::stream::{AtLeastOnce, ExactlyOnce, NoOrder, TotalOrder};
use crate::live_collections::{Singleton, Stream};
use crate::location::{Location, Process};
use crate::nondet::{NonDet, nondet};
use crate::prelude::{Bounded, FlowBuilder, Unbounded};
use crate::sim::{SimReceiver, SimSender};
use crate::sim_hooks::{
    BatchHook, KeyedBatchHook, KeyedMergeOrderedHook, KeyedOrderingHook, KeyedSnapshotHook,
    LossHook, MergeOrderedHook, OnCluster, OrderingHook, PartialOrderingHook, RetriesHook, SimHook,
    SnapshotHook,
};

/// A commutativity proof does not exempt a fold from simulation: the ordering hook on the
/// proof scripts the exploration, releasing one named element per decision so intermediate
/// fold states are observable at exactly the script's release points (the subset-and-permute
/// optimization is bypassed).
#[test]
fn scripted_fold_commutative_hook_releases_one_at_a_time() {
    use crate::properties::manual_proof;

    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let ordering: OrderingHook<i32, Unbounded> = flow.sim_hook();
    let state_hook: SnapshotHook<i32> = flow.sim_hook();

    let (in_send, input) = node.sim_input::<i32, NoOrder, ExactlyOnce>();
    let folded = input.fold(
        q!(|| 0),
        q!(
            |acc, v| *acc += v,
            commutative = manual_proof!(
                /// integer addition is commutative
                hook = ordering
            )
        ),
    );
    let out_recv = sliced! {
        let state = use::snapshot(folded, nondet!(/** scripted */ hook = state_hook));
        state.into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many_unordered([1, 2, 4]);

        // The ordering hook's remaining input stays buffered across the interleaved tick
        // executions below; `auto_pause` declares that standing buffering once.
        ordering.auto_pause();

        state_hook.reveal(0).await; // the initial fold state is a buffered version too

        ordering.next(2).await;
        state_hook.reveal(2).await;

        ordering.next(4).await;
        state_hook.reveal(6).await;

        ordering.next(1).await;
        state_hook.reveal(7).await;

        out_recv.assert_yields_only([0, 2, 6, 7]).await;
    });
}

/// Under `exhaustive`, ticks are interleaved *around* a scripted top-level ordering
/// observation: `next(1)` names a value that only exists after the (fuzzer-scheduled,
/// unhooked) tick processes 0 and cycles it back through the network, so the observation
/// waits for that tick; conversely the tick can fire either between the scripted releases
/// of 1 and 2 or only after both, and exhaustive mode must explore both interleavings.
#[test]
fn scripted_exhaustive_ticks_interleave_around_observation_cycle() {
    use crate::networking::TCP;

    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let node2 = flow.process::<()>();
    let ordering: OrderingHook<u32, Unbounded> = flow.sim_hook();

    let (in_send, input) = node.sim_input::<u32, NoOrder, _>();

    let (complete_cycle_back, cycle_back) = node.forward_ref::<Stream<_, _, _, NoOrder>>();
    let ordered = input
        .merge_unordered(cycle_back)
        .assume_ordering::<TotalOrder>(nondet!(
            /// scripted
            hook = ordering
        ));

    let tick_outputs = sliced! {
        let b = use::batch(
            ordered.clone(),
            nondet!(/** fuzzed: the tick schedule is explored exhaustively */)
        );
        (b.clone(), b.collect_vec().into_stream())
    };
    let (cycle_src, batches) = tick_outputs;
    complete_cycle_back.complete(
        cycle_src
            .map(q!(|v| v + 1))
            .filter(q!(|v| *v == 1))
            .send(&node2, TCP.fail_stop().bincode())
            .send(&node, TCP.fail_stop().bincode()),
    );
    let batches_recv = batches.sim_output();
    let out_recv = ordered.sim_output();

    let mut saw_tick_between_releases = false;
    let mut saw_tick_after_both_releases = false;
    flow.sim().exhaustive(async || {
        in_send.send_many_unordered([0, 2]);

        // 1 does not exist yet: it is 0 cycled back through the tick, so this decision
        // suspends until the fuzzer-scheduled tick has fired — and it must beat the
        // already-buffered 2.
        ordering.next(0).await;
        ordering.next(1).await;
        ordering.next(2).await;

        let out: Vec<u32> = out_recv.collect().await;
        assert_eq!(out, [0, 1, 2]);

        let batches: Vec<Vec<u32>> = batches_recv.collect().await;
        assert_eq!(batches.first().unwrap(), &[0]);
        if batches.contains(&vec![1]) {
            saw_tick_between_releases = true;
        }
        if batches.contains(&vec![1, 2]) {
            saw_tick_after_both_releases = true;
        }
    });

    assert!(
        saw_tick_between_releases,
        "no instance ran the tick between the scripted releases of 1 and 2"
    );
    assert!(
        saw_tick_after_both_releases,
        "no instance deferred the tick until after both scripted releases"
    );
}

/// A top-level `assume_ordering` (outside any tick) is scripted as a standalone scheduler
/// action: each `next(value)` decision releases exactly the one named buffered element,
/// and the scripted order is what flows downstream.
#[test]
fn scripted_top_level_ordering_is_a_scheduler_action() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let ordering: OrderingHook<u32, Unbounded> = flow.sim_hook();
    let (input_send, input) = node.sim_input::<_, NoOrder, _>();
    let output = input
        .assume_ordering::<TotalOrder>(nondet!(
            /// scripted
            hook = ordering
        ))
        .sim_output();

    flow.sim().deterministic(async || {
        input_send.send_many_unordered([1, 2, 3]);
        ordering.next(2).await;
        ordering.next(1).await;
        ordering.next(3).await;
        output.assert_yields_only([2, 1, 3]).await;
    });
}

/// Two scripted `assume_ordering` hooks chained at the same top-level location (the
/// second reached via `weaken_ordering`) are independent scheduler actions: running one
/// hook's scripted decision must not touch the other hook, which has no queued decision
/// (its input has not even been produced yet when the first decision runs).
///
/// Each top-level hook is its own observation, so running one hook's decision never
/// touches a co-located sibling (which would otherwise hit the `implicit()` invariant
/// abort, since a top-level hook has no forced behavior). The remaining input buffered at
/// `first` while `second`'s group is outstanding is declared with `pause()`, per the
/// ordinary waiting-group rules.
#[test]
fn scripted_chained_top_level_orderings_run_independently() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let first: OrderingHook<u32> = flow.sim_hook();
    let second: OrderingHook<u32> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<_, NoOrder, _>();
    let output = input
        .assume_ordering::<TotalOrder>(nondet!(
            /// scripted
            hook = first
        ))
        .weaken_ordering::<NoOrder>()
        .assume_ordering::<TotalOrder>(nondet!(
            /// scripted
            hook = second
        ))
        .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many_unordered([1, 2]);
        first.next(2).await; // the second hook has no input and no decision here
        // While `second`'s group waits for 2 to reach it, `first` still holds 1 with no
        // decision; buffering it across those boundaries is declared like any other.
        first.pause();
        second.next(2).await;
        first.next(1).await; // installing implicitly resumes `first`
        second.next(1).await;
        output.assert_yields_only([2, 1]).await;
    });
}

/// A paused scripted hook co-located with an unscripted (fuzzed) hook is left untouched
/// when the scheduler resolves the sibling: the pause declares the scripted hook's
/// buffered input, and only the sibling releases.
///
/// With per-hook observations, the fuzzer resolving the unscripted hook is an action on
/// that hook alone; the co-located scripted hook (which has no decision, only a declared
/// pause) is a separate observation that simply is not runnable.
#[test]
fn scripted_paused_hook_untouched_when_colocated_fuzzed_hook_releases() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let scripted: OrderingHook<u32> = flow.sim_hook();
    let (s_send, s_in) = node.sim_input::<_, NoOrder, _>();
    let (u_send, u_in) = node.sim_input::<u32, NoOrder, ExactlyOnce>();
    let s_out = s_in
        .assume_ordering::<TotalOrder>(nondet!(
            /// scripted
            hook = scripted
        ))
        .sim_output();
    let u_out = u_in
        .assume_ordering::<TotalOrder>(nondet!(/** fuzzed */))
        .sim_output();

    flow.sim().exhaustive(async || {
        s_send.send_many_unordered([1u32]);
        u_send.send_many_unordered([10u32]);

        scripted.pause(); // the scripted stream's input is deliberately withheld for now
        u_out.assert_yields([10]).await; // resolving the sibling must not touch the pause

        scripted.next(1).await;
        s_out.assert_yields_only([1]).await;
    });
}

/// An in-tick `assume_ordering` is scripted with a single `order` decision supplying a
/// complete permutation of the tick's input, and that decision joins the same script
/// group as the batch decision feeding the tick (one execution consumes both together).
#[test]
fn scripted_inline_ordering_joins_tick_group() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<u32, NoOrder> = flow.sim_hook();
    let ordering: OrderingHook<u32, Bounded> = flow.sim_hook();
    let (input_send, input) = node.sim_input::<_, NoOrder, _>();
    let output = sliced! {
        let b = use::batch(input, nondet!(/** scripted */ hook = batch_hook));
        b.assume_ordering::<TotalOrder>(nondet!(/** scripted */ hook = ordering))
    }
    .sim_output();

    flow.sim().deterministic(async || {
        input_send.send_many_unordered([1, 2, 3]);
        batch_hook.release_values([1, 2, 3]).await;
        ordering.order([3, 1, 2]).await;
        output.assert_yields_only([3, 1, 2]).await;
    });
}

/// An in-tick ordering over two or more elements is a genuine choice: releasing a batch
/// into the tick without scripting the ordering fails the tick, rather than falling back
/// to some arbitrary order the test never chose.
#[test]
#[should_panic(expected = "scripted hook has buffered input but no decision")]
fn scripted_inline_ordering_missing_decision_panics_during_tick() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<u32, NoOrder> = flow.sim_hook();
    let ordering: OrderingHook<u32, Bounded> = flow.sim_hook();
    let (input_send, input) = node.sim_input::<_, NoOrder, _>();
    let _output = sliced! {
        let b = use::batch(input, nondet!(/** scripted */ hook = batch_hook));
        b.assume_ordering::<TotalOrder>(nondet!(/** scripted */ hook = ordering))
    }
    .sim_output();

    flow.sim().deterministic(async || {
        input_send.send_many_unordered([1, 2]);
        batch_hook.release_values([1, 2]).await;
    });
}

/// An in-tick commutative fold is simulated through an inline shuffle of its batch, and
/// the ordering hook on the `manual_proof!` scripts that shuffle: the decision joins the
/// same tick group as the batch decision, and must order the complete tick-local input.
#[test]
fn scripted_in_tick_fold_commutative_hook_orders_batch() {
    use crate::properties::manual_proof;

    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<u32, NoOrder> = flow.sim_hook();
    let ordering: OrderingHook<u32, Bounded> = flow.sim_hook();
    let (input_send, input) = node.sim_input::<_, NoOrder, _>();
    let output = sliced! {
        let b = use::batch(input, nondet!(/** scripted */ hook = batch_hook));
        b.fold(
            q!(|| Vec::new()),
            q!(
                |acc, v| acc.push(v),
                // Deliberately not commutative: the scripted order is observable in the
                // accumulated Vec, demonstrating that the proof is not trusted.
                commutative = manual_proof!(
                    /// scripted by the test
                    hook = ordering
                )
            ),
        )
        .into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        input_send.send_many_unordered([1, 2, 3]);
        batch_hook.release_values([1, 2, 3]).await;
        ordering.order([2, 3, 1]).await;
        output.assert_yields_only([vec![2, 3, 1]]).await;
    });
}

/// A counter service with a `batch` that groups incoming
/// read requests, and a `snapshot` that picks which version of the count each batch of
/// reads observes.
///
/// # Non-Determinism
/// - `nondet_batch`: how read requests are batched is observable in responses
/// - `nondet_snapshot`: reads may observe any version of the count
fn counter_service<'a>(
    increments: Stream<u64, Process<'a>>,
    get_requests: Stream<u32, Process<'a>>,
    nondet_batch: NonDet<Option<BatchHook<u32>>>,
    nondet_snapshot: NonDet<Option<SnapshotHook<u64>>>,
) -> Stream<(u32, u64), Process<'a>, Unbounded, TotalOrder> {
    let current_count: Singleton<u64, _, _> = increments.fold(q!(|| 0), q!(|acc, v| *acc += v));

    sliced! {
        let request_batch = use::batch(get_requests, nondet_batch);
        let count_snapshot = use::snapshot(current_count, nondet_snapshot);

        request_batch.cross_singleton(count_snapshot)
    }
}

struct CounterSim {
    inc_send: SimSender<u64, TotalOrder, ExactlyOnce>,
    get_send: SimSender<u32, TotalOrder, ExactlyOnce>,
    out: SimReceiver<(u32, u64), TotalOrder, ExactlyOnce>,
    batch_hook: BatchHook<u32>,
    snapshot_hook: SnapshotHook<u64>,
    flow: FlowBuilder<'static>,
}

fn counter_sim() -> CounterSim {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<u32> = flow.sim_hook();
    let snapshot_hook: SnapshotHook<u64> = flow.sim_hook();

    let (inc_send, increments) = node.sim_input();
    let (get_send, get_requests) = node.sim_input();

    let out = counter_service(
        increments,
        get_requests,
        nondet!(
            /// scripted by the test
            hook = batch_hook
        ),
        nondet!(
            /// scripted by the test
            hook = snapshot_hook
        ),
    )
    .sim_output();

    CounterSim {
        inc_send,
        get_send,
        out,
        batch_hook,
        snapshot_hook,
        flow,
    }
}

/// A read request arrives between
/// two increments, and the service reveals the state after the first increment.
#[test]
fn scripted_counter_reveals_intermediate_state() {
    let CounterSim {
        inc_send,
        get_send,
        out,
        batch_hook,
        snapshot_hook,
        flow,
    } = counter_sim();

    flow.sim().deterministic(async || {
        inc_send.send_many([1, 1]);
        get_send.send(0);

        snapshot_hook.reveal(1u64).await; // the batch observes count = 1 (not the latest, 2!)
        batch_hook.release(1).await; // ...and contains exactly the one read request

        // The unrevealed version 2 stays buffered at the snapshot; holding data past a
        // point where the operator could have fired requires an explicit declaration
        // (otherwise the boundary scan reports the forgotten version).
        snapshot_hook.pause();

        out.assert_yields_only([(0, 1u64)]).await;
    });
}

/// A two-group script with two successive executions of the
/// same tick, each pairing a revealed count with one released request. `reveal(3)` skips
/// over the unobserved version 2.
#[test]
fn scripted_counter_two_tick_executions() {
    let CounterSim {
        inc_send,
        get_send,
        out,
        batch_hook,
        snapshot_hook,
        flow,
    } = counter_sim();

    flow.sim().deterministic(async || {
        inc_send.send_many([1, 1, 1]);
        get_send.send_many([7, 8]);

        snapshot_hook.reveal(1u64).await; // 1st execution: reveal count = 1
        batch_hook.release(1).await; // 1st execution: get 7 → (7, 1)   (same group: no waiting)

        snapshot_hook.reveal(3u64).await; // 2nd execution: reveal count = 3 — suspends until
        batch_hook.release(1).await; // the 1st execution has actually run

        out.assert_yields_only([(7, 1u64), (8, 3u64)]).await;
    });
}

/// A struct of handles created in one `flow.sim_hook()` call. `Option` fields make the
/// struct usable as a composite hook payload too (its `Default` is "no hooks").
#[derive(Clone, Copy, Default)]
struct CounterHooks {
    batch: Option<BatchHook<u32>>,
    snapshot: Option<SnapshotHook<u64>>,
}

impl SimHook for CounterHooks {
    fn create(next_id: &mut dyn FnMut() -> usize) -> Self {
        CounterHooks {
            batch: SimHook::create(next_id),
            snapshot: SimHook::create(next_id),
        }
    }
}

/// A struct of handles implementing `SimHook` is created in one `flow.sim_hook()`
/// call, and its fields bind and script exactly like individually created handles.
#[test]
fn scripted_hook_bundle() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let hooks: CounterHooks = flow.sim_hook();

    let (inc_send, increments) = node.sim_input();
    let (get_send, get_requests) = node.sim_input();

    let out = counter_service(
        increments,
        get_requests,
        nondet!(
            /// scripted
            hook = hooks.batch
        ),
        nondet!(
            /// scripted
            hook = hooks.snapshot
        ),
    )
    .sim_output();

    flow.sim().deterministic(async || {
        inc_send.send(5);
        get_send.send(0);

        hooks.snapshot.unwrap().reveal(5u64).await;
        hooks.batch.unwrap().release(1).await;

        out.assert_yields_only([(0, 5u64)]).await;
    });
}

/// A single scripted batch feeding a per-tick fold, used by many tests below.
///
/// # Non-Determinism
/// - `nondet_batch`: how the input is batched determines the per-tick sums
fn scripted_batch_sum<'a>(
    input: Stream<i32, Process<'a>>,
    nondet_batch: NonDet<Option<BatchHook<i32>>>,
) -> Stream<i32, Process<'a>> {
    sliced! {
        let batch = use::batch(input, nondet_batch);
        batch.fold(q!(|| 0), q!(|acc, v| *acc += v)).into_stream()
    }
}

/// A *forgotten* hook — buffered input, no decision, no hold — is
/// confronted at the first scheduling boundary, not silently hidden or left to chance.
/// Without this, "no more output arrives" below would pass for exactly the wrong reason.
#[test]
#[should_panic(expected = "scripted hook has buffered input but no decision")]
fn scripted_forgotten_hook_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<i32> = flow.sim_hook();

    let (in_send, input) = node.sim_input();
    let out = scripted_batch_sum(
        input,
        nondet!(
            /// scripted
            hook = batch_hook
        ),
    )
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([1, 2]);
        // The test "moves on" without ever scripting the batch: the boundary scan panics
        // instead of letting this assertion succeed vacuously.
        out.assert_no_more().await;
    });
}

/// The *partial* version of the forgotten-hook failure — a hook scripted *too
/// late*, with data sitting buffered through other steps — requires an explicit `pause()`
/// declaration: increments flow while reads stay buffered.
#[test]
fn scripted_pause_declares_buffering() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<u32> = flow.sim_hook();

    let (get_send, get_requests) = node.sim_input();
    let (inc_send, increments) = node.sim_input::<u64, TotalOrder, ExactlyOnce>();

    let reads_out = sliced! {
        let request_batch = use::batch(get_requests, nondet!(/** scripted */ hook = batch_hook));
        request_batch.count().into_stream()
    }
    .sim_output();
    let incs_out = increments.sim_output();

    flow.sim().deterministic(async || {
        batch_hook.pause();
        get_send.send_many([7, 8]); // reads pile up at the paused batch
        inc_send.send_many([1, 1, 1]);
        incs_out.assert_yields([1u64, 1, 1]).await; // increments flow while reads stay buffered
        batch_hook.release(2).await; // resuming implicitly; both reads in one batch
        reads_out.assert_yields_only([2usize]).await;
    });
}

/// `pause_while` brackets a buffering phase, resuming even if the body panics.
#[test]
fn scripted_pause_while_brackets_buffering() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<u32> = flow.sim_hook();

    let (get_send, get_requests) = node.sim_input();
    let (inc_send, increments) = node.sim_input::<u64, TotalOrder, ExactlyOnce>();

    let reads_out = sliced! {
        let request_batch = use::batch(get_requests, nondet!(/** scripted */ hook = batch_hook));
        request_batch.count().into_stream()
    }
    .sim_output();
    let incs_out = increments.sim_output();

    flow.sim().deterministic(async || {
        batch_hook
            .pause_while(async {
                get_send.send_many([7, 8]);
                inc_send.send_many([1, 1]);
                incs_out.assert_yields([1u64, 1]).await;
            })
            .await;
        batch_hook.release(2).await;
        reads_out.assert_yields_only([2usize]).await;
    });
}

/// `auto_pause` makes buffering the standing rule — missed steps silently hold
/// (deliberately opting out of the forgotten-hook protection), and each scripted decision
/// acts once before the hold is re-established.
#[test]
fn scripted_auto_pause_holds_after_each_decision() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<i32> = flow.sim_hook();

    let (in_send, input) = node.sim_input();
    let out = scripted_batch_sum(
        input,
        nondet!(
            /// scripted
            hook = batch_hook
        ),
    )
    .sim_output();

    flow.sim().deterministic(async || {
        batch_hook.auto_pause(); // this operator acts only when the script says so
        in_send.send_many([1, 2, 4]);
        batch_hook.release(2).await; // acts once, then is held again automatically
        // The remaining element (4) stays buffered with no declaration needed here.
        out.assert_yields_only([3]).await;
    });
}

/// `pause_until_count` is a declared synchronization point — the hook itself
/// completes the wait once the watermark is reached.
#[test]
fn scripted_pause_until_count() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<i32> = flow.sim_hook();

    let (in_send, input) = node.sim_input();
    let out = scripted_batch_sum(
        input,
        nondet!(
            /// scripted
            hook = batch_hook
        ),
    )
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([1, 2, 4]);
        batch_hook.pause_until_count(3).await; // wait until all 3 requests reach the batch
        batch_hook.release(3).await;
        out.assert_yields_only([7]).await;
    });
}

/// A `pause_until_count` watermark that can never be reached is reported at the
/// suspended line rather than hanging.
#[test]
#[should_panic(expected = "pause_until_count(3) can never be satisfied")]
fn scripted_pause_until_count_never_satisfied() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<i32> = flow.sim_hook();

    let (in_send, input) = node.sim_input();
    let _out = scripted_batch_sum(
        input,
        nondet!(
            /// scripted
            hook = batch_hook
        ),
    )
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([1, 2]);
        batch_hook.pause_until_count(3).await;
    });
}

/// A `pause_until` wait is a script barrier, like an output await: while an earlier
/// decision group is unconsumed it must not resolve, and when that group is stuck, the
/// wait reports the stuck group as the root cause instead of blaming its own predicate
/// (which only failed *because* the script is stuck).
#[test]
#[should_panic(expected = "a scripted decision can never be satisfied")]
fn scripted_pause_until_reports_stuck_prior_group() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let stuck_hook: BatchHook<i32> = flow.sim_hook();
    let pause_hook: BatchHook<i32> = flow.sim_hook();

    let (stuck_send, stuck_input) = node.sim_input();
    let (pause_send, pause_input) = node.sim_input();
    let _stuck_out = scripted_batch_sum(
        stuck_input,
        nondet!(
            /// scripted
            hook = stuck_hook
        ),
    )
    .sim_output();
    let _pause_out = scripted_batch_sum(
        pause_input,
        nondet!(
            /// scripted
            hook = pause_hook
        ),
    )
    .sim_output();

    flow.sim().deterministic(async || {
        stuck_send.send_many([1, 2]);
        pause_send.send(10);
        stuck_hook.release(3).await; // only two elements will ever arrive
        // Both the barrier and the predicate are unsatisfiable here, but the stuck
        // `release(3)` is the root cause and must be the reported error.
        pause_hook.pause_until_count(2).await;
    });
}

/// The barrier is also load-bearing for soundness, not just error attribution: a
/// `pause_until` predicate reads the hook's *current* buffer, which still contains the
/// elements an unconsumed queued decision is about to consume. Here `release_values([1, 2])`
/// consumes both seeds and the cycle produces only a *single* element back, so
/// `pause_until_count(2)` can never be satisfied by any state the script actually
/// reaches — the wait must be reported as unsatisfiable. Without the barrier, the wait
/// would resolve against the two buffered seeds (the very state the queued decision is
/// about to consume), silently accepting a script whose synchronization belief is wrong.
#[test]
#[should_panic(expected = "pause_until_count(2) can never be satisfied")]
fn scripted_pause_until_cannot_be_satisfied_by_the_state_its_own_decision_consumes() {
    use crate::networking::TCP;

    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let node2 = flow.process::<()>();
    let batch_hook: BatchHook<u32, NoOrder> = flow.sim_hook();

    let (in_send, input) = node.sim_input::<u32, NoOrder, _>();

    let (complete_cycle_back, cycle_back) = node.forward_ref::<Stream<_, _, _, NoOrder>>();
    let merged = input.merge_unordered(cycle_back);

    let released = sliced! {
        let batch = use::batch(merged, nondet!(/** scripted */ hook = batch_hook));
        batch
    };
    // Only seed 1 cycles back, as a single element.
    complete_cycle_back.complete(
        released
            .clone()
            .filter(q!(|v| *v == 1))
            .map(q!(|v| v + 100))
            .send(&node2, TCP.fail_stop().bincode())
            .send(&node, TCP.fail_stop().bincode()),
    );
    let _out = released.sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many_unordered([1, 2]);
        batch_hook.release_values([1, 2]).await; // consumes both seeds; cycles back only 101
        // The post-release buffer only ever holds {101}: this must fail as
        // unsatisfiable, not resolve against the pre-release seeds {1, 2}.
        batch_hook.pause_until_count(2).await;
    });
}

/// A decision may be scripted before its data has propagated (or even been
/// sent) — the tick fires at the first moment the decision can be honored in full. The
/// test never needs to synchronize with internal propagation before scripting.
#[test]
fn scripted_decision_before_data_exists() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<i32> = flow.sim_hook();

    let (in_send, input) = node.sim_input();
    let out = scripted_batch_sum(
        input,
        nondet!(
            /// scripted
            hook = batch_hook
        ),
    )
    .sim_output();

    flow.sim().deterministic(async || {
        batch_hook.release(2).await; // scripted before any data exists
        in_send.send_many([1, 2]);
        out.assert_yields_only([3]).await;
    });
}

/// An output await is a group barrier: it cannot complete while an installed decision can
/// never be honored, and reports that stuck decision once the simulation is quiescent.
#[test]
#[should_panic(expected = "can never be satisfied")]
fn scripted_output_wait_panics_when_decision_is_impossible() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<i32> = flow.sim_hook();

    let (in_send, input) = node.sim_input();
    let out = scripted_batch_sum(
        input,
        nondet!(
            /// scripted
            hook = batch_hook
        ),
    )
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([1, 2]);
        batch_hook.release(3).await; // only two elements will ever arrive
        out.next().await; // cannot pass the unconsumed scripted group
    });
}

/// Test-body completion is a final script barrier: a last decision is driven through its
/// tick even when the test does not await output afterward.
#[test]
fn scripted_final_decision_is_consumed() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<i32> = flow.sim_hook();

    let (in_send, input) = node.sim_input();
    let _out = scripted_batch_sum(
        input,
        nondet!(
            /// scripted
            hook = batch_hook
        ),
    )
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([1, 2]);
        batch_hook.release_values([1, 2]).await;
        // No output await: returning from the body still waits for this decision to run.
    });
}

/// If a final decision cannot be consumed, test-body completion reports it instead of
/// silently abandoning the pending script.
#[test]
#[should_panic(expected = "a scripted decision can never be satisfied")]
fn scripted_impossible_final_decision_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<i32> = flow.sim_hook();

    let (in_send, input) = node.sim_input();
    let _out = scripted_batch_sum(
        input,
        nondet!(
            /// scripted
            hook = batch_hook
        ),
    )
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([1, 2]);
        batch_hook.release(3).await;
        // No later await: completion itself must confront the impossible decision.
    });
}

/// A later-group decision cannot skip past an earlier decision that can never be honored.
/// The first decision installs immediately; the second decision targets the same hook again,
/// so its `.await` is a group barrier and reports the stuck first group at quiescence.
#[test]
#[should_panic(expected = "a previously scripted decision can never be satisfied")]
fn scripted_later_group_panics_when_prior_decision_is_impossible() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<i32> = flow.sim_hook();

    let (in_send, input) = node.sim_input();
    let _out = scripted_batch_sum(
        input,
        nondet!(
            /// scripted
            hook = batch_hook
        ),
    )
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([1, 2]);
        batch_hook.release(3).await; // first group: only two elements will ever arrive
        batch_hook.release_empty().await; // second group: cannot pass the stuck first group
    });
}

/// `reveal(value)` is a combined assertion and release. If the versions the state
/// passes through never match, the mis-synchronization fails loudly at the script (with
/// the buffered versions in the message), not three assertions later.
#[test]
#[should_panic(expected = "can never be satisfied")]
fn scripted_reveal_mismatch_panics() {
    let CounterSim {
        inc_send,
        get_send,
        out,
        batch_hook,
        snapshot_hook,
        flow,
    } = counter_sim();

    flow.sim().deterministic(async || {
        inc_send.send_many([1, 1]);
        get_send.send(0);

        snapshot_hook.reveal(5u64).await; // the count only ever passes through 1 and 2
        batch_hook.release(1).await;
        out.next().await;
    });
}

/// Scripting a decision on a handle that was never bound to an operator panics at
/// that call (creating a handle without binding it is allowed, for partially-used bundles).
#[test]
#[should_panic(expected = "not bound to any operator")]
fn scripted_unbound_handle_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let bound: BatchHook<i32> = flow.sim_hook();
    let unbound: BatchHook<i32> = flow.sim_hook(); // created but never attached

    let (in_send, input) = node.sim_input();
    let out = scripted_batch_sum(
        input,
        nondet!(
            /// scripted
            hook = bound
        ),
    )
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send(1);
        unbound.release(1).await;
        out.next().await;
    });
}

/// Binding the same handle to two different operators is an error at flow build
/// time, reported with both operator locations.
#[test]
#[should_panic(expected = "bound to two different operators")]
fn scripted_double_bind_panics_at_build() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<i32> = flow.sim_hook();

    let (_in_send, input) = node.sim_input::<i32, TotalOrder, ExactlyOnce>();
    let (_in_send2, input2) = node.sim_input::<i32, TotalOrder, ExactlyOnce>();

    let _out = scripted_batch_sum(
        input,
        nondet!(
            /// scripted
            hook = batch_hook
        ),
    )
    .sim_output();
    let _out2 = scripted_batch_sum(
        input2,
        nondet!(
            /// scripted
            hook = batch_hook
        ),
    )
    .sim_output();

    flow.sim().deterministic(async || {});
}

/// In deterministic mode, an unhooked unsafe operator that receives meaningful
/// input panics, naming the operator — silently substituting some fixed behavior would
/// fake coverage. This is also what happens when a program change introduces a *new*
/// unsafe operator under an existing deterministic test.
#[test]
#[should_panic(expected = "not bound to a sim hook")]
fn deterministic_unhooked_operator_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();

    let (in_send, input) = node.sim_input();
    let out = sliced! {
        let batch = use::batch(input, nondet!(/** unhooked! */));
        batch.fold(q!(|| 0), q!(|acc, v: i32| *acc += v)).into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([1, 2]);
        out.next().await;
    });
}

/// `release_all` is well-defined in deterministic mode — ticks
/// fire only after async propagation has fully quiesced, so "everything that has arrived"
/// is exactly the set causally available at this point in the script.
#[test]
fn scripted_release_all_deterministic() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<i32> = flow.sim_hook();

    let (in_send, input) = node.sim_input();
    let out = scripted_batch_sum(
        input,
        nondet!(
            /// scripted
            hook = batch_hook
        ),
    )
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([1, 2, 4]);
        batch_hook.release_all().await;
        out.assert_yields_only([7]).await;
    });
}

/// On ordered streams, `release_values` both asserts and releases the exact next prefix.
/// A matching but incomplete prefix waits until all expected values have arrived.
#[test]
fn scripted_release_values_ordered() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<i32> = flow.sim_hook();

    let (in_send, input) = node.sim_input();
    let out = sliced! {
        let batch = use::batch(input, nondet!(/** scripted */ hook = batch_hook));
        batch
    }
    .sim_output();

    flow.sim().deterministic(async || {
        batch_hook.release_values([10, 20]).await;
        in_send.send_many([10, 20, 30]);
        batch_hook.pause(); // 30 deliberately stays buffered
        out.assert_yields_only([10, 20]).await;
    });
}

/// An ordered value decision fails as soon as an available prefix value differs from the
/// script rather than waiting forever for an impossible sequence.
#[test]
#[should_panic(expected = "did not match the expected value")]
fn scripted_release_values_ordered_mismatch_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<i32> = flow.sim_hook();

    let (in_send, input) = node.sim_input();
    let out = sliced! {
        let batch = use::batch(input, nondet!(/** scripted */ hook = batch_hook));
        batch
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([10, 99]);
        batch_hook.release_values([10, 20]).await;
        out.next().await;
    });
}

/// On unordered streams, batch *contents* (not just counts) are a choice —
/// `release_values` selects a value multiset independently of incidental buffer order.
#[test]
fn scripted_release_values_unordered() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<i32, NoOrder> = flow.sim_hook();

    let (in_send, input) = node.sim_input::<i32, NoOrder, ExactlyOnce>();
    let out = sliced! {
        let batch = use::batch(input, nondet!(/** scripted */ hook = batch_hook));
        batch
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many_unordered([10, 20, 40, 10]);
        batch_hook.release_values([40, 10, 10]).await; // leave only 20 buffered
        batch_hook.pause(); // 20 deliberately stays buffered
        out.assert_yields_only_unordered([40, 10, 10]).await;
    });
}

/// `keep()` re-observes the previously revealed version even while newer versions
/// are buffered, and `reveal_latest()` catches up to the newest version.
#[test]
fn scripted_snapshot_keep_and_reveal_latest() {
    let CounterSim {
        inc_send,
        get_send,
        out,
        batch_hook,
        snapshot_hook,
        flow,
    } = counter_sim();

    flow.sim().deterministic(async || {
        inc_send.send_many([1, 1, 1]);
        get_send.send_many([7, 8, 9]);

        snapshot_hook.reveal(1u64).await; // 1st execution observes count = 1
        batch_hook.release(1).await;

        snapshot_hook.keep().await; // 2nd execution re-observes count = 1
        batch_hook.release(1).await;

        snapshot_hook.reveal_latest().await; // 3rd execution catches up to count = 3
        batch_hook.release(1).await;

        out.assert_yields_only([(7, 1u64), (8, 1u64), (9, 3u64)])
            .await;
    });
}

/// The only implicit behaviors are the *only-possibility* ones. A scripted hook with an
/// empty buffer contributes an empty batch when its tick runs for another hook —
/// requiring the test to write `release_empty()` for every such execution would be pure
/// noise.
#[test]
fn scripted_implicit_empty_batch() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let first_hook: BatchHook<i32> = flow.sim_hook();
    let second_hook: BatchHook<i32> = flow.sim_hook();

    let (in1_send, in1) = node.sim_input();
    let (_in2_send, in2) = node.sim_input::<i32, TotalOrder, ExactlyOnce>();

    let out = sliced! {
        let batch1 = use::batch(in1, nondet!(/** scripted */ hook = first_hook));
        let batch2 = use::batch(in2, nondet!(/** scripted */ hook = second_hook));
        batch1.chain(batch2).fold(q!(|| 0), q!(|acc, v| *acc += v)).into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in1_send.send_many([1, 2]);
        // Only batch1 is scripted; batch2 has an empty buffer, so contributing an empty
        // batch is the only thing it could possibly do (no `release_empty()` needed).
        first_hook.release(2).await;
        out.assert_yields_only([3]).await;
    });
}

/// A group in which no decision can trigger its tick can never make the tick runnable.
/// The simulator reports the unconsumable group instead of executing an empty tick or
/// silently finishing.
#[test]
#[should_panic(expected = "none of the scripted decisions in this group can trigger their tick")]
fn scripted_group_with_no_triggering_decision_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let first_hook: BatchHook<i32> = flow.sim_hook();
    let second_hook: BatchHook<i32> = flow.sim_hook();

    let (_first_send, first_input) = node.sim_input();
    let (_second_send, second_input) = node.sim_input();
    let _out = sliced! {
        let first_batch = use::batch(first_input, nondet!(/** scripted */ hook = first_hook));
        let second_batch = use::batch(second_input, nondet!(/** scripted */ hook = second_hook));
        first_batch.chain(second_batch)
    }
    .sim_output();

    flow.sim().deterministic(async || {
        first_hook.release_empty().await;
        second_hook.release_empty().await;
    });
}

/// When a tick mixes a scripted input with an unscripted one, a group of non-triggering
/// decisions cannot be reported eagerly: data could still arrive at the unscripted input
/// and trigger the tick. If no such data ever arrives, the simulation quiesces with the
/// group still pending, and the failure surfaces at the suspended output await with the
/// cannot-trigger error style (rather than the "can never be satisfied" style, which is
/// reserved for decisions waiting on input that can never arrive).
#[test]
#[should_panic(expected = "none of the tick's hooks can trigger it")]
fn scripted_empty_decision_with_idle_unscripted_sibling_reports_stuck_tick() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let scripted_hook: BatchHook<i32> = flow.sim_hook();

    let (scripted_send, scripted_input) = node.sim_input();
    let (_unscripted_send, unscripted_input) = node.sim_input();
    let out = sliced! {
        let scripted_batch = use::batch(scripted_input, nondet!(/** scripted */ hook = scripted_hook));
        let unscripted_batch = use::batch(unscripted_input, nondet!(/** never fed */));
        scripted_batch.chain(unscripted_batch)
    }
    .sim_output();

    flow.sim().deterministic(async || {
        scripted_send.send(1);
        scripted_hook.release_empty().await;
        // The empty release cannot trigger the tick, and the unscripted input never
        // receives data, so this await can only end in the stuck-group error.
        out.next().await;
    });
}

/// Groups spanning two different ticks are executed in script order, with the
/// second tick's decision waiting for data that only exists once the first tick has run.
#[test]
fn scripted_groups_across_ticks() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let first_hook: BatchHook<i32> = flow.sim_hook();
    let second_hook: BatchHook<i32> = flow.sim_hook();

    let (in_send, input) = node.sim_input();
    let stage1 = scripted_batch_sum(
        input,
        nondet!(
            /// scripted
            hook = first_hook
        ),
    );
    let out = scripted_batch_sum(
        stage1,
        nondet!(
            /// scripted
            hook = second_hook
        ),
    )
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([1, 2]);
        first_hook.release(2).await; // 1st tick: sum = 3
        second_hook.release(1).await; // 2nd tick: waits for the 3 produced by the 1st
        out.assert_yields_only([3]).await;
    });
}

/// Scripting tick B's decision while tick A's group is still outstanding must not shield
/// B's hook from the boundary scan: if B already has buffered input *before* A runs, that
/// input is buffered across a scheduling boundary with neither a decision nor an explicit
/// pause, and the forgotten-hook error must fire.
#[test]
#[should_panic(expected = "scripted hook has buffered input but no decision")]
fn scripted_waiting_group_does_not_shield_buffered_input() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let first_hook: BatchHook<i32> = flow.sim_hook();
    let second_hook: BatchHook<i32> = flow.sim_hook();

    let (first_send, first_input) = node.sim_input();
    let _first_out = scripted_batch_sum(
        first_input,
        nondet!(
            /// scripted
            hook = first_hook
        ),
    )
    .sim_output();
    let (second_send, second_input) = node.sim_input();
    let _second_out = scripted_batch_sum(
        second_input,
        nondet!(
            /// scripted
            hook = second_hook
        ),
    )
    .sim_output();

    flow.sim().deterministic(async || {
        first_send.send(1);
        second_send.send(10); // buffered at the second tick before the first tick runs
        first_hook.release(1).await;
        // Waits behind the first group while the second tick's input is already buffered:
        // that buffering must be declared with a pause, not silently exempted.
        second_hook.release(1).await;
    });
}

/// The consequential variant of
/// [`scripted_waiting_group_does_not_shield_buffered_input`]: tick A is *partially
/// unscripted* (a fuzzed batch fed by a network cycle from tick B), and tick B is pre-fed
/// before A's group is scripted. Script order is the schedule, so scripting A before B
/// forces A to execute before B — which means A's fuzzed hook can never observe B's
/// cycled-back value. If the waiting decision exempted B's pre-fed input from the
/// boundary scan (the old hold), that pruning of the search space would be *silent*.
/// Instead the developer is confronted and must decide explicitly: `pause()` B to accept
/// the exclusion, or script B first (see the companion test below) so the fuzzer can
/// explore A observing the cycled value.
#[test]
#[should_panic(expected = "scripted hook has buffered input but no decision")]
fn scripted_prefed_input_behind_waiting_group_confronts_schedule_pruning() {
    use crate::networking::TCP;

    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let node2 = flow.process::<()>();
    let a_hook: BatchHook<u32> = flow.sim_hook();
    let b_hook: BatchHook<u32> = flow.sim_hook();

    let (a_send, a_input) = node.sim_input::<u32, TotalOrder, _>();
    let (b_send, b_input) = node.sim_input::<u32, TotalOrder, _>();

    let (complete_cycle, cycled) = node.forward_ref::<Stream<_, _, _, NoOrder>>();
    let b_out = sliced! {
        let released = use::batch(b_input, nondet!(/** scripted */ hook = b_hook));
        released
    };
    complete_cycle.complete(
        b_out
            .map(q!(|v| v + 100))
            .send(&node2, TCP.fail_stop().bincode())
            .send(&node, TCP.fail_stop().bincode()),
    );

    let _a_out = sliced! {
        let scripted = use::batch(a_input, nondet!(/** scripted */ hook = a_hook));
        let fuzzed = use::batch(cycled, nondet!(/** fuzzed: whether A observes the cycle */));
        scripted.cross_singleton(fuzzed.count())
    }
    .sim_output();

    flow.sim().exhaustive(async || {
        b_send.send(10); // pre-fed at B before A's group is scripted
        a_send.send(1);
        a_hook.release(1).await;
        // Waits behind A's group; B's pre-fed 10 is buffered across A's execution without
        // a pause, silently excluding every schedule where A's fuzzed hook sees B's 110.
        b_hook.release(1).await;
    });
}

/// The companion to
/// [`scripted_prefed_input_behind_waiting_group_confronts_schedule_pruning`], using the
/// explicit resolution: `pause()` on B declares that its pre-fed input intentionally
/// waits behind A's group, accepting that A's fuzzed hook never observes the cycled value
/// (every instance yields exactly `(1, 0)`).
///
/// This also pins a load-bearing pause semantic: the pause is released only when the
/// queued decision *installs* — which happens strictly after the previous group has
/// executed — not when the decision is first scripted. If the wait released the pause
/// early, the boundary scan would confront B's buffered input mid-wait and this test
/// would panic.
#[test]
fn scripted_pause_spans_waiting_group_and_releases_on_install() {
    use crate::networking::TCP;

    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let node2 = flow.process::<()>();
    let a_hook: BatchHook<u32> = flow.sim_hook();
    let b_hook: BatchHook<u32> = flow.sim_hook();

    let (a_send, a_input) = node.sim_input::<u32, TotalOrder, _>();
    let (b_send, b_input) = node.sim_input::<u32, TotalOrder, _>();

    let (complete_cycle, cycled) = node.forward_ref::<Stream<_, _, _, NoOrder>>();
    let b_out = sliced! {
        let released = use::batch(b_input, nondet!(/** scripted */ hook = b_hook));
        released
    };
    complete_cycle.complete(
        b_out
            .map(q!(|v| v + 100))
            .send(&node2, TCP.fail_stop().bincode())
            .send(&node, TCP.fail_stop().bincode()),
    );

    let a_out = sliced! {
        let scripted = use::batch(a_input, nondet!(/** scripted */ hook = a_hook));
        let fuzzed = use::batch(cycled, nondet!(/** fuzzed: whether A observes the cycle */));
        scripted.cross_singleton(fuzzed.count())
    }
    .sim_output();

    flow.sim().exhaustive(async || {
        b_send.send(10);
        a_send.send(1);
        // Declares the exclusion the panic variant confronts: B's pre-fed input waits
        // behind A's group on purpose. The pause must hold through the entire wait below.
        b_hook.pause();
        a_hook.release(1).await;
        // Waits behind A's group; installing (after A has run) releases the pause.
        b_hook.release(1).await;

        // A always executed before B, so its fuzzed hook never saw the cycled 110: the
        // pruning is total, and *declared*.
        let outs: Vec<(u32, usize)> = a_out.collect().await;
        assert_eq!(outs, [(1, 0)]);
    });
}

/// A decision for a different tick also starts a new group and cannot pass an earlier
/// impossible group. The later tick could otherwise make progress independently, so this
/// specifically verifies the global script-order barrier across ticks.
#[test]
#[should_panic(expected = "a previously scripted decision can never be satisfied")]
fn scripted_different_tick_panics_when_prior_decision_is_impossible() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let stuck_hook: BatchHook<i32> = flow.sim_hook();
    let independent_hook: BatchHook<i32> = flow.sim_hook();

    let (stuck_send, stuck_input) = node.sim_input();
    let _stuck_out = scripted_batch_sum(
        stuck_input,
        nondet!(
            /// scripted
            hook = stuck_hook
        ),
    )
    .sim_output();
    let (_independent_send, independent_input) = node.sim_input();
    let _independent_out = scripted_batch_sum(
        independent_input,
        nondet!(
            /// scripted
            hook = independent_hook
        ),
    )
    .sim_output();

    flow.sim().deterministic(async || {
        stuck_send.send_many([1, 2]);
        stuck_hook.release(3).await; // first group can never be honored
        // The independent tick has no buffered input, so the boundary scan stays quiet;
        // the script-order barrier itself reports the stuck first group here.
        independent_hook.release(1).await; // different tick, but cannot pass the first group
    });
}

/// A component with several unsafe operators can expose them through a single
/// guard with a composite (tuple) hook payload, letting the caller hook some, all, or
/// none of them. The component splits the payload with `NonDet::take_hook` and attaches
/// each part to the operator it controls.
#[test]
fn scripted_composite_hook_payload() {
    fn two_stage_pipeline<'a>(
        input: Stream<i32, Process<'a>>,
        mut nondet_stages: NonDet<(Option<BatchHook<i32>>, Option<BatchHook<i32>>)>,
    ) -> Stream<i32, Process<'a>> {
        let (first_hook, second_hook) = nondet_stages.take_hook();
        let stage1 = sliced! {
            let batch = use::batch(input, nondet!(
                /// stage 1 batching
                hook = first_hook
            ));
            batch.fold(q!(|| 0), q!(|acc, v| *acc += v)).into_stream()
        };
        sliced! {
            let batch = use::batch(stage1, nondet!(
                /// stage 2 batching
                hook = second_hook
            ));
            batch.fold(q!(|| 0), q!(|acc, v| *acc += v)).into_stream()
        }
    }

    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let first_hook: BatchHook<i32> = flow.sim_hook();
    let second_hook: BatchHook<i32> = flow.sim_hook();

    let (in_send, input) = node.sim_input();
    // Both stages hooked through one guard; `(first_hook.into(), None)` would hook only
    // the first.
    let out = two_stage_pipeline(
        input,
        nondet!(
            /// scripted
            hook = (Some(first_hook), Some(second_hook))
        ),
    )
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([1, 2]);
        first_hook.release(2).await; // 1st stage: sum = 3
        second_hook.release(1).await; // 2nd stage: consumes the 3
        out.assert_yields_only([3]).await;
    });
}

/// A fully scripted program with exact decisions removes every dimension from the
/// search space — `exhaustive` explores exactly one execution.
#[test]
fn scripted_exact_script_single_execution() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<i32> = flow.sim_hook();

    let (in_send, input) = node.sim_input();
    let out = scripted_batch_sum(
        input,
        nondet!(
            /// scripted
            hook = batch_hook
        ),
    )
    .sim_output();

    let instances = flow.sim().exhaustive(async || {
        in_send.send_many([1, 2]);
        batch_hook.release(2).await;
        out.assert_yields([3]).await;
    });

    assert_eq!(instances, 1);
}

/// Scripting composes with fuzzing — the scripted hook is pinned (its batch is
/// identical in every instance) while the unhooked hook's dimension remains fully
/// explored by the exhaustive engine.
#[test]
fn scripted_hook_composes_with_fuzzing() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<i32> = flow.sim_hook();

    let (in1_send, in1) = node.sim_input();
    let (in2_send, in2) = node.sim_input::<i32, TotalOrder, ExactlyOnce>();

    let scripted_out = scripted_batch_sum(
        in1,
        nondet!(
            /// scripted
            hook = batch_hook
        ),
    )
    .sim_output();
    let fuzzed_out = sliced! {
        let batch = use::batch(in2, nondet!(/** fuzzed */));
        batch.fold(q!(|| 0), q!(|acc, v| *acc += v)).into_stream()
    }
    .sim_output();

    let mut saw_one_fuzzed_batch = false;
    let mut saw_split_fuzzed_batches = false;

    flow.sim().exhaustive(async || {
        in1_send.send_many([1, 2]);
        in2_send.send_many([10, 20]);

        batch_hook.release(2).await;
        // The scripted batch releases identical contents in every fuzz instance.
        scripted_out.assert_yields([3]).await;

        // The unhooked batch remains fully explored: drain whatever batching the engine
        // chose for it.
        let fuzzed: Vec<i32> = fuzzed_out.collect().await;
        match fuzzed.as_slice() {
            [30] => saw_one_fuzzed_batch = true,
            [10, 20] => saw_split_fuzzed_batches = true,
            other => panic!("unexpected fuzzed batching: {:?}", other),
        }
    });

    // The unhooked hook's dimension was genuinely explored around the pinned script.
    assert!(saw_one_fuzzed_batch, "never explored a single fuzzed batch");
    assert!(
        saw_split_fuzzed_batches,
        "never explored split fuzzed batches"
    );
}

/// With a `release_all` decision in the script, *when* the scripted tick fires
/// relative to the fuzzed ticks around it changes *what* it releases — so the wait for a
/// scripted execution is a genuinely free-running wait, and every legal placement of the
/// scripted execution among the fuzzed ones is explored (never forced to fire at the
/// earliest possible moment).
#[test]
fn scripted_release_all_placement_explored() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<i32> = flow.sim_hook();

    let (in_send, input) = node.sim_input();

    // A fuzzed tick produces per-batch sums that feed the scripted batch.
    let fuzzed_stage = sliced! {
        let batch = use::batch(input, nondet!(/** fuzzed */));
        batch.fold(q!(|| 0), q!(|acc, v| *acc += v)).into_stream()
    };
    let out = scripted_batch_sum(
        fuzzed_stage,
        nondet!(
            /// scripted
            hook = batch_hook
        ),
    )
    .sim_output();

    let mut saw_early_firing = false; // released before the fuzzed tick's second batch
    let mut saw_late_firing = false; // released everything the fuzzed tick produced

    flow.sim().exhaustive(async || {
        in_send.send_many([1, 2]);

        batch_hook.pause_until_count(1).await;
        batch_hook.release_all().await; // "whatever has arrived when the tick fires"
        let released_sum = out.next().await;
        batch_hook.pause(); // anything still in flight is deliberately left buffered

        match released_sum {
            1 => saw_early_firing = true,
            3 => saw_late_firing = true,
            other => panic!("unexpected release_all() contents summing to {}", other),
        }
    });

    assert!(
        saw_early_firing,
        "never explored the placement before the fuzzed tick's second batch"
    );
    assert!(
        saw_late_firing,
        "never explored the placement after all fuzzed batches"
    );
}

/// Which version `reveal_latest()` observes co-varies with the fuzzed schedule around
/// the scripted tick, so under exhaustive exploration every causally-possible observed
/// version is explored (while the paired exact `release(1)` stays pinned).
#[test]
fn scripted_reveal_latest_contents_explored() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<u32> = flow.sim_hook();
    let snapshot_hook: SnapshotHook<i32> = flow.sim_hook();

    let (in2_send, in2) = node.sim_input::<i32, TotalOrder, ExactlyOnce>();
    let (get_send, gets) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();

    // A fuzzed tick whose firings update the state the scripted snapshot observes.
    let t2_out = sliced! {
        let batch = use::batch(in2, nondet!(/** fuzzed */));
        batch.fold(q!(|| 0), q!(|acc, v| *acc += v)).into_stream()
    };
    let count_state = t2_out.fold(q!(|| 0), q!(|acc, v| *acc += v));

    let out = sliced! {
        let request_batch = use::batch(gets, nondet!(/** scripted */ hook = batch_hook));
        let snapshot = use::snapshot(count_state, nondet!(/** scripted */ hook = snapshot_hook));
        request_batch.cross_singleton(snapshot)
    }
    .sim_output();

    let mut saw_initial_version = false;
    let mut saw_final_version = false;

    flow.sim().exhaustive(async || {
        in2_send.send_many([1, 2]);
        get_send.send(7);

        snapshot_hook.reveal_latest().await; // "the newest version that has arrived"
        batch_hook.release(1).await; // exact: pinned in every instance

        let (get, observed) = out.next().await;
        assert_eq!(get, 7);
        // Versions produced by fuzzed firings after the observation stay deliberately
        // unobserved.
        snapshot_hook.pause();

        match observed {
            0 => saw_initial_version = true, // fired before any fuzzed batch
            1 => {}                          // between the fuzzed tick's two batches
            3 => saw_final_version = true,   // after everything
            other => panic!("unexpected observed version {}", other),
        }
    });

    assert!(
        saw_initial_version,
        "never explored the placement before the fuzzed tick fired"
    );
    assert!(
        saw_final_version,
        "never explored the placement after all fuzzed firings"
    );
}

/// An unscripted (fuzzed) tick T2 that feeds a scripted
/// hook H cannot slip data past the boundary scan — the exploration itself surfaces the
/// missed pairing as a loud panic, instead of T1's implicit behavior silently standing.
#[test]
#[should_panic(expected = "scripted hook has buffered input but no decision")]
fn scripted_t1_t2_fuzzed_feeder_is_confronted() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<u32> = flow.sim_hook();
    let snapshot_hook: SnapshotHook<i32> = flow.sim_hook();

    let (in2_send, in2) = node.sim_input::<i32, TotalOrder, ExactlyOnce>();
    let (get_send, gets) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();

    // T2: an unhooked (fuzzed) batch whose output updates the state H observes.
    let t2_out = sliced! {
        let batch = use::batch(in2, nondet!(/** fuzzed */));
        batch.fold(q!(|| 0), q!(|acc, v| *acc += v)).into_stream()
    };
    let count_state = t2_out.fold(q!(|| 0), q!(|acc, v| *acc += v));

    // T1: a scripted tick observing that state.
    let out = sliced! {
        let request_batch = use::batch(gets, nondet!(/** scripted */ hook = batch_hook));
        let snapshot = use::snapshot(count_state, nondet!(/** scripted */ hook = snapshot_hook));
        request_batch.cross_singleton(snapshot)
    }
    .sim_output();

    flow.sim().exhaustive(async || {
        in2_send.send(10);
        get_send.send(7);

        // Script T1's first execution against the initial state...
        snapshot_hook.reveal(0i32).await;
        batch_hook.release(1).await;
        out.assert_yields([(7u32, 0i32)]).await;

        // ...then move on without saying what H should do with the version T2's firing
        // produces. Instances where T2 fires leave H holding an unaccounted version, and
        // the boundary scan confronts it.
        out.assert_no_more().await;
    });
}

/// The dual of [`scripted_t1_t2_fuzzed_feeder_is_confronted`]: acknowledging the fuzzed
/// feeder's data (here with a `pause()`) makes the same schedule pass in every instance.
#[test]
fn scripted_t1_t2_fuzzed_feeder_acknowledged() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<u32> = flow.sim_hook();
    let snapshot_hook: SnapshotHook<i32> = flow.sim_hook();

    let (in2_send, in2) = node.sim_input::<i32, TotalOrder, ExactlyOnce>();
    let (get_send, gets) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();

    let t2_out = sliced! {
        let batch = use::batch(in2, nondet!(/** fuzzed */));
        batch.fold(q!(|| 0), q!(|acc, v| *acc += v)).into_stream()
    };
    let count_state = t2_out.fold(q!(|| 0), q!(|acc, v| *acc += v));

    let out = sliced! {
        let request_batch = use::batch(gets, nondet!(/** scripted */ hook = batch_hook));
        let snapshot = use::snapshot(count_state, nondet!(/** scripted */ hook = snapshot_hook));
        request_batch.cross_singleton(snapshot)
    }
    .sim_output();

    flow.sim().exhaustive(async || {
        in2_send.send(10);
        get_send.send(7);

        snapshot_hook.reveal(0i32).await;
        batch_hook.release(1).await;
        out.assert_yields([(7u32, 0i32)]).await;

        // Declare that any later versions produced by T2's (fuzzed) firing are
        // deliberately left unobserved.
        snapshot_hook.pause();
        out.assert_no_more().await;
    });
}

// ============================================================================
// Keyed and merge hooks: scripting the keyed batch / snapshot / ordering /
// partially-ordered / merge-ordered operator kinds.
// ============================================================================

/// A keyed batch over totally ordered values can also be scripted positionally with
/// `release`, naming per-key counts: each key releases that many values from its
/// buffered prefix, waiting until every named key has enough buffered.
#[test]
fn scripted_keyed_batch_release_counts() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: KeyedBatchHook<u32, char> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<(u32, char), TotalOrder, ExactlyOnce>();
    let output = sliced! {
        let b = use::batch(input.into_keyed(), nondet!(/** scripted */ hook = batch_hook));
        b.entries().sort().collect_vec().into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([(1, 'a'), (2, 'x')]);
        // (1, 'b') has not arrived yet: the decision waits until key 1 has 2 buffered.
        let release = batch_hook.release([(1, 2), (2, 1)]);
        in_send.send((1, 'b'));
        release.await;
        output
            .assert_yields_only([vec![(1, 'a'), (1, 'b'), (2, 'x')]])
            .await;
    });
}

/// A keyed `release` naming the same key twice in one decision is rejected at the
/// scripting call: each key takes exactly one decision per tick.
#[test]
#[should_panic(expected = "appears more than once")]
fn scripted_keyed_batch_release_duplicate_key_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: KeyedBatchHook<u32, char> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<(u32, char), TotalOrder, ExactlyOnce>();
    let _output = sliced! {
        let b = use::batch(input.into_keyed(), nondet!(/** scripted */ hook = batch_hook));
        b.entries().sort().collect_vec().into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([(1, 'a'), (1, 'b')]);
        batch_hook.release([(1, 1), (1, 1)]).await;
    });
}

/// A keyed batch over totally ordered values is scripted with `release_values`, naming
/// `(key, value)` entries: each key's values must match that key's buffered prefix in
/// order, while the cross-key interleaving in the script is irrelevant. Ticks consume
/// one decision each.
#[test]
fn scripted_keyed_batch_release_values_ordered() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: KeyedBatchHook<u32, char> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<(u32, char), TotalOrder, ExactlyOnce>();
    let output = sliced! {
        let b = use::batch(input.into_keyed(), nondet!(/** scripted */ hook = batch_hook));
        b.entries().sort().collect_vec().into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([(1, 'a'), (2, 'x'), (1, 'b')]);
        batch_hook.release_values([(1, 'a'), (2, 'x')]).await;
        batch_hook.release_values([(1, 'b')]).await;
        output
            .assert_yields_only([vec![(1, 'a'), (2, 'x')], vec![(1, 'b')]])
            .await;
    });
}

/// A keyed `release_values` that names a value out of its key's buffered order fails
/// loudly: within a key, values must match the buffered prefix in order.
#[test]
#[should_panic(expected = "did not match the expected value")]
fn scripted_keyed_batch_release_values_ordered_mismatch_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: KeyedBatchHook<u32, char> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<(u32, char), TotalOrder, ExactlyOnce>();
    let _output = sliced! {
        let b = use::batch(input.into_keyed(), nondet!(/** scripted */ hook = batch_hook));
        b.entries().sort().collect_vec().into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([(1, 'a'), (1, 'b')]);
        batch_hook.release_values([(1, 'b')]).await;
    });
}

/// A keyed batch over unordered values matches `release_values` per key as multisets:
/// entries can be named independently of their arrival order within each key.
#[test]
fn scripted_keyed_batch_release_values_unordered() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: KeyedBatchHook<u32, char, NoOrder> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<(u32, char), NoOrder, ExactlyOnce>();
    let output = sliced! {
        let b = use::batch(input.into_keyed(), nondet!(/** scripted */ hook = batch_hook));
        b.entries().sort().collect_vec().into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many_unordered([(1, 'a'), (1, 'b'), (2, 'x')]);
        // 'b' is named before 'a' even though it arrived after: unordered values are
        // matched as per-key multisets.
        batch_hook.release_values([(1, 'b'), (2, 'x')]).await;
        batch_hook.release_values([(1, 'a')]).await;
        output
            .assert_yields_only([vec![(1, 'b'), (2, 'x')], vec![(1, 'a')]])
            .await;
    });
}

/// A `batch` over a keyed singleton with bounded per-key values is a keyed *batch* (each
/// finalized entry is released exactly once), so it is scripted with a `KeyedBatchHook`
/// naming the entries each batch contains.
#[test]
fn scripted_keyed_singleton_batch_release_values() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: KeyedBatchHook<u32, char> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<(u32, char), TotalOrder, ExactlyOnce>();
    // `first()` yields a `BoundedValue` keyed singleton: each key's value is fixed once it appears.
    let firsts = input.into_keyed().first();
    let output = sliced! {
        let b = use::batch(firsts, nondet!(/** scripted */ hook = batch_hook));
        b.entries().sort().collect_vec().into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([(1, 'a'), (2, 'x'), (1, 'z'), (3, 'q')]);
        // (1, 'z') is not a new entry (key 1 is already final), so it never appears.
        batch_hook.release_values([(1, 'a'), (3, 'q')]).await;
        batch_hook.release_values([(2, 'x')]).await;
        output
            .assert_yields_only([vec![(1, 'a'), (3, 'q')], vec![(2, 'x')]])
            .await;
    });
}

/// A keyed snapshot is scripted with `reveal`, naming the version each key observes:
/// one decision can advance several keys at once, and unnamed keys observe their
/// previously revealed version again.
#[test]
fn scripted_keyed_snapshot_reveal_advances_named_keys() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let snapshot_hook: KeyedSnapshotHook<u32, u32> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<(u32, u32), TotalOrder, ExactlyOnce>();
    let folded = input.into_keyed().fold(q!(|| 0u32), q!(|acc, v| *acc += v));
    let output = sliced! {
        let snap = use::snapshot(folded, nondet!(/** scripted */ hook = snapshot_hook));
        snap.entries().sort().collect_vec().into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send((1, 1));
        snapshot_hook.reveal([(1, 1)]).await;

        // One decision advances both keys at once (key 1 to its updated accumulator).
        in_send.send_many([(2, 5), (1, 2)]);
        snapshot_hook.reveal([(1, 3), (2, 5)]).await;

        // Key 1 is not named: it observes its previously revealed version again.
        in_send.send((2, 7));
        snapshot_hook.reveal([(2, 12)]).await;

        output
            .assert_yields_only([vec![(1, 1)], vec![(1, 3), (2, 5)], vec![(1, 3), (2, 12)]])
            .await;
    });
}

/// A keyed snapshot `reveal` naming a version the state never passes through can never
/// be satisfied, and fails loudly at quiescence.
#[test]
#[should_panic(expected = "can never be satisfied")]
fn scripted_keyed_snapshot_reveal_mismatch_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let snapshot_hook: KeyedSnapshotHook<u32, u32> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<(u32, u32), TotalOrder, ExactlyOnce>();
    let folded = input.into_keyed().fold(q!(|| 0u32), q!(|acc, v| *acc += v));
    let output = sliced! {
        let snap = use::snapshot(folded, nondet!(/** scripted */ hook = snapshot_hook));
        snap.entries().sort().collect_vec().into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send((1, 1));
        snapshot_hook.reveal([(1, 5)]).await; // key 1's accumulator only passes through 1
        output.next().await;
    });
}

/// A keyed `reveal` naming the same key twice in one decision is rejected at the
/// scripting call: a key observes exactly one version per tick.
#[test]
#[should_panic(expected = "appears more than once")]
fn scripted_keyed_snapshot_reveal_duplicate_key_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let snapshot_hook: KeyedSnapshotHook<u32, u32> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<(u32, u32), TotalOrder, ExactlyOnce>();
    let folded = input.into_keyed().fold(q!(|| 0u32), q!(|acc, v| *acc += v));
    let _output = sliced! {
        let snap = use::snapshot(folded, nondet!(/** scripted */ hook = snapshot_hook));
        snap.entries().sort().collect_vec().into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([(1, 1), (1, 2)]);
        snapshot_hook.reveal([(1, 1), (1, 3)]).await;
    });
}

/// A top-level keyed `assume_ordering` releases one named `(key, value)` entry per
/// decision, pinning down each key's order while everything downstream (here an
/// unhooked `entries_partially_ordered`) continues to be explored.
#[test]
fn scripted_top_level_keyed_ordering_releases_named_entries() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let ordering: KeyedOrderingHook<u32, u32> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<(u32, u32), NoOrder, ExactlyOnce>();
    let output = input
        .into_keyed()
        .assume_ordering::<TotalOrder>(nondet!(
            /// scripted
            hook = ordering
        ))
        .entries_partially_ordered(nondet!(/** fuzzed: cross-key interleaving is explored */))
        .sim_output();

    let mut interleavings = std::collections::HashSet::new();
    flow.sim().exhaustive(async || {
        in_send.send_many_unordered([(1, 10), (1, 20), (2, 30)]);

        // The keyed ordering hook may release a key's values in any order (the input is
        // unordered within each key); each decision names exactly one entry.
        ordering.next(1, 20).await;
        ordering.next(2, 30).await;
        ordering.next(1, 10).await;

        let out: Vec<(u32, u32)> = output.collect().await;
        let key1: Vec<u32> = out
            .iter()
            .filter(|(k, _)| *k == 1)
            .map(|(_, v)| *v)
            .collect();
        assert_eq!(
            key1,
            [20, 10],
            "scripted within-key order violated: {:?}",
            out
        );
        interleavings.insert(out);
    });

    assert!(
        interleavings.len() > 1,
        "the unhooked cross-key interleaving was not explored"
    );
}

/// A top-level `entries_partially_ordered` releases the front entry of one named key per
/// decision, scripting the cross-key interleaving while preserving within-key order.
#[test]
fn scripted_top_level_partial_ordering_interleaves_keys() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let partial: PartialOrderingHook<u32, u32> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<(u32, u32), TotalOrder, ExactlyOnce>();
    let output = input
        .into_keyed()
        .entries_partially_ordered(nondet!(
            /// scripted
            hook = partial
        ))
        .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([(1, 10), (2, 30), (1, 20)]);
        partial.next(2, 30).await;
        partial.next(1, 10).await;
        partial.next(1, 20).await;
        output.assert_yields_only([(2, 30), (1, 10), (1, 20)]).await;
    });
}

/// A top-level `entries_partially_ordered` decision that names a value other than the
/// front of its key's buffer can never be honored (within-key order is preserved), and
/// fails loudly.
#[test]
#[should_panic(expected = "did not match the front")]
fn scripted_top_level_partial_ordering_front_mismatch_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let partial: PartialOrderingHook<u32, u32> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<(u32, u32), TotalOrder, ExactlyOnce>();
    let _output = input
        .into_keyed()
        .entries_partially_ordered(nondet!(
            /// scripted
            hook = partial
        ))
        .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([(1, 10), (1, 20)]);
        partial.next(1, 20).await;
    });
}

/// An in-tick keyed `assume_ordering` is scripted with a single `order` decision naming
/// all of the tick's entries; each key's values are released in the scripted per-key
/// order.
#[test]
fn scripted_inline_keyed_ordering_orders_within_keys() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: KeyedBatchHook<u32, u32, NoOrder> = flow.sim_hook();
    let ordering: KeyedOrderingHook<u32, u32, Bounded> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<(u32, u32), NoOrder, ExactlyOnce>();
    let output = sliced! {
        let b = use::batch(input.into_keyed(), nondet!(/** scripted */ hook = batch_hook));
        b.assume_ordering::<TotalOrder>(nondet!(/** scripted */ hook = ordering))
            .fold(q!(|| vec![]), q!(|acc, v| acc.push(v)))
            .entries()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many_unordered([(1, 10), (1, 20), (2, 30)]);
        batch_hook.release_values([(1, 10), (1, 20), (2, 30)]).await;
        ordering.order([(1, 20), (2, 30), (1, 10)]).await;
        output
            .assert_yields_only_unordered([(1, vec![20, 10]), (2, vec![30])])
            .await;
    });
}

/// An in-tick keyed `assume_ordering` decision must name exactly the tick's entries; a
/// wrong multiset is rejected.
#[test]
#[should_panic(expected = "must contain exactly all pending input entries")]
fn scripted_inline_keyed_ordering_wrong_entries_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: KeyedBatchHook<u32, u32, NoOrder> = flow.sim_hook();
    let ordering: KeyedOrderingHook<u32, u32, Bounded> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<(u32, u32), NoOrder, ExactlyOnce>();
    let _output = sliced! {
        let b = use::batch(input.into_keyed(), nondet!(/** scripted */ hook = batch_hook));
        b.assume_ordering::<TotalOrder>(nondet!(/** scripted */ hook = ordering))
            .fold(q!(|| vec![]), q!(|acc, v| acc.push(v)))
            .entries()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many_unordered([(1, 10), (1, 20)]);
        batch_hook.release_values([(1, 10), (1, 20)]).await;
        ordering.order([(1, 10), (1, 99)]).await; // (1, 99) was never in the tick
    });
}

/// An in-tick `entries_partially_ordered` is scripted with a single `order` decision
/// supplying the complete interleaving, which must preserve each key's within-key order.
#[test]
fn scripted_inline_partial_ordering_interleaves_keys() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: KeyedBatchHook<u32, u32> = flow.sim_hook();
    let partial: PartialOrderingHook<u32, u32, Bounded> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<(u32, u32), TotalOrder, ExactlyOnce>();
    let output = sliced! {
        let b = use::batch(input.into_keyed(), nondet!(/** scripted */ hook = batch_hook));
        b.entries_partially_ordered(nondet!(/** scripted */ hook = partial))
            .collect_vec()
            .into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([(1, 10), (1, 20), (2, 30)]);
        batch_hook.release_values([(1, 10), (1, 20), (2, 30)]).await;
        partial.order([(2, 30), (1, 10), (1, 20)]).await;
        output
            .assert_yields_only([vec![(2, 30), (1, 10), (1, 20)]])
            .await;
    });
}

/// An in-tick `entries_partially_ordered` decision that breaks a key's within-key order
/// is rejected.
#[test]
#[should_panic(expected = "preserves each key's order")]
fn scripted_inline_partial_ordering_invalid_interleaving_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: KeyedBatchHook<u32, u32> = flow.sim_hook();
    let partial: PartialOrderingHook<u32, u32, Bounded> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<(u32, u32), TotalOrder, ExactlyOnce>();
    let _output = sliced! {
        let b = use::batch(input.into_keyed(), nondet!(/** scripted */ hook = batch_hook));
        b.entries_partially_ordered(nondet!(/** scripted */ hook = partial))
            .collect_vec()
            .into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([(1, 10), (1, 20), (2, 30)]);
        batch_hook.release_values([(1, 10), (1, 20), (2, 30)]).await;
        partial.order([(1, 20), (2, 30), (1, 10)]).await;
    });
}

/// A top-level `merge_ordered` is scripted one element at a time with `next_first` /
/// `next_second` (naming the front of the chosen input's buffer) or `advance_first` /
/// `advance_second` (releasing it without asserting its value).
#[test]
fn scripted_top_level_merge_ordered_interleaves_inputs() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let merge: MergeOrderedHook<u32> = flow.sim_hook();
    let (first_send, first) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let (second_send, second) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let output = first
        .merge_ordered(
            second,
            nondet!(
                /// scripted
                hook = merge
            ),
        )
        .sim_output();

    flow.sim().deterministic(async || {
        first_send.send_many([1, 3]);
        second_send.send_many([2]);
        merge.next_first(1).await;
        merge.advance_second().await;
        merge.next_first(3).await;
        output.assert_yields_only([1, 2, 3]).await;
    });
}

/// A top-level `merge_ordered` decision that names a value other than the front of its
/// input's buffer can never be honored (per-input order is preserved), and fails loudly.
#[test]
#[should_panic(expected = "did not match the front")]
fn scripted_top_level_merge_ordered_front_mismatch_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let merge: MergeOrderedHook<u32> = flow.sim_hook();
    let (first_send, first) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let (_second_send, second) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let _output = first
        .merge_ordered(
            second,
            nondet!(
                /// scripted
                hook = merge
            ),
        )
        .sim_output();

    flow.sim().deterministic(async || {
        first_send.send_many([1, 3]);
        merge.next_first(3).await;
    });
}

/// An in-tick `merge_ordered` is scripted with a single `order` decision supplying the
/// complete merged sequence, with each value labeled by the input it comes from; the
/// decision joins the same script group as the batch decisions feeding the tick.
#[test]
fn scripted_inline_merge_ordered_joins_tick_group() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let first_batch: BatchHook<u32> = flow.sim_hook();
    let second_batch: BatchHook<u32> = flow.sim_hook();
    let merge: MergeOrderedHook<u32, Bounded> = flow.sim_hook();
    let (first_send, first) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let (second_send, second) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let output = sliced! {
        let a = use::batch(first, nondet!(/** scripted */ hook = first_batch));
        let b = use::batch(second, nondet!(/** scripted */ hook = second_batch));
        a.merge_ordered(b, nondet!(/** scripted */ hook = merge))
            .collect_vec()
            .into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        first_send.send_many([1, 3]);
        second_send.send_many([2]);
        first_batch.release_values([1, 3]).await;
        second_batch.release_values([2]).await;
        merge.order([(false, 1), (true, 2), (false, 3)]).await;
        output.assert_yields_only([vec![1, 2, 3]]).await;
    });
}

/// An in-tick `merge_ordered` decision must draw each input's values from the side it
/// labels; a value attributed to the wrong input is rejected.
#[test]
#[should_panic(expected = "must consume exactly the two inputs' values")]
fn scripted_inline_merge_ordered_wrong_side_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let first_batch: BatchHook<u32> = flow.sim_hook();
    let second_batch: BatchHook<u32> = flow.sim_hook();
    let merge: MergeOrderedHook<u32, Bounded> = flow.sim_hook();
    let (first_send, first) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let (second_send, second) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let _output = sliced! {
        let a = use::batch(first, nondet!(/** scripted */ hook = first_batch));
        let b = use::batch(second, nondet!(/** scripted */ hook = second_batch));
        a.merge_ordered(b, nondet!(/** scripted */ hook = merge))
            .collect_vec()
            .into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        first_send.send_many([1]);
        second_send.send_many([2]);
        first_batch.release_values([1]).await;
        second_batch.release_values([2]).await;
        merge.order([(true, 1), (false, 2)]).await; // sides swapped
    });
}

/// A top-level keyed `merge_ordered` is scripted one entry at a time with `next_first` /
/// `next_second` (naming the front of that key's buffer in the chosen input) or
/// `advance_first` / `advance_second` (releasing a key's front without asserting its
/// value); the downstream (unhooked) `entries_partially_ordered` preserves the single
/// key's scripted order.
#[test]
fn scripted_top_level_keyed_merge_ordered_interleaves_within_key() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let merge: KeyedMergeOrderedHook<u32, u32> = flow.sim_hook();
    let (first_send, first) = node.sim_input::<(u32, u32), TotalOrder, ExactlyOnce>();
    let (second_send, second) = node.sim_input::<(u32, u32), TotalOrder, ExactlyOnce>();
    let output = first
        .into_keyed()
        .merge_ordered(
            second.into_keyed(),
            nondet!(
                /// scripted
                hook = merge
            ),
        )
        .entries_partially_ordered(
            nondet!(/** fuzzed: a single key leaves no interleaving choice */),
        )
        .sim_output();

    flow.sim().exhaustive(async || {
        first_send.send_many([(1, 10), (1, 20)]);
        second_send.send_many([(1, 30)]);

        merge.next_first(1, 10).await;
        merge.advance_second(1).await;
        merge.next_first(1, 20).await;

        let out: Vec<(u32, u32)> = output.collect().await;
        assert_eq!(out, [(1, 10), (1, 30), (1, 20)]);
    });
}

/// A top-level keyed `merge_ordered` decision that names a value other than the front of
/// its key's buffer in that input can never be honored (per-input within-key order is
/// preserved), and fails loudly.
#[test]
#[should_panic(expected = "front of its key's buffer")]
fn scripted_top_level_keyed_merge_ordered_front_mismatch_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let merge: KeyedMergeOrderedHook<u32, u32> = flow.sim_hook();
    let (first_send, first) = node.sim_input::<(u32, u32), TotalOrder, ExactlyOnce>();
    let (_second_send, second) = node.sim_input::<(u32, u32), TotalOrder, ExactlyOnce>();
    let _output = first
        .into_keyed()
        .merge_ordered(
            second.into_keyed(),
            nondet!(
                /// scripted
                hook = merge
            ),
        )
        .entries()
        .sim_output();

    flow.sim().deterministic(async || {
        first_send.send_many([(1, 10), (1, 20)]);
        merge.next_first(1, 20).await;
    });
}

/// An in-tick keyed `merge_ordered` is scripted with a single `order` decision, with
/// each entry labeled by the input it comes from; each input's labeled entries must
/// preserve that input's per-key order.
#[test]
fn scripted_inline_keyed_merge_ordered_orders_within_keys() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let first_batch: KeyedBatchHook<u32, u32> = flow.sim_hook();
    let second_batch: KeyedBatchHook<u32, u32> = flow.sim_hook();
    let merge: KeyedMergeOrderedHook<u32, u32, Bounded> = flow.sim_hook();
    let (first_send, first) = node.sim_input::<(u32, u32), TotalOrder, ExactlyOnce>();
    let (second_send, second) = node.sim_input::<(u32, u32), TotalOrder, ExactlyOnce>();
    let output = sliced! {
        let a = use::batch(first.into_keyed(), nondet!(/** scripted */ hook = first_batch));
        let b = use::batch(second.into_keyed(), nondet!(/** scripted */ hook = second_batch));
        a.merge_ordered(b, nondet!(/** scripted */ hook = merge))
            .fold(q!(|| vec![]), q!(|acc, v| acc.push(v)))
            .entries()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        first_send.send_many([(1, 10), (1, 20)]);
        second_send.send_many([(1, 30)]);
        first_batch.release_values([(1, 10), (1, 20)]).await;
        second_batch.release_values([(1, 30)]).await;
        merge
            .order([(true, 1, 30), (false, 1, 10), (false, 1, 20)])
            .await;
        output
            .assert_yields_only_unordered([(1, vec![30, 10, 20])])
            .await;
    });
}

/// An in-tick keyed `merge_ordered` decision must preserve each input's within-key
/// order; reordering one input's values for a key is rejected.
#[test]
#[should_panic(expected = "original per-key order")]
fn scripted_inline_keyed_merge_ordered_wrong_per_key_order_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let first_batch: KeyedBatchHook<u32, u32> = flow.sim_hook();
    let second_batch: KeyedBatchHook<u32, u32> = flow.sim_hook();
    let merge: KeyedMergeOrderedHook<u32, u32, Bounded> = flow.sim_hook();
    let (first_send, first) = node.sim_input::<(u32, u32), TotalOrder, ExactlyOnce>();
    let (second_send, second) = node.sim_input::<(u32, u32), TotalOrder, ExactlyOnce>();
    let _output = sliced! {
        let a = use::batch(first.into_keyed(), nondet!(/** scripted */ hook = first_batch));
        let b = use::batch(second.into_keyed(), nondet!(/** scripted */ hook = second_batch));
        a.merge_ordered(b, nondet!(/** scripted */ hook = merge))
            .fold(q!(|| vec![]), q!(|acc, v| acc.push(v)))
            .entries()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        first_send.send_many([(1, 10), (1, 20)]);
        second_send.send_many([(1, 30)]);
        first_batch.release_values([(1, 10), (1, 20)]).await;
        second_batch.release_values([(1, 30)]).await;
        merge
            .order([(false, 1, 20), (true, 1, 30), (false, 1, 10)]) // first input's 20 before its 10
            .await;
    });
}

/// A hook bound to an operator running on a **cluster** has one independent instance per
/// member, scripted through `.on(member_id)`. Each member's decisions form their own
/// script groups (one member's tick execution per group), so per-member timing is fully
/// under the test's control: member 0 releases, then member 1, then member 0 again.
#[test]
fn scripted_cluster_batch_members_scripted_independently() {
    let mut flow = FlowBuilder::new();
    let cluster = flow.cluster::<(), u32>();
    let batch_hook: BatchHook<i32, NoOrder, ExactlyOnce, OnCluster> = flow.sim_hook();
    let (in_send, input) = cluster.sim_input::<i32, NoOrder, ExactlyOnce>();
    let out_recv = sliced! {
        let b = use::batch(input, nondet!(/** scripted */ hook = batch_hook));
        b.map(q!(|x| x * 10))
    }
    .sim_cluster_output();

    flow.sim()
        .with_cluster_size(&cluster, 2)
        .deterministic(async || {
            // Each member's instance buffers across the *other* member's scripted
            // groups; declare that standing buffering per member.
            batch_hook.on(0).auto_pause();
            batch_hook.on(1).auto_pause();

            in_send.send_many_unordered([(0, 1), (0, 2), (1, 3)]);

            batch_hook.on(0).release_values([1]).await;
            batch_hook.on(1).release_values([3]).await;
            batch_hook.on(0).release_values([2]).await;

            assert_eq!(
                out_recv.collect_n_sorted_only::<Vec<_>>(0, 2).await,
                vec![10, 20]
            );
            assert_eq!(
                out_recv.collect_n_sorted_only::<Vec<_>>(1, 1).await,
                vec![30]
            );
        });
}

/// Every member's hook instance independently participates in the missing-decision
/// protocol: scripting member 0 says nothing about member 1, so member 1's buffered
/// input with no decision (and no pause) is reported at the next scheduling boundary,
/// naming the member.
#[test]
#[should_panic(expected = "cluster member 1")]
fn scripted_cluster_forgotten_member_panics() {
    let mut flow = FlowBuilder::new();
    let cluster = flow.cluster::<(), u32>();
    let batch_hook: BatchHook<i32, NoOrder, ExactlyOnce, OnCluster> = flow.sim_hook();
    let (in_send, input) = cluster.sim_input::<i32, NoOrder, ExactlyOnce>();
    let out_recv = sliced! {
        let b = use::batch(input, nondet!(/** scripted */ hook = batch_hook));
        b.map(q!(|x| x * 10))
    }
    .sim_cluster_output();

    flow.sim()
        .with_cluster_size(&cluster, 2)
        .deterministic(async || {
            in_send.send_many_unordered([(0, 1), (1, 3)]);
            // Member 0 is scripted, but member 1's instance also holds input: the
            // boundary scan must report member 1 rather than silently buffering it.
            batch_hook.on(0).release_values([1]).await;
            out_recv.collect_n_sorted_only::<Vec<_>>(0, 1).await;
        });
}

/// A top-level observation hook (`assume_ordering` outside any tick) on a cluster is one
/// independent observation per member: each member's releases are scripted separately,
/// and each `.on(member)` decision is its own scheduler action in script order.
#[test]
fn scripted_cluster_top_level_ordering_per_member() {
    let mut flow = FlowBuilder::new();
    let cluster = flow.cluster::<(), u32>();
    let ordering: OrderingHook<u32, Unbounded, ExactlyOnce, OnCluster> = flow.sim_hook();
    let (in_send, input) = cluster.sim_input::<u32, NoOrder, ExactlyOnce>();
    let out = input
        .assume_ordering::<TotalOrder>(nondet!(
            /// scripted
            hook = ordering
        ))
        .sim_cluster_output();

    flow.sim()
        .with_cluster_size(&cluster, 2)
        .deterministic(async || {
            ordering.on(0).auto_pause();
            ordering.on(1).auto_pause();

            in_send.send_many_unordered([(0, 1), (0, 2), (1, 5)]);

            ordering.on(0).next(2).await;
            ordering.on(1).next(5).await;
            ordering.on(0).next(1).await;

            assert_eq!(out.next(0).await, 2);
            assert_eq!(out.next(0).await, 1);
            assert_eq!(out.next(1).await, 5);
        });
}

/// An in-tick (inline) hook on a cluster is also per-member: member 0's inline ordering
/// decision joins member 0's tick group, while member 1's tick — whose inline input is a
/// single element, the only-possibility case — runs on its own decision without touching
/// member 0's script.
#[test]
fn scripted_cluster_inline_ordering_joins_member_tick_group() {
    let mut flow = FlowBuilder::new();
    let cluster = flow.cluster::<(), u32>();
    let batch_hook: BatchHook<u32, NoOrder, ExactlyOnce, OnCluster> = flow.sim_hook();
    let ordering: OrderingHook<u32, Bounded, ExactlyOnce, OnCluster> = flow.sim_hook();
    let (in_send, input) = cluster.sim_input::<u32, NoOrder, ExactlyOnce>();
    let output = sliced! {
        let b = use::batch(input, nondet!(/** scripted */ hook = batch_hook));
        b.assume_ordering::<TotalOrder>(nondet!(/** scripted */ hook = ordering))
    }
    .sim_cluster_output();

    flow.sim()
        .with_cluster_size(&cluster, 2)
        .deterministic(async || {
            // Member 1's batch buffers its input while member 0's group executes.
            batch_hook.on(1).auto_pause();

            in_send.send_many_unordered([(0, 1), (0, 2), (1, 7)]);

            // Both decisions target member 0's tick, so they form one group.
            batch_hook.on(0).release_values([1, 2]).await;
            ordering.on(0).order([2, 1]).await;

            // Member 1's single-element inline ordering is the only-possibility case:
            // only the batch decision is needed.
            batch_hook.on(1).release_values([7]).await;

            assert_eq!(output.next(0).await, 2);
            assert_eq!(output.next(0).await, 1);
            assert_eq!(output.next(1).await, 7);
        });
}

/// `.on(member_id)` naming a member outside the cluster's sizing is reported with the
/// members that do exist.
#[test]
#[should_panic(expected = "does not name a member of the cluster")]
fn scripted_cluster_nonexistent_member_panics() {
    let mut flow = FlowBuilder::new();
    let cluster = flow.cluster::<(), u32>();
    let batch_hook: BatchHook<i32, NoOrder, ExactlyOnce, OnCluster> = flow.sim_hook();
    let (in_send, input) = cluster.sim_input::<i32, NoOrder, ExactlyOnce>();
    let _out = sliced! {
        let b = use::batch(input, nondet!(/** scripted */ hook = batch_hook));
        b
    }
    .sim_cluster_output();

    flow.sim()
        .with_cluster_size(&cluster, 2)
        .deterministic(async || {
            in_send.send_many_unordered([(0, 1)]);
            batch_hook.on(5).release_values([1]).await; // members are 0 and 1
        });
}

/// A decision scripted for one member can wait for data that never arrives while another
/// member's instance holds undecided input: the *other* member's forgotten input is the
/// error (the waiting decision does not shield it), reported with the member named.
#[test]
#[should_panic(expected = "cluster member 1")]
fn scripted_cluster_waiting_decision_does_not_shield_other_member() {
    let mut flow = FlowBuilder::new();
    let cluster = flow.cluster::<(), u32>();
    let batch_hook: BatchHook<i32, NoOrder, ExactlyOnce, OnCluster> = flow.sim_hook();
    let (in_send, input) = cluster.sim_input::<i32, NoOrder, ExactlyOnce>();
    let _out = sliced! {
        let b = use::batch(input, nondet!(/** scripted */ hook = batch_hook));
        b
    }
    .sim_cluster_output();

    flow.sim()
        .with_cluster_size(&cluster, 2)
        .deterministic(async || {
            in_send.send_many_unordered([(0, 1), (1, 3)]);
            // Member 0's decision names a value that has not arrived (and never will),
            // so it stays queued; meanwhile member 1's pending input has no decision
            // and no pause — the boundary scan reports member 1.
            batch_hook.on(0).release_values([1, 2]).await;
            batch_hook.on(1).release_values([3]).await;
        });
}

/// A top-level `assume_retries` on a `NoOrder` stream is scripted with `release(value,
/// copies)`: any buffered element may be named (placement of the copies is unobservable
/// on a `NoOrder` output, so the cardinality is the entire decision), and the element is
/// consumed.
#[test]
fn scripted_top_level_retries_release() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let retries: RetriesHook<u32, NoOrder> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, NoOrder, ExactlyOnce>();
    let output = input
        .weaken_retries::<AtLeastOnce>()
        .assume_retries::<ExactlyOnce>(nondet!(
            /// scripted
            hook = retries
        ))
        .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many_unordered([1, 2]);
        // 2 is not at the front of the buffer: NoOrder decisions may name any element.
        retries.release(2, 2).await;
        retries.release(1, 1).await;
        output.assert_yields_only_unordered([2, 2, 1]).await;
    });
}

/// A top-level `assume_retries` on a `TotalOrder` stream takes the released sequence
/// for a prefix of the buffered queue in one decision: the values in arrival order,
/// where a value repeated back-to-back simulates retries. There is no
/// one-element-at-a-time protocol here — ordered arrivals cannot race past pending
/// input, and downstream batching is independent of release granularity.
#[test]
fn scripted_top_level_ordered_retries_expands_slots() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let retries: RetriesHook<u32, TotalOrder> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let output = input
        .weaken_retries::<AtLeastOnce>()
        .assume_retries::<ExactlyOnce>(nondet!(
            /// scripted
            hook = retries
        ))
        .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([1, 2]);
        retries.release_final([1, 1, 2, 2, 2]).await;
        output.assert_yields_only([1, 1, 2, 2, 2]).await;
    });
}

/// A non-final `release` may cover only part of the queue and leaves the trailing
/// value's copies open: later decisions may keep repeating it before other elements'
/// copies, and a `release_final` with no values retires an element whose copies were
/// all released earlier.
#[test]
fn scripted_top_level_ordered_retries_partial_release_keeps_last_value_open() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let retries: RetriesHook<u32, TotalOrder> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let output = input
        .weaken_retries::<AtLeastOnce>()
        .assume_retries::<ExactlyOnce>(nondet!(
            /// scripted
            hook = retries
        ))
        .sim_output();

    flow.sim().deterministic(async || {
        retries.auto_pause();
        in_send.send_many([1, 2]);
        retries.release([1]).await; // 1's copies stay open; 2 is untouched
        retries.release([1, 2, 2]).await; // one more 1, then 2 twice, 2 still open
        retries.release_final([]).await; // retire 2 with no further copies
        output.assert_yields_only([1, 1, 2, 2]).await;
    });
}

/// After a non-final `release`, the trailing element stays queued: a script that never
/// retires it with `release_final` leaves the hook with pending input and no decision,
/// which the forgotten-hook check reports like any other withheld buffering.
#[test]
#[should_panic(expected = "scripted hook has buffered input but no decision")]
fn scripted_top_level_ordered_retries_unfinalized_element_is_forgotten() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let retries: RetriesHook<u32, TotalOrder> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let output = input
        .weaken_retries::<AtLeastOnce>()
        .assume_retries::<ExactlyOnce>(nondet!(
            /// scripted
            hook = retries
        ))
        .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([1]);
        retries.release([1]).await;
        output.assert_yields_only([1]).await;
    });
}

/// The scripted values must match the buffered queue in arrival order: input order is
/// preserved, so a contradicting value can never be released and the decision is
/// permanently stuck.
#[test]
#[should_panic(expected = "the scripted values did not match the buffered queue")]
fn scripted_top_level_ordered_retries_front_mismatch_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let retries: RetriesHook<u32, TotalOrder> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let _output = input
        .weaken_retries::<AtLeastOnce>()
        .assume_retries::<ExactlyOnce>(nondet!(
            /// scripted
            hook = retries
        ))
        .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([1, 2]);
        retries.release_final([2]).await;
    });
}

/// `release_next(copies)` is the positional form of `release_final` on a `TotalOrder`
/// stream: it releases copies of the front element without asserting its value.
#[test]
fn scripted_top_level_ordered_retries_release_next() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let retries: RetriesHook<u32, TotalOrder> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let output = input
        .weaken_retries::<AtLeastOnce>()
        .assume_retries::<ExactlyOnce>(nondet!(
            /// scripted
            hook = retries
        ))
        .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([1, 2]);
        retries.release_next(2).await;
        retries.release_next(1).await;
        output.assert_yields_only([1, 1, 2]).await;
    });
}

/// `release` with zero copies is rejected at the scripting call site: releasing an
/// element zero times would be a loss, which `AtLeastOnce` does not permit.
#[test]
#[should_panic(expected = "the number of copies must be at least 1")]
fn scripted_retries_release_zero_copies_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let retries: RetriesHook<u32, NoOrder> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, NoOrder, ExactlyOnce>();
    let _output = input
        .weaken_retries::<AtLeastOnce>()
        .assume_retries::<ExactlyOnce>(nondet!(
            /// scripted
            hook = retries
        ))
        .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many_unordered([1]);
        retries.release(1, 0).await;
    });
}

/// A top-level `assume_ordering` on an at-least-once stream decides which *slots* each
/// element's retries occupy: `emit(value)` releases a slot and keeps the element for
/// re-emission after other elements, so a queue of `{1, 2}` can be ordered as
/// `1 2 1 2` — each element's extra slot is a delayed redelivery, still `AtLeastOnce`.
/// `emit_final` retires an element so the queue drains. The still-`AtLeastOnce` output
/// is observed through a downstream `assume_retries` (`SimReceiver` deliberately offers
/// exact assertions only for `ExactlyOnce` streams), here with every slot at
/// cardinality 1.
#[test]
fn scripted_top_level_alo_ordering_emits_delayed_redeliveries() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let ordering: OrderingHook<u32, Unbounded, AtLeastOnce> = flow.sim_hook();
    let retries: RetriesHook<u32, TotalOrder> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, NoOrder, ExactlyOnce>();
    let output = input
        .weaken_retries::<AtLeastOnce>()
        .assume_ordering::<TotalOrder>(nondet!(
            /// scripted
            hook = ordering
        ))
        .assume_retries::<ExactlyOnce>(nondet!(
            /// scripted
            hook = retries
        ))
        .sim_output();

    flow.sim().deterministic(async || {
        ordering.auto_pause();
        retries.auto_pause();
        in_send.send_many_unordered([1, 2]);
        ordering.emit(1).await;
        retries.release_final([1]).await;
        ordering.emit(2).await;
        retries.release_final([2]).await;
        ordering.emit_final(1).await;
        retries.release_final([1]).await;
        ordering.emit_final(2).await;
        retries.release_final([2]).await;
        output.assert_yields_only([1, 2, 1, 2]).await;
    });
}

/// An element released with `emit` (not `emit_final`) stays buffered: a script that
/// never retires it leaves the hook with pending input and no decision, which the
/// forgotten-hook check reports like any other withheld buffering.
#[test]
#[should_panic(expected = "scripted hook has buffered input but no decision")]
fn scripted_top_level_alo_ordering_unretired_element_is_forgotten() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let ordering: OrderingHook<u32, Unbounded, AtLeastOnce> = flow.sim_hook();
    let retries: RetriesHook<u32, TotalOrder> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, NoOrder, ExactlyOnce>();
    let output = input
        .weaken_retries::<AtLeastOnce>()
        .assume_ordering::<TotalOrder>(nondet!(
            /// scripted
            hook = ordering
        ))
        .assume_retries::<ExactlyOnce>(nondet!(
            /// scripted
            hook = retries
        ))
        .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many_unordered([1]);
        // 1 is never retired with `emit_final`: the ordering hook still holds it, with
        // no decision and no declared pause, at the next scheduling boundary.
        ordering.emit(1).await;
        retries.release_final([1]).await;
        output.assert_yields_only([1]).await;
    });
}

/// The decision immediately after an `emit` may not name the same value again when only
/// one buffered element matches it: an adjacent duplicate slot denotes the same
/// at-least-once collection (the cardinality dimension belongs to `assume_retries`), so
/// the mis-stated script fails loudly.
#[test]
#[should_panic(expected = "cannot be released twice in a row")]
fn scripted_top_level_alo_ordering_adjacent_reemit_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let ordering: OrderingHook<u32, Unbounded, AtLeastOnce> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, NoOrder, ExactlyOnce>();
    let _output = input
        .weaken_retries::<AtLeastOnce>()
        .assume_ordering::<TotalOrder>(nondet!(
            /// scripted
            hook = ordering
        ))
        .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many_unordered([1, 2]);
        ordering.emit(1).await;
        // Only one buffered element equals 1, and it just took a slot.
        ordering.emit_final(1).await;
    });
}

/// Decisions name values, not individual elements, so with two equal elements buffered
/// the adjacent slots of `emit(1); emit_final(1)` belong to different elements — legal —
/// and the `emit_final` retires the whole value class (both elements, two slots total).
#[test]
fn scripted_top_level_alo_ordering_shared_value_adjacent_slots() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let ordering: OrderingHook<u32, Unbounded, AtLeastOnce> = flow.sim_hook();
    let retries: RetriesHook<u32, TotalOrder> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, NoOrder, ExactlyOnce>();
    let output = input
        .weaken_retries::<AtLeastOnce>()
        .assume_ordering::<TotalOrder>(nondet!(
            /// scripted
            hook = ordering
        ))
        .assume_retries::<ExactlyOnce>(nondet!(
            /// scripted
            hook = retries
        ))
        .sim_output();

    flow.sim().deterministic(async || {
        ordering.auto_pause();
        retries.auto_pause();
        in_send.send_many_unordered([1, 1]);
        ordering.emit(1).await; // slot 1 (adjacency ok: two buffered elements share 1)
        retries.release_final([1]).await;
        ordering.emit_final(1).await; // slot 2, consuming both buffered 1s
        retries.release_final([1]).await;
        output.assert_yields_only([1, 1]).await;
    });
}

/// `emit_final` retires a value's entire class, so every buffered element equal to it
/// must have a slot: retiring two buffered 1s with a single slot is a loss, which
/// at-least-once does not permit.
#[test]
#[should_panic(expected = "every element must be emitted at least once")]
fn scripted_top_level_alo_ordering_final_must_cover_all_equal_elements() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let ordering: OrderingHook<u32, Unbounded, AtLeastOnce> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, NoOrder, ExactlyOnce>();
    let _output = input
        .weaken_retries::<AtLeastOnce>()
        .assume_ordering::<TotalOrder>(nondet!(
            /// scripted
            hook = ordering
        ))
        .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many_unordered([1, 1]);
        ordering.emit_final(1).await;
    });
}

/// Observing order then retries explores the same state space as observing retries then
/// order, with an appropriate selection of scripted decisions: both chains realize the
/// physical sequence `10 20 20 10 20` from the input `{10, 20}`.
///
/// - Order → retries: the ordering hook emits the slot sequence `10 20 10 20` (each
///   element occupies two non-adjacent slots), and the retries hook releases the second
///   slot as two back-to-back copies.
/// - Retries → order: the retries hook releases 10 with 2 copies and 20 with 3 copies,
///   producing a `NoOrder + ExactlyOnce` multiset whose five now-distinct elements the
///   downstream ordering hook arranges arbitrarily — including adjacently.
#[test]
fn scripted_order_then_retries_matches_retries_then_order() {
    let target = [10u32, 20, 20, 10, 20];

    // Chain 1: assume_ordering (AtLeastOnce) then assume_retries (TotalOrder).
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let ordering: OrderingHook<u32, Unbounded, AtLeastOnce> = flow.sim_hook();
    let retries: RetriesHook<u32, TotalOrder> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, NoOrder, ExactlyOnce>();
    let output = input
        .weaken_retries::<AtLeastOnce>()
        .assume_ordering::<TotalOrder>(nondet!(
            /// scripted
            hook = ordering
        ))
        .assume_retries::<ExactlyOnce>(nondet!(
            /// scripted
            hook = retries
        ))
        .sim_output();

    flow.sim().deterministic(async || {
        // Both hooks hold buffered input across the other hook's actions.
        ordering.auto_pause();
        retries.auto_pause();
        in_send.send_many_unordered([10, 20]);

        ordering.emit(10).await; // slot 1: 10 (kept for re-emission)
        retries.release_final([10]).await;
        ordering.emit(20).await; // slot 2: 20 (kept for re-emission)
        retries.release_final([20, 20]).await; // ... expanded to two adjacent copies
        ordering.emit_final(10).await; // slot 3: the delayed redelivery of 10
        retries.release_final([10]).await;
        ordering.emit_final(20).await; // slot 4: the delayed redelivery of 20
        retries.release_final([20]).await;

        output.assert_yields_only(target).await;
    });

    // Chain 2: assume_retries (NoOrder) then assume_ordering (ExactlyOnce).
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let retries: RetriesHook<u32, NoOrder> = flow.sim_hook();
    let ordering: OrderingHook<u32> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, NoOrder, ExactlyOnce>();
    let output = input
        .weaken_retries::<AtLeastOnce>()
        .assume_retries::<ExactlyOnce>(nondet!(
            /// scripted
            hook = retries
        ))
        .assume_ordering::<TotalOrder>(nondet!(
            /// scripted
            hook = ordering
        ))
        .sim_output();

    flow.sim().deterministic(async || {
        retries.auto_pause();
        ordering.auto_pause();
        in_send.send_many_unordered([10, 20]);

        retries.release(10, 2).await;
        retries.release(20, 3).await;
        for value in target {
            ordering.next(value).await;
        }

        output.assert_yields_only(target).await;
    });
}

/// An in-tick `assume_retries` on a `NoOrder` stream is scripted with a single `release`
/// decision covering the tick's complete input: every received value at least once, only
/// received values, order irrelevant.
#[test]
fn scripted_inline_retries_release() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<u32, NoOrder> = flow.sim_hook();
    let retries: RetriesHook<u32, NoOrder, Bounded> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, NoOrder, ExactlyOnce>();
    let output = sliced! {
        let b = use::batch(input, nondet!(/** scripted */ hook = batch_hook));
        b.weaken_retries::<AtLeastOnce>()
            .assume_retries::<ExactlyOnce>(nondet!(/** scripted */ hook = retries))
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many_unordered([1, 2]);
        batch_hook.release_values([1, 2]).await;
        retries.release([2, 1, 1]).await;
        output.assert_yields_only_unordered([2, 1, 1]).await;
    });
}

/// An in-tick retries decision that drops a pending value is rejected: at-least-once
/// permits duplicates, not losses.
#[test]
#[should_panic(expected = "must release every received value at least once")]
fn scripted_inline_retries_missing_value_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<u32, NoOrder> = flow.sim_hook();
    let retries: RetriesHook<u32, NoOrder, Bounded> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, NoOrder, ExactlyOnce>();
    let _output = sliced! {
        let b = use::batch(input, nondet!(/** scripted */ hook = batch_hook));
        b.weaken_retries::<AtLeastOnce>()
            .assume_retries::<ExactlyOnce>(nondet!(/** scripted */ hook = retries))
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many_unordered([1, 2]);
        batch_hook.release_values([1, 2]).await;
        retries.release([1, 1]).await;
    });
}

/// An in-tick `assume_retries` on a `TotalOrder` stream must release the input in order,
/// with each value repeated back-to-back one or more times.
#[test]
fn scripted_inline_ordered_retries_adjacent_expansion() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<u32> = flow.sim_hook();
    let retries: RetriesHook<u32, TotalOrder, Bounded> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let output = sliced! {
        let b = use::batch(input, nondet!(/** scripted */ hook = batch_hook));
        b.weaken_retries::<AtLeastOnce>()
            .assume_retries::<ExactlyOnce>(nondet!(/** scripted */ hook = retries))
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([1, 2]);
        batch_hook.release(2).await;
        retries.release([1, 1, 2]).await;
        output.assert_yields_only([1, 1, 2]).await;
    });
}

/// On a `TotalOrder` stream a copy cannot be delayed past a later value: `[1, 2, 1]`
/// from input `[1, 2]` is a *different collection* (an extra slot for 1), mintable only
/// where the order dimension is observed, not at `assume_retries`.
#[test]
#[should_panic(expected = "a value may only repeat back-to-back")]
fn scripted_inline_ordered_retries_delayed_copy_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<u32> = flow.sim_hook();
    let retries: RetriesHook<u32, TotalOrder, Bounded> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let _output = sliced! {
        let b = use::batch(input, nondet!(/** scripted */ hook = batch_hook));
        b.weaken_retries::<AtLeastOnce>()
            .assume_retries::<ExactlyOnce>(nondet!(/** scripted */ hook = retries))
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([1, 2]);
        batch_hook.release(2).await;
        retries.release([1, 2, 1]).await;
    });
}

/// An in-tick `assume_ordering` on an at-least-once stream takes the complete slot
/// sequence in one decision: each value may occupy several **non-adjacent** slots, and
/// the scripted sequence is the output order. The still-`AtLeastOnce` output is
/// observed through a downstream in-tick `assume_retries` with every slot at
/// cardinality 1.
#[test]
fn scripted_inline_alo_ordering_emits_slots() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<u32, NoOrder> = flow.sim_hook();
    let ordering: OrderingHook<u32, Bounded, AtLeastOnce> = flow.sim_hook();
    let retries: RetriesHook<u32, TotalOrder, Bounded> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, NoOrder, ExactlyOnce>();
    let output = sliced! {
        let b = use::batch(input, nondet!(/** scripted */ hook = batch_hook));
        b.weaken_retries::<AtLeastOnce>()
            .assume_ordering::<TotalOrder>(nondet!(/** scripted */ hook = ordering))
            .assume_retries::<ExactlyOnce>(nondet!(/** scripted */ hook = retries))
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many_unordered([1, 2]);
        batch_hook.release_values([1, 2]).await;
        ordering.order([2, 1, 2]).await;
        retries.release([2, 1, 2]).await;
        output.assert_yields_only([2, 1, 2]).await;
    });
}

/// An in-tick at-least-once ordering may only emit values that were received: a foreign
/// value is rejected.
#[test]
#[should_panic(expected = "not in the input")]
fn scripted_inline_alo_ordering_foreign_value_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<u32, NoOrder> = flow.sim_hook();
    let ordering: OrderingHook<u32, Bounded, AtLeastOnce> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, NoOrder, ExactlyOnce>();
    let _output = sliced! {
        let b = use::batch(input, nondet!(/** scripted */ hook = batch_hook));
        b.weaken_retries::<AtLeastOnce>()
            .assume_ordering::<TotalOrder>(nondet!(/** scripted */ hook = ordering))
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many_unordered([1, 2]);
        batch_hook.release_values([1, 2]).await;
        ordering.order([1, 2, 3]).await;
    });
}

/// An in-tick at-least-once ordering may not give a value's sole buffered element
/// adjacent slots: the adjacent duplicate is redundant (per-slot cardinality belongs to
/// `assume_retries`), so the mis-stated script fails loudly.
#[test]
#[should_panic(expected = "cannot appear twice in a row")]
fn scripted_inline_alo_ordering_sole_element_adjacent_slots_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<u32, NoOrder> = flow.sim_hook();
    let ordering: OrderingHook<u32, Bounded, AtLeastOnce> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, NoOrder, ExactlyOnce>();
    let _output = sliced! {
        let b = use::batch(input, nondet!(/** scripted */ hook = batch_hook));
        b.weaken_retries::<AtLeastOnce>()
            .assume_ordering::<TotalOrder>(nondet!(/** scripted */ hook = ordering))
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many_unordered([1, 2]);
        batch_hook.release_values([1, 2]).await;
        ordering.order([1, 1, 2]).await;
    });
}

/// Adjacent equal slots are fine when the tick received two equal elements: the
/// adjacent slots then belong to different elements, even though the script (which
/// names values) cannot tell them apart.
#[test]
fn scripted_inline_alo_ordering_shared_value_adjacent_slots() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<u32, NoOrder> = flow.sim_hook();
    let ordering: OrderingHook<u32, Bounded, AtLeastOnce> = flow.sim_hook();
    let retries: RetriesHook<u32, TotalOrder, Bounded> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, NoOrder, ExactlyOnce>();
    let output = sliced! {
        let b = use::batch(input, nondet!(/** scripted */ hook = batch_hook));
        b.weaken_retries::<AtLeastOnce>()
            .assume_ordering::<TotalOrder>(nondet!(/** scripted */ hook = ordering))
            .assume_retries::<ExactlyOnce>(nondet!(/** scripted */ hook = retries))
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many_unordered([1, 1]);
        batch_hook.release_values([1, 1]).await;
        ordering.order([1, 1]).await;
        retries.release([1, 1]).await;
        output.assert_yields_only([1, 1]).await;
    });
}

#[test]
#[should_panic(
    expected = "deterministic simulation requires every at-least-once operator to be bound to a sim hook"
)]
fn unhooked_assume_retries_panics_in_deterministic() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let (_in_send, input) = node.sim_input::<u32, NoOrder, AtLeastOnce>();
    let _output = input
        .assume_retries::<ExactlyOnce>(nondet!(/** deliberately unhooked */))
        .sim_output();

    flow.sim().deterministic(async || {});
}

#[test]
#[should_panic(expected = "`assume_ordering` on an `AtLeastOnce` stream")]
fn unhooked_alo_assume_ordering_panics_in_deterministic() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let (_in_send, input) = node.sim_input::<u32, NoOrder, AtLeastOnce>();
    let _output = input
        .assume_ordering::<TotalOrder>(nondet!(/** deliberately unhooked */))
        .sim_output();

    flow.sim().deterministic(async || {});
}

#[test]
fn scripted_alo_batch_ordered_keep_last_redelivers_in_next_batch() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<u32, TotalOrder, AtLeastOnce> = flow.sim_hook();
    let retries: RetriesHook<u32, TotalOrder, Bounded> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let output = sliced! {
        let b = use::batch(input.weaken_retries::<AtLeastOnce>(), nondet!(/** scripted */ hook = batch_hook));
        b.assume_retries::<ExactlyOnce>(nondet!(/** scripted */ hook = retries))
            .fold(q!(|| Vec::new()), q!(|acc, v| acc.push(v)))
            .into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([1, 2, 3]);
        batch_hook.release_values_keep_last([1, 2]).await;
        retries.release([1, 2]).await;
        batch_hook.release_values([2, 3]).await;
        retries.release([2, 3]).await;
        output.assert_yields_only([vec![1, 2], vec![2, 3]]).await;
    });
}

/// A kept element can be kept again.
#[test]
fn scripted_alo_batch_ordered_release_keep_last_positional() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<u32, TotalOrder, AtLeastOnce> = flow.sim_hook();
    let retries: RetriesHook<u32, TotalOrder, Bounded> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let output = sliced! {
        let b = use::batch(input.weaken_retries::<AtLeastOnce>(), nondet!(/** scripted */ hook = batch_hook));
        b.assume_retries::<ExactlyOnce>(nondet!(/** scripted */ hook = retries))
            .fold(q!(|| Vec::new()), q!(|acc, v| acc.push(v)))
            .into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([1, 2]);
        batch_hook.release_keep_last(1).await;
        retries.release([1]).await;
        batch_hook.release_keep_last(1).await;
        retries.release([1]).await;
        batch_hook.release(2).await;
        retries.release([1, 2]).await;
        output
            .assert_yields_only([vec![1], vec![1], vec![1, 2]])
            .await;
    });
}

#[test]
#[should_panic(expected = "at least one element must be released to keep its last")]
fn scripted_alo_batch_ordered_keep_last_zero_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<u32, TotalOrder, AtLeastOnce> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let _output = sliced! {
        let b = use::batch(input.weaken_retries::<AtLeastOnce>(), nondet!(/** scripted */ hook = batch_hook));
        b.first().into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([1]);
        batch_hook.release_keep_last(0).await;
    });
}

#[test]
#[should_panic(expected = "scripted hook has buffered input but no decision")]
fn scripted_alo_batch_kept_element_is_forgotten() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<u32, TotalOrder, AtLeastOnce> = flow.sim_hook();
    let retries: RetriesHook<u32, TotalOrder, Bounded> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let output = sliced! {
        let b = use::batch(input.weaken_retries::<AtLeastOnce>(), nondet!(/** scripted */ hook = batch_hook));
        b.assume_retries::<ExactlyOnce>(nondet!(/** scripted */ hook = retries))
            .fold(q!(|| Vec::new()), q!(|acc, v| acc.push(v)))
            .into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([1]);
        batch_hook.release_values_keep_last([1]).await;
        retries.release([1]).await;
        output.assert_yields_only([vec![1]]).await;
    });
}

#[test]
fn scripted_alo_batch_unordered_keep_redelivers_in_later_batch() {
    use crate::properties::manual_proof;

    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<u32, NoOrder, AtLeastOnce> = flow.sim_hook();
    let retries: RetriesHook<u32, NoOrder, Bounded> = flow.sim_hook();
    let ordering: OrderingHook<u32, Bounded> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, NoOrder, ExactlyOnce>();
    let output = sliced! {
        let b = use::batch(input.weaken_retries::<AtLeastOnce>(), nondet!(/** scripted */ hook = batch_hook));
        b.assume_retries::<ExactlyOnce>(nondet!(/** scripted */ hook = retries))
            .fold(
                q!(|| Vec::new()),
                q!(
                    |acc: &mut Vec<u32>, v| {
                        acc.push(v);
                        acc.sort();
                    },
                    commutative = manual_proof!(/** sorted */ hook = ordering)
                ),
            )
            .into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many_unordered([1, 2, 3]);
        batch_hook.release_values_keep([1, 2], [2]).await;
        retries.release([1, 2]).await;
        ordering.order([1, 2]).await;
        batch_hook.release_values([2, 3]).await;
        retries.release([2, 3]).await;
        ordering.order([2, 3]).await;
        output.assert_yields_only([vec![1, 2], vec![2, 3]]).await;
    });
}

#[test]
#[should_panic(expected = "every kept value must be among the released values")]
fn scripted_alo_batch_unordered_keep_not_released_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: BatchHook<u32, NoOrder, AtLeastOnce> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<u32, NoOrder, ExactlyOnce>();
    let _output = sliced! {
        let b = use::batch(input.weaken_retries::<AtLeastOnce>(), nondet!(/** scripted */ hook = batch_hook));
        b.min().into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many_unordered([1, 2]);
        batch_hook.release_values_keep([1], [2]).await;
    });
}

#[test]
fn scripted_alo_keyed_batch_ordered_keep_last_redelivers_in_next_batch() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: KeyedBatchHook<u32, char, TotalOrder, AtLeastOnce> = flow.sim_hook();
    let retries: RetriesHook<(u32, char), NoOrder, Bounded> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<(u32, char), TotalOrder, ExactlyOnce>();
    let output = sliced! {
        let b = use::batch(
            input.into_keyed().weaken_retries::<AtLeastOnce>(),
            nondet!(/** scripted */ hook = batch_hook)
        );
        b.entries()
            .assume_retries::<ExactlyOnce>(nondet!(/** scripted */ hook = retries))
            .sort()
            .collect_vec()
            .into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([(1, 'a'), (2, 'x'), (1, 'b')]);
        batch_hook
            .release_values_keep_last([(1, 'a'), (2, 'x')])
            .await;
        retries.release([(1, 'a'), (2, 'x')]).await;
        // both kept values are redelivered first within their keys
        batch_hook
            .release_values([(1, 'a'), (1, 'b'), (2, 'x')])
            .await;
        retries.release([(1, 'a'), (1, 'b'), (2, 'x')]).await;
        output
            .assert_yields_only([vec![(1, 'a'), (2, 'x')], vec![(1, 'a'), (1, 'b'), (2, 'x')]])
            .await;
    });
}

#[test]
fn scripted_alo_keyed_batch_ordered_release_keep_last_positional() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: KeyedBatchHook<u32, char, TotalOrder, AtLeastOnce> = flow.sim_hook();
    let retries: RetriesHook<(u32, char), NoOrder, Bounded> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<(u32, char), TotalOrder, ExactlyOnce>();
    let output = sliced! {
        let b = use::batch(
            input.into_keyed().weaken_retries::<AtLeastOnce>(),
            nondet!(/** scripted */ hook = batch_hook)
        );
        b.entries()
            .assume_retries::<ExactlyOnce>(nondet!(/** scripted */ hook = retries))
            .sort()
            .collect_vec()
            .into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        batch_hook.auto_pause();
        in_send.send_many([(1, 'a'), (1, 'b'), (2, 'x')]);
        batch_hook.release_keep_last([(1, 2)]).await; // key 2 is untouched
        retries.release([(1, 'a'), (1, 'b')]).await;
        batch_hook.release([(1, 1), (2, 1)]).await; // (1, 'b') redelivered
        retries.release([(1, 'b'), (2, 'x')]).await;
        output
            .assert_yields_only([vec![(1, 'a'), (1, 'b')], vec![(1, 'b'), (2, 'x')]])
            .await;
    });
}

#[test]
#[should_panic(expected = "every named key must release at least one value to keep its last")]
fn scripted_alo_keyed_batch_ordered_keep_last_zero_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: KeyedBatchHook<u32, char, TotalOrder, AtLeastOnce> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<(u32, char), TotalOrder, ExactlyOnce>();
    let _output = sliced! {
        let b = use::batch(
            input.into_keyed().weaken_retries::<AtLeastOnce>(),
            nondet!(/** scripted */ hook = batch_hook)
        );
        b.entries().min().into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([(1, 'a')]);
        batch_hook.release_keep_last([(1, 0)]).await;
    });
}

#[test]
#[should_panic(expected = "scripted hook has buffered input but no decision")]
fn scripted_alo_keyed_batch_kept_value_is_forgotten() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: KeyedBatchHook<u32, char, TotalOrder, AtLeastOnce> = flow.sim_hook();
    let retries: RetriesHook<(u32, char), NoOrder, Bounded> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<(u32, char), TotalOrder, ExactlyOnce>();
    let output = sliced! {
        let b = use::batch(
            input.into_keyed().weaken_retries::<AtLeastOnce>(),
            nondet!(/** scripted */ hook = batch_hook)
        );
        b.entries()
            .assume_retries::<ExactlyOnce>(nondet!(/** scripted */ hook = retries))
            .sort()
            .collect_vec()
            .into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([(1, 'a')]);
        batch_hook.release_values_keep_last([(1, 'a')]).await;
        retries.release([(1, 'a')]).await;
        output.assert_yields_only([vec![(1, 'a')]]).await;
    });
}

#[test]
fn scripted_alo_keyed_batch_unordered_keep_redelivers_in_later_batch() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: KeyedBatchHook<u32, char, NoOrder, AtLeastOnce> = flow.sim_hook();
    let retries: RetriesHook<(u32, char), NoOrder, Bounded> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<(u32, char), NoOrder, ExactlyOnce>();
    let output = sliced! {
        let b = use::batch(
            input.into_keyed().weaken_retries::<AtLeastOnce>(),
            nondet!(/** scripted */ hook = batch_hook)
        );
        b.entries()
            .assume_retries::<ExactlyOnce>(nondet!(/** scripted */ hook = retries))
            .sort()
            .collect_vec()
            .into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many_unordered([(1, 'a'), (1, 'b'), (2, 'x')]);
        batch_hook
            .release_values_keep([(1, 'b'), (2, 'x')], [(2, 'x')])
            .await;
        retries.release([(1, 'b'), (2, 'x')]).await;
        batch_hook.release_values([(1, 'a'), (2, 'x')]).await;
        retries.release([(1, 'a'), (2, 'x')]).await;
        output
            .assert_yields_only([vec![(1, 'b'), (2, 'x')], vec![(1, 'a'), (2, 'x')]])
            .await;
    });
}

#[test]
#[should_panic(expected = "every kept entry must be among the released entries")]
fn scripted_alo_keyed_batch_unordered_keep_not_released_panics() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let batch_hook: KeyedBatchHook<u32, char, NoOrder, AtLeastOnce> = flow.sim_hook();
    let (in_send, input) = node.sim_input::<(u32, char), NoOrder, ExactlyOnce>();
    let _output = sliced! {
        let b = use::batch(
            input.into_keyed().weaken_retries::<AtLeastOnce>(),
            nondet!(/** scripted */ hook = batch_hook)
        );
        b.entries().min().into_stream()
    }
    .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many_unordered([(1, 'a'), (2, 'x')]);
        batch_hook.release_values_keep([(1, 'a')], [(2, 'x')]).await;
    });
}

/// A scripted lossy TCP channel: the transport preserves the order of delivered
/// messages, so each decision resolves the **front** of the in-flight queue —
/// `deliver(value)` releases it to the destination and `lose(value)` consumes it
/// without delivering. Decisions may be scripted before the messages exist; the
/// channel resolves each one at the first moment it can be honored.
#[test]
fn scripted_lossy_tcp_channel_delivers_and_drops() {
    use crate::networking::TCP;

    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let node2 = flow.process::<()>();
    let loss: LossHook<u32> = flow.sim_hook();

    let (in_send, input) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let output = input
        .send(
            &node2,
            TCP.lossy(nondet!(
                /// scripted
                hook = loss
            ))
            .bincode(),
        )
        .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([1, 2, 3]);
        loss.deliver(1).await;
        loss.lose(2).await;
        loss.deliver(3).await;
        output.assert_yields_only([1, 3]).await;
    });
}

/// On a TCP lossy channel, `deliver`/`lose` must name the front of the in-flight
/// queue: delivered messages preserve send order, so a mismatching front can never be
/// resolved ahead of the named value and the decision is permanently stuck.
#[test]
#[should_panic(expected = "deliver/lose: the named value did not match the front")]
fn scripted_lossy_tcp_front_mismatch_panics() {
    use crate::networking::TCP;

    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let node2 = flow.process::<()>();
    let loss: LossHook<u32> = flow.sim_hook();

    let (in_send, input) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let _output = input
        .send(
            &node2,
            TCP.lossy(nondet!(
                /// scripted
                hook = loss
            ))
            .bincode(),
        )
        .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([1, 2]);
        loss.deliver(2).await;
    });
}

/// `deliver_next()` / `lose_next()` are the positional forms of `deliver` / `lose` on a
/// TCP lossy channel: they resolve the front of the in-flight queue without asserting
/// its value.
#[test]
fn scripted_lossy_tcp_positional_decisions() {
    use crate::networking::TCP;

    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let node2 = flow.process::<()>();
    let loss: LossHook<u32> = flow.sim_hook();

    let (in_send, input) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let output = input
        .send(
            &node2,
            TCP.lossy(nondet!(
                /// scripted
                hook = loss
            ))
            .bincode(),
        )
        .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([1, 2, 3]);
        loss.lose_next().await;
        loss.deliver_next().await;
        loss.lose_next().await;
        output.assert_yields_only([2]).await;
    });
}

/// A scripted lossy UDP channel provides no ordering, so any in-flight message may be
/// named: delivery order is part of the decision, and the losses are injected wherever
/// the script says.
#[test]
fn scripted_lossy_udp_channel_reorders_and_drops() {
    use crate::networking::UDP;

    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let node2 = flow.process::<()>();
    let loss: LossHook<u32, NoOrder> = flow.sim_hook();

    let (in_send, input) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let output = input
        .send(
            &node2,
            UDP.lossy(nondet!(
                /// scripted
                hook = loss
            ))
            .bincode(),
        )
        .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([1, 2, 3]);
        // 3 is not the oldest in-flight message: UDP decisions may name any of them.
        loss.deliver(3).await;
        loss.lose(1).await;
        loss.deliver(2).await;
        output.assert_yields_only_unordered([3, 2]).await;
    });
}

/// An in-flight message with no scripted fate is a forgotten hook, reported like any
/// other scripted hook holding undecided input: a lossy channel's script must resolve
/// every message (or declare the buffering with the pause family).
#[test]
#[should_panic(expected = "scripted hook has buffered input but no decision")]
fn scripted_lossy_channel_forgotten_message_errors() {
    use crate::networking::TCP;

    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let node2 = flow.process::<()>();
    let loss: LossHook<u32> = flow.sim_hook();

    let (in_send, input) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let output = input
        .send(
            &node2,
            TCP.lossy(nondet!(
                /// scripted
                hook = loss
            ))
            .bincode(),
        )
        .sim_output();

    flow.sim().deterministic(async || {
        in_send.send_many([1, 2]);
        loss.deliver(1).await;
        // 2 is left in flight with no decision.
        output.assert_yields_only([1]).await;
    });
}

/// The pause family declares in-flight buffering on purpose: while paused, the channel
/// holds its messages without tripping the forgotten-hook check, and later decisions
/// resolve them one by one.
#[test]
fn scripted_lossy_channel_pause_holds_messages() {
    use crate::networking::TCP;

    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let node2 = flow.process::<()>();
    let loss: LossHook<u32> = flow.sim_hook();

    let (in_send, input) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let output = input
        .send(
            &node2,
            TCP.lossy(nondet!(
                /// scripted
                hook = loss
            ))
            .bincode(),
        )
        .sim_output();

    flow.sim().deterministic(async || {
        loss.auto_pause();
        in_send.send_many([1, 2]);

        loss.pause_until_count(2).await;
        loss.deliver(1).await;
        output.assert_yields([1]).await;

        // 2 stays in flight under the standing `auto_pause` hold until scripted.
        loss.deliver(2).await;
        output.assert_yields_only([2]).await;
    });
}

/// A lossy channel may legally drop every message, so the simulator cannot explore its
/// non-determinism autonomously: a `TCP.lossy` channel that is not bound to a sim hook
/// is a build-time error under simulation.
#[test]
#[should_panic(expected = "a lossy network channel may drop any of its messages")]
fn unhooked_lossy_tcp_channel_panics_at_build() {
    use crate::networking::TCP;

    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let node2 = flow.process::<()>();

    let (_in_send, input) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let _output = input
        .send(
            &node2,
            TCP.lossy(nondet!(/** deliberately unhooked */)).bincode(),
        )
        .sim_output();

    flow.sim().deterministic(async || {});
}

/// Like [`unhooked_lossy_tcp_channel_panics_at_build`], for `UDP.lossy`.
#[test]
#[should_panic(expected = "a lossy network channel may drop any of its messages")]
fn unhooked_lossy_udp_channel_panics_at_build() {
    use crate::networking::UDP;

    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let node2 = flow.process::<()>();

    let (_in_send, input) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let _output = input
        .send(
            &node2,
            UDP.lossy(nondet!(/** deliberately unhooked */)).bincode(),
        )
        .sim_output();

    flow.sim().deterministic(async || {});
}

/// A lossy channel **to a cluster** gives every recipient member its own channel
/// instance: the handle's trailing scope is `OnCluster`, and `.on(recipient)` selects
/// which member's in-flight queue a decision resolves — losses are injected per
/// recipient, independently.
#[test]
fn scripted_lossy_o2m_channel_scripted_per_recipient() {
    use crate::networking::TCP;
    use crate::sim_hooks::OnProcess;

    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let cluster = flow.cluster::<(), u32>();
    let loss: LossHook<u32, TotalOrder, OnProcess, OnCluster> = flow.sim_hook();

    let (in_send, input) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let output = input
        .map(q!(|x| (crate::location::MemberId::from_raw_id(x % 2), x)))
        .into_keyed()
        .demux(
            &cluster,
            TCP.lossy(nondet!(
                /// scripted
                hook = loss
            ))
            .bincode(),
        )
        .sim_cluster_output();

    flow.sim()
        .with_cluster_size(&cluster, 2)
        .deterministic(async || {
            // Each member's channel instance holds in-flight messages across the
            // *other* member's scripted groups; declare that standing buffering per
            // member.
            loss.on(0).auto_pause();
            loss.on(1).auto_pause();

            // Member 0's channel receives [0, 2]; member 1's receives [1, 3].
            in_send.send_many([0, 1, 2, 3]);

            loss.on(0).deliver(0).await;
            loss.on(1).lose(1).await;
            loss.on(0).lose(2).await;
            loss.on(1).deliver(3).await;

            assert_eq!(output.next(0).await, 0);
            assert_eq!(output.next(1).await, 3);
        });
}

/// A lossy TCP channel **from a cluster** carries each sender's messages over that
/// sender's own connection: decisions name `(sender, value)`, each sender's queue is
/// resolved front-first (only losses are injected within a sender), and the
/// interleaving across senders is part of the decision.
#[test]
fn scripted_lossy_m2o_channel_names_sender() {
    use crate::location::MemberId;
    use crate::networking::TCP;

    let mut flow = FlowBuilder::new();
    let cluster = flow.cluster::<(), u32>();
    let node = flow.process::<()>();
    let loss: LossHook<u32, TotalOrder, OnCluster> = flow.sim_hook();

    let (in_send, input) = cluster.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let output = input
        .send(
            &node,
            TCP.lossy(nondet!(
                /// scripted
                hook = loss
            ))
            .bincode(),
        )
        .entries()
        .sim_output();

    flow.sim()
        .with_cluster_size(&cluster, 2)
        .deterministic(async || {
            in_send.send_many([(0, 1), (0, 2), (1, 3)]);

            // Sender 1's message may be resolved between sender 0's: cross-sender
            // interleaving is part of the decision.
            loss.deliver(0, 1).await;
            loss.deliver(1, 3).await;
            loss.lose(0, 2).await;

            output
                .assert_yields_only_unordered([
                    (MemberId::from_raw_id(0), 1),
                    (MemberId::from_raw_id(1), 3),
                ])
                .await;
        });
}

/// On a TCP lossy channel from a cluster, `deliver`/`lose` must name the front of the
/// **named sender's** queue: each sender's delivered messages preserve its send order,
/// so a mismatching front for that sender can never be resolved ahead of the named
/// value and the decision is permanently stuck.
#[test]
#[should_panic(expected = "the named value did not match the front of that sender's")]
fn scripted_lossy_m2o_sender_front_mismatch_panics() {
    use crate::networking::TCP;

    let mut flow = FlowBuilder::new();
    let cluster = flow.cluster::<(), u32>();
    let node = flow.process::<()>();
    let loss: LossHook<u32, TotalOrder, OnCluster> = flow.sim_hook();

    let (in_send, input) = cluster.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let _output = input
        .send(
            &node,
            TCP.lossy(nondet!(
                /// scripted
                hook = loss
            ))
            .bincode(),
        )
        .entries()
        .sim_output();

    flow.sim()
        .with_cluster_size(&cluster, 2)
        .deterministic(async || {
            in_send.send_many([(0, 1), (0, 2)]);
            loss.lose(0, 2).await;
        });
}

/// A lossy UDP channel from a cluster provides no ordering even within a sender: any of
/// the named sender's in-flight messages may be resolved, so a sender's later message
/// can be delivered before its earlier one.
#[test]
fn scripted_lossy_udp_m2o_reorders_within_sender() {
    use crate::location::MemberId;
    use crate::networking::UDP;

    let mut flow = FlowBuilder::new();
    let cluster = flow.cluster::<(), u32>();
    let node = flow.process::<()>();
    let loss: LossHook<u32, NoOrder, OnCluster> = flow.sim_hook();

    let (in_send, input) = cluster.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let output = input
        .send(
            &node,
            UDP.lossy(nondet!(
                /// scripted
                hook = loss
            ))
            .bincode(),
        )
        .entries()
        .sim_output();

    flow.sim()
        .with_cluster_size(&cluster, 2)
        .deterministic(async || {
            in_send.send_many([(0, 1), (0, 2), (1, 3)]);

            // 2 is not the front of sender 0's queue: UDP decisions may name any of
            // the sender's in-flight messages.
            loss.deliver(0, 2).await;
            loss.lose(0, 1).await;
            loss.deliver(1, 3).await;

            output
                .assert_yields_only_unordered([
                    (MemberId::from_raw_id(0), 2),
                    (MemberId::from_raw_id(1), 3),
                ])
                .await;
        });
}

/// A lossy cluster-to-cluster channel composes both dimensions: `.on(recipient)`
/// selects the recipient member's channel instance, and each decision names the
/// `(sender, value)` to resolve on it.
#[test]
fn scripted_lossy_m2m_channel_scripts_both_endpoints() {
    use crate::networking::TCP;

    let mut flow = FlowBuilder::new();
    let cluster = flow.cluster::<(), u32>();
    let cluster2 = flow.cluster::<(), u32>();
    let loss: LossHook<u32, TotalOrder, OnCluster, OnCluster> = flow.sim_hook();

    let (in_send, input) = cluster.sim_input::<u32, TotalOrder, ExactlyOnce>();
    let output = input
        .map(q!(|x| (crate::location::MemberId::from_raw_id(x % 2), x)))
        .into_keyed()
        .demux(
            &cluster2,
            TCP.lossy(nondet!(
                /// scripted
                hook = loss
            ))
            .bincode(),
        )
        .values()
        .sim_cluster_output();

    flow.sim()
        .with_cluster_size(&cluster, 2)
        .with_cluster_size(&cluster2, 2)
        .deterministic(async || {
            // Each recipient member's channel instance holds in-flight messages across
            // the *other* member's scripted groups.
            loss.on(0).auto_pause();
            loss.on(1).auto_pause();

            // Sender 0 sends 0 and 2 to recipient 0; sender 1 sends 1 to recipient 1.
            in_send.send_many([(0, 0), (0, 2), (1, 1)]);

            loss.on(0).deliver(0, 0).await;
            loss.on(1).deliver(1, 1).await;
            loss.on(0).lose(0, 2).await;

            assert_eq!(output.collect_n_sorted_only::<Vec<_>>(0, 1).await, vec![0]);
            assert_eq!(output.collect_n_sorted_only::<Vec<_>>(1, 1).await, vec![1]);
        });
}
