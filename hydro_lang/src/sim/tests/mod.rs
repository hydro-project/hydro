use serde::{Deserialize, Serialize};
use stageleft::q;

use crate::live_collections::sliced::sliced;
use crate::live_collections::stream::{ExactlyOnce, TotalOrder};
use crate::location::{Location, Process};
use crate::nondet::nondet;
use crate::prelude::FlowBuilder;
use crate::sim::{SimReceiver, SimSender};

mod trophies;

// Test is currently broken in nightly.
#[cfg(not(nightly))]
#[test]
#[should_panic]
#[cfg_attr(not(target_os = "linux"), ignore = "sim reproducer is Linux-only")]
fn sim_crash_in_output() {
    use bytes::Bytes;

    // run as PATH="$PATH:." cargo sim -p hydro_lang --features sim -- sim_crash_in_output
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();

    let (in_send, input) = node.sim_input();
    let out_recv: SimReceiver<Bytes, TotalOrder, ExactlyOnce> = input.sim_output();

    flow.sim().fuzz(async || {
        in_send.send(bolero::any::<Vec<u8>>().into());

        let x = out_recv.next().await;
        assert!(
            !(!x.is_empty()
                && x[0] == 42
                && x.len() > 1
                && x[1] == 43
                && x.len() > 2
                && x[2] == 44),
            "boom"
        )
    });
}

// Test is currently broken in nightly.
#[cfg(not(nightly))]
#[test]
#[should_panic]
#[cfg_attr(not(target_os = "linux"), ignore = "sim reproducer is Linux-only")]
fn sim_crash_in_output_with_filter() {
    use bytes::Bytes;

    // run as PATH="$PATH:." cargo sim -p hydro_lang --features sim -- sim_crash_in_output_with_filter
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();

    let (in_send, input) = node.sim_input::<Bytes, _, _>();

    let out_recv = input
        .filter(q!(|x| x.len() > 1 && x[0] == 42 && x[1] == 43))
        .sim_output();

    flow.sim().fuzz(async || {
        in_send.send(bolero::any::<Vec<u8>>().into());

        if let Some(x) = out_recv.try_next().await
            && x.len() > 2
            && x[2] == 44
        {
            panic!("boom");
        }
    });
}

#[test]
fn sim_batch_preserves_order_fuzzed() {
    // uses RNG fuzzing in CI
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();

    let (in_send, input) = node.sim_input();

    let tick = node.tick();
    let out_recv = input
        .batch(&tick, nondet!(/** test */))
        .all_ticks()
        .sim_output();

    flow.sim().fuzz(async || {
        in_send.send(1);
        in_send.send(2);
        in_send.send(3);

        assert_eq!(out_recv.next().await, 1);
        assert_eq!(out_recv.next().await, 2);
        assert_eq!(out_recv.next().await, 3);
        assert!(out_recv.try_next().await.is_none());
    });
}

fn fuzzed_batching_program<'a>(
    node: Process<'a>,
) -> (
    SimSender<i32, TotalOrder, ExactlyOnce>,
    SimReceiver<i32, TotalOrder, ExactlyOnce>,
) {
    let tick = node.tick();

    let (in_send, input) = node.sim_input();

    let out_recv = input
        .batch(&tick, nondet!(/** test */))
        .fold(q!(|| 0), q!(|acc, v| *acc += v))
        .all_ticks()
        .sim_output();
    (in_send, out_recv)
}

fn fuzzed_batching_program_sliced<'a>(
    node: Process<'a>,
) -> (
    SimSender<i32, TotalOrder, ExactlyOnce>,
    SimReceiver<i32, TotalOrder, ExactlyOnce>,
) {
    let (in_send, input) = node.sim_input();

    let out_recv = sliced! {
        let batch = use::batch(input, nondet!(/** test */));
        batch.fold(q!(|| 0), q!(|acc, v| *acc += v)).into_stream()
    }
    .sim_output();
    (in_send, out_recv)
}

#[test]
#[should_panic]
fn sim_crash_with_fuzzed_batching() {
    // run as PATH="$PATH:." cargo sim -p hydro_lang --features sim -- sim_crash_with_fuzzed_batching
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let (in_send, out_recv) = fuzzed_batching_program(node);

    // takes forever with exhaustive, but should complete quickly with fuzz
    flow.sim().fuzz(async || {
        for _ in 0..1000 {
            in_send.send(456); // the fuzzer should put these some batches
        }

        in_send.send(100);
        in_send.send(23); // the fuzzer must put these in one batch

        in_send.send(99); // the fuzzer must put this in a later batch

        while let Some(out) = out_recv.try_next().await {
            if out == 456 {
                // make sure exhaustive can't catch the bug by using trivial (size 1) batches
                return;
            } else if out == 123 {
                panic!("boom");
            }
        }
    });
}

#[test]
#[cfg_attr(target_os = "windows", ignore = "trace locations broken on Windows")]
fn trace_for_fuzzed_batching() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();

    let (in_send, out_recv) = fuzzed_batching_program(node);

    let repro_bytes = std::fs::read(
        "./src/sim/tests/sim-failures/hydro_lang__sim__tests__sim_crash_with_fuzzed_batching.bin",
    )
    .unwrap();

    let mut log_out = Vec::new();
    colored::control::set_override(false);

    flow.sim()
        .compiled()
        .fuzz_repro(repro_bytes, async |compiled| {
            compiled
                .run_with_scheduler_and_logger(&mut log_out, async move {
                    for _ in 0..1000 {
                        in_send.send(456); // the fuzzer should put these some batches
                    }

                    in_send.send(100);
                    in_send.send(23); // the fuzzer must put these in one batch

                    in_send.send(99); // the fuzzer must put this in a later batch

                    while let Some(out) = out_recv.try_next().await {
                        if out == 456 {
                            // make sure exhaustive can't catch the bug by using trivial (size 1) batches
                            return;
                        } else if out == 123 {
                            // don't actually panic so that we can get the trace
                            return;
                        }
                    }
                })
                .await;
        });

    let log_str = String::from_utf8(log_out).unwrap();
    hydro_build_utils::assert_snapshot!(log_str);
}

#[test]
#[cfg_attr(target_os = "windows", ignore = "trace locations broken on Windows")]
fn trace_for_fuzzed_batching_sliced() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();

    let (in_send, out_recv) = fuzzed_batching_program_sliced(node);

    let repro_bytes = std::fs::read(
        "./src/sim/tests/sim-failures/hydro_lang__sim__tests__sim_crash_with_fuzzed_batching.bin",
    )
    .unwrap();

    let mut log_out = Vec::new();
    colored::control::set_override(false);

    flow.sim()
        .compiled()
        .fuzz_repro(repro_bytes, async |compiled| {
            compiled
                .run_with_scheduler_and_logger(&mut log_out, async move {
                    for _ in 0..1000 {
                        in_send.send(456); // the fuzzer should put these some batches
                    }

                    in_send.send(100);
                    in_send.send(23); // the fuzzer must put these in one batch

                    in_send.send(99); // the fuzzer must put this in a later batch

                    while let Some(out) = out_recv.try_next().await {
                        if out == 456 {
                            // make sure exhaustive can't catch the bug by using trivial (size 1) batches
                            return;
                        } else if out == 123 {
                            // don't actually panic so that we can get the trace
                            return;
                        }
                    }
                })
                .await;
        });

    let log_str = String::from_utf8(log_out).unwrap();
    hydro_build_utils::assert_snapshot!(log_str);
}

#[derive(Serialize, Deserialize)]
struct Test {}

#[test]
fn sim_batch_nondebuggable_type() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();

    let (in_send, input) = node.sim_input::<_, TotalOrder, _>();

    let tick = node.tick();
    let _out_recv = input
        .batch(&tick, nondet!(/** test */))
        .count()
        .all_ticks()
        .sim_output();

    flow.sim().exhaustive(async || {
        in_send.send(Test {});
        let _: Vec<_> = _out_recv.collect().await;
    });
}

#[test]
fn sim_embedded_send() {
    use crate::networking::EMBEDDED;

    let mut flow = FlowBuilder::new();
    let p1 = flow.process::<()>();
    let p2 = flow.process::<()>();

    let (in_send, input) = p1.sim_input::<i32, _, _>();
    // An `EMBEDDED` channel leaves serialization to external code; in the simulator the raw
    // value is carried directly through the in-memory channel.
    let out_recv = input
        .send(
            &p2,
            EMBEDDED
                .never_reorders()
                .never_duplicates()
                .never_drops()
                .name("ch"),
        )
        .map(q!(|x| x * 10))
        .sim_output();

    flow.sim().exhaustive(async || {
        in_send.send(1);
        in_send.send(2);
        let all: Vec<i32> = out_recv.collect().await;
        assert_eq!(all, vec![10, 20]);
    });
}

#[test]
fn sim_cluster_e2m_m2e() {
    let mut flow = FlowBuilder::new();
    let cluster = flow.cluster::<(), u32>();

    let (in_send, input) = cluster.sim_input::<i32, _, _>();
    let out_recv = input.map(q!(|x| x * 10)).sim_cluster_output();

    flow.sim()
        .with_cluster_size(&cluster, 3)
        .exhaustive(async || {
            // Send values to specific cluster members
            in_send.send(0, 1); // member 0 gets 1
            in_send.send(1, 2); // member 1 gets 2
            in_send.send(2, 3); // member 2 gets 3

            // Each member multiplies by 10
            assert_eq!(out_recv.next(0).await, 10);
            assert_eq!(out_recv.next(1).await, 20);
            assert_eq!(out_recv.next(2).await, 30);
        });
}
#[test]
fn sim_cluster_unordered_input() {
    use crate::live_collections::stream::NoOrder;

    let mut flow = FlowBuilder::new();
    let cluster = flow.cluster::<(), u32>();

    // Create a cluster input that is semantically unordered, driven directly
    // via `send_many_unordered` without needing to `weaken_ordering` afterwards.
    let (in_send, input) = cluster.sim_input::<i32, NoOrder, ExactlyOnce>();

    // Batch the unordered input through a tick via `sliced!` so the simulator
    // explores the different interleavings of the unordered arrivals.
    let out_recv = sliced! {
        let batch = use::batch(input, nondet!(/** test */));
        batch.map(q!(|x| x * 10))
    }
    .sim_cluster_output();

    let count = flow
        .sim()
        .with_cluster_size(&cluster, 2)
        .exhaustive(async || {
            in_send.send_many_unordered([(0, 1), (0, 2), (1, 3)]);

            let r0 = out_recv.collect_sorted::<Vec<_>>(0).await;
            assert_eq!(r0, vec![10, 20]);

            let r1 = out_recv.collect_sorted::<Vec<_>>(1).await;
            assert_eq!(r1, vec![30]);
        });

    // The two unordered values delivered to member 0 are batched non-deterministically
    // across ticks, so the simulator explores multiple executions.
    assert_eq!(count, 8);
}

#[test]
fn sim_send_after_assert_yields_only() {
    let mut flow = FlowBuilder::new();
    let process = flow.process::<()>();

    let (send_port, input) = process.sim_input();
    let output = input.atomic().end_atomic();
    let out_port = output.sim_output();

    flow.sim().exhaustive(async || {
        send_port.send(1u32);
        out_port.assert_yields_only([1u32]).await;

        // This previously panicked with SendError because the scheduler terminated on quiescence.
        send_port.send(2u32);
        out_port.assert_yields_only([2u32]).await;
    });
}

#[test]
#[should_panic(expected = "unexpected message")]
fn assert_yields_only_catches_extra_value() {
    let mut flow = FlowBuilder::new();
    let process = flow.process::<()>();

    let (send_port, input) = process.sim_input();
    let out_port = input.atomic().end_atomic().sim_output();

    flow.sim().exhaustive(async || {
        send_port.send(1u32);
        send_port.send(2u32);
        // Expects only [1], but stream also produces 2 → should panic
        out_port.assert_yields_only([1u32]).await;
    });
}

/// A two-slice program for testing quiescence handling: the first slice passes the input
/// through, and a second slice counts a clone of the first slice's output, reporting the
/// current count whenever a read request arrives. After `assert_yields`/`assert_yields_only`
/// observes the passed-through messages, the second slice's tick still has the cloned
/// messages buffered, so the simulation cannot settle to quiescence deterministically.
fn two_slice_counter_program(
    process: Process<'_>,
) -> (
    SimSender<u32, TotalOrder, ExactlyOnce>,
    SimReceiver<u32, TotalOrder, ExactlyOnce>,
    SimSender<(), TotalOrder, ExactlyOnce>,
    SimReceiver<i32, TotalOrder, ExactlyOnce>,
) {
    let (send_port, input) = process.sim_input();

    let first_slice_out = sliced! {
        let in_batch = use::batch(input, nondet!(/** test */));
        in_batch
    };

    let first_slice_out_cloned = first_slice_out.clone();
    let (send_read_counter, read_counter) = process.sim_input();
    #[expect(unused_mut, reason = "`mut` is consumed by the `sliced!` macro")]
    let second_slice_count_out = sliced! {
        let mut count = use::state(|l| l.singleton(q!(0)));
        let cloned_batch = use::batch(first_slice_out_cloned, nondet!(/** test */));
        let read_counter_batch = use::batch(read_counter, nondet!(/** test */));

        let count_mut = count.by_mut();
        cloned_batch.for_each(q!(|_| {
            *count_mut += 1
        }));

        read_counter_batch.first().into_stream().map(q!(|_| *count_mut))
    };

    let out_port = first_slice_out.sim_output();
    let second_slice_out_port = second_slice_count_out.sim_output();

    (
        send_port,
        out_port,
        send_read_counter,
        second_slice_out_port,
    )
}

#[test]
fn sim_assert_yields_only_doesnt_trigger_unnecessary_ticks() {
    let mut flow = FlowBuilder::new();
    let process = flow.process::<()>();
    let (send_port, out_port, send_read_counter, second_slice_out_port) =
        two_slice_counter_program(process);

    let mut at_least_one_zero = false;
    flow.sim().exhaustive(async || {
        send_port.send_many([1u32, 2u32]);
        out_port.assert_yields_only([1u32, 2u32]).await;

        send_read_counter.send(());
        let count_first_read = second_slice_out_port.next().await;
        if count_first_read == 0 {
            at_least_one_zero = true;
        }
    });

    assert!(at_least_one_zero);
}

/// When `assert_yields_only` observes extra output, the failure must be attributed to that
/// assertion (via its quiescence check) rather than leaking the extra message into a later
/// assertion. In exhaustive mode, the instance that performs the quiescence check must be
/// explored *first*, so the misattributed failure is never reached.
#[test]
fn sim_assert_yields_only_checks_quiescence_first() {
    let mut flow = FlowBuilder::new();
    let process = flow.process::<()>();

    let (send_port, input) = process.sim_input();
    let out_port = input.atomic().end_atomic().sim_output();

    let mut instances = 0;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        flow.sim().exhaustive(async || {
            instances += 1;
            send_port.send_many([1u32, 2u32, 3u32]);
            // The extra `3` must be caught here by the quiescence check...
            out_port.assert_yields_only([1u32, 2u32]).await;

            // ...and not surface as a mismatch (`expected 4, got 3`) in this later assertion.
            send_port.send(4u32);
            out_port.assert_yields_only([4u32]).await;
        });
    }));

    let panic_msg = *result.unwrap_err().downcast::<String>().unwrap();
    assert!(
        panic_msg.contains("expected termination"),
        "failure was not attributed to the quiescence check: {}",
        panic_msg
    );
    // The failing quiescence check must be explored on the very first instance
    // (bolero replays the failing instance once, hence 2).
    assert_eq!(instances, 2);
}

/// Concurrent receiver awaits (e.g. via `join!`) each hold their own scheduler pause while
/// settling: one of them finishing (or being dropped) must not unpause the scheduler while
/// the other is still settling. This exercises the pause *count* on the quiescence state.
#[test]
fn sim_concurrent_settling_awaits() {
    let mut flow = FlowBuilder::new();
    let process = flow.process::<()>();
    let (send_port, out_port, send_read_counter, second_slice_out_port) =
        two_slice_counter_program(process);

    flow.sim().exhaustive(async || {
        send_port.send_many([1u32, 2u32]);
        send_read_counter.send(());

        let (msgs, count) = futures::join!(
            out_port.collect_n::<Vec<_>>(2),
            second_slice_out_port.next()
        );
        assert_eq!(msgs, vec![1, 2]);
        assert!(count <= 2);
    });
}

/// Outside exhaustive mode there is no forking, so when `assert_yields_only`'s quiescence
/// check has to force pending nondeterministic work (the second slice's buffered ticks), the
/// instance is tainted: sending more input and then receiving output must panic instead of
/// potentially misattributing failures caused by the forced overrun.
#[test]
#[should_panic(expected = "cannot receive more simulator output")]
fn sim_fuzz_forced_quiescence_check_poisons_later_receives() {
    let mut flow = FlowBuilder::new();
    let process = flow.process::<()>();
    let (send_port, out_port, send_read_counter, second_slice_out_port) =
        two_slice_counter_program(process);

    // uses RNG fuzzing when run under `cargo test`
    flow.sim().fuzz(async || {
        send_port.send_many([1u32, 2u32]);
        // The second slice still has the cloned messages buffered, so this check must force
        // its ticks to run, tainting the instance.
        out_port.assert_yields_only([1u32, 2u32]).await;

        // Sending after the taint poisons the instance...
        send_read_counter.send(());
        // ...so this receive must panic.
        let _ = second_slice_out_port.next().await;
    });
}

/// When the simulation settles to quiescence with only deterministic work, the quiescence
/// check is free: even outside exhaustive mode, it does not taint the instance, so the test
/// can keep sending input and asserting afterwards.
#[test]
fn sim_fuzz_free_quiescence_check_does_not_taint() {
    let mut flow = FlowBuilder::new();
    let process = flow.process::<()>();

    let (send_port, input) = process.sim_input();
    // A pass-through flow with no ticks: consuming the expected messages leaves no pending
    // nondeterministic work, so the quiescence check settles deterministically.
    let out_port = input.sim_output();

    // uses RNG fuzzing when run under `cargo test`
    flow.sim().fuzz(async || {
        send_port.send(1u32);
        out_port.assert_yields_only([1u32]).await;

        // Not poisoned: the check above was free, so the test can continue.
        send_port.send(2u32);
        out_port.assert_yields_only([2u32]).await;
    });
}

/// The drain-everything APIs (`collect`, `try_next`) cannot fork the search (their result
/// feeds the rest of the test), so they taint the instance in *every* mode — including
/// exhaustive — when they force pending nondeterministic work to run.
#[test]
#[should_panic(expected = "cannot receive more simulator output")]
fn sim_collect_poisons_later_receives_even_in_exhaustive() {
    let mut flow = FlowBuilder::new();
    let process = flow.process::<()>();
    let (send_port, out_port, send_read_counter, second_slice_out_port) =
        two_slice_counter_program(process);

    flow.sim().exhaustive(async || {
        send_port.send_many([1u32, 2u32]);
        // Draining forces the second slice's buffered ticks to run, tainting the instance.
        let all: Vec<u32> = out_port.collect().await;
        assert_eq!(all, vec![1, 2]);

        // Sending after the taint poisons the instance, so the receive must panic.
        send_read_counter.send(());
        let _ = second_slice_out_port.next().await;
    });
}

/// `sim::quiesce()` is an explicit phase barrier: it forces the simulation to settle and
/// lifts the taint, so multi-phase tests can drain outputs between rounds of input without
/// poisoning later receives.
#[test]
fn sim_quiesce_barrier_allows_receives_after_forced_drain() {
    let mut flow = FlowBuilder::new();
    let process = flow.process::<()>();
    let (send_port, out_port, send_read_counter, second_slice_out_port) =
        two_slice_counter_program(process);

    flow.sim().exhaustive(async || {
        send_port.send_many([1u32, 2u32]);
        // This drain forces the second slice's buffered ticks to run, tainting the instance
        // (see sim_collect_poisons_later_receives_even_in_exhaustive)...
        let all: Vec<u32> = out_port.collect().await;
        assert_eq!(all, vec![1, 2]);

        // ...but an explicit phase barrier declares that the test intends to observe only
        // fully-settled states from here on, so later phases are allowed.
        crate::sim::quiesce().await;

        send_read_counter.send(());
        // After the barrier, both cloned messages are guaranteed to have been counted.
        assert_eq!(second_slice_out_port.next().await, 2);
    });
}

/// `next()` always returns a message; if the simulation quiesces without producing one, the
/// test fails (rather than returning an `Option` like `try_next()`).
#[test]
#[should_panic(expected = "another message was expected")]
fn sim_next_fails_when_no_message_can_arrive() {
    let mut flow = FlowBuilder::new();
    let process = flow.process::<()>();

    let (send_port, input) = process.sim_input();
    let out_port = input.filter(q!(|x: &u32| *x > 10)).sim_output();

    flow.sim().exhaustive(async || {
        send_port.send(1u32); // filtered out, so no message ever arrives
        let _ = out_port.next().await;
    });
}

#[test]
fn sim_collect_waits_for_all_ticks() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let tick = node.tick();
    let (in_send, input) = node.sim_input();
    let out_recv = input
        .batch(&tick, nondet!(/** test */))
        .all_ticks()
        .sim_output();

    flow.sim().exhaustive(async || {
        in_send.send(1);
        in_send.send(2);
        in_send.send(3);
        let all: Vec<i32> = out_recv.collect().await;
        assert_eq!(all, vec![1, 2, 3]);
    });
}

/// Regression test for <https://github.com/hydro-project/hydro/issues/2602>
/// Verifies that `resolve_futures_blocking` preserves `Bounded`, allowing
/// its output to be used with APIs that require boundedness (e.g. `cross_singleton`).
/// If `resolve_futures_blocking` ever regresses to return `Unbounded`, this test
/// will fail to compile.
#[test]
fn resolve_futures_blocking_preserves_bounded() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let tick = node.tick();

    let resolved = node
        .source_iter(q!(vec![1, 2, 3]))
        .batch(&tick, nondet!(/** test */))
        .map(q!(|x| async move { x }))
        .resolve_futures_blocking();

    // cross_singleton requires Bounded — this is the compile-time regression check
    let crossed = resolved.cross_singleton(node.singleton(q!(10)).clone_into_tick(&tick));

    let out_recv = crossed.all_ticks().sim_output();

    flow.sim().exhaustive(async || {
        let results: Vec<(i32, i32)> = out_recv.collect_sorted().await;
        assert_eq!(results, vec![(1, 10), (2, 10), (3, 10)]);
    });
}

#[test]
fn sim_fold_sample_eager_state_count() {
    use crate::live_collections::stream::NoOrder;
    use crate::properties::manual_proof;

    // Assert the exact exhaustive state count to detect regressions.
    // 108 states with batch-fold optimization + passthrough singleton hook + always permute.
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();

    let (in_send, input) = node.sim_input::<i32, NoOrder, ExactlyOnce>();

    let folded = input.fold(
        q!(|| 0),
        q!(
            |acc, v| *acc += v,
            commutative = manual_proof!(/** integer addition is commutative */)
        ),
    );
    let out_recv = sliced! {
        let snapshot = use::snapshot(folded, nondet!(/** test */));
        snapshot.into_stream()
    }
    .sim_output();

    let count = flow.sim().exhaustive(async || {
        in_send.send_many_unordered([1, 2, 3]);

        let all: Vec<i32> = out_recv.collect().await;
        // The final value must always be 6 (1+2+3)
        assert_eq!(*all.last().unwrap(), 6);
    });

    assert_eq!(count, 108, "Exhaustive states explored");
}

/// A top-level fold co-located with another observation hook must be able to *withhold*
/// its buffered input while the sibling releases. The witness is the accumulator version
/// `[11]`: it exists only in executions where the fold held back its direct input `5`
/// while the sibling released `10` (which cycles in as `11`) *and* the fold then released
/// `11` alone — so observing it proves the withholding interleaving is explored.
///
/// This reproduces a coverage gap when all top-level hooks at one location are resolved
/// together as a single observation: a fold's autonomous decision always releases a
/// non-empty subset whenever it runs, so the fold can never stay silent while the
/// co-located sibling acts — its first release is always exactly `[5]`, and version
/// `[11]` can never exist.
#[test]
fn sim_colocated_fold_can_withhold_while_sibling_observation_releases() {
    use crate::live_collections::stream::NoOrder;
    use crate::properties::manual_proof;

    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();

    let (direct_send, direct_in) = node.sim_input::<u32, NoOrder, ExactlyOnce>();
    let (u_send, u_in) = node.sim_input::<u32, NoOrder, ExactlyOnce>();

    // The sibling: an unscripted top-level ordering whose releases feed the fold.
    let cycled = u_in
        .assume_ordering::<TotalOrder>(nondet!(/** fuzzed */))
        .map(q!(|v| v + 1))
        .weaken_ordering::<NoOrder>();

    let folded = direct_in.merge_unordered(cycled).fold(
        q!(|| Vec::new()),
        q!(
            |acc, v| {
                acc.push(v);
                acc.sort();
            },
            commutative = manual_proof!(
                /// a sorted vector accumulates a multiset, so insertion order is invisible
            )
        ),
    );

    let out = sliced! {
        let state = use::snapshot(folded, nondet!(/** fuzzed */));
        state.into_stream()
    }
    .sim_output();

    let mut saw_fold_alone_first = false;
    let mut saw_fold_withholding = false;

    flow.sim().exhaustive(async || {
        direct_send.send_many_unordered([5u32]);
        u_send.send_many_unordered([10u32]);

        let versions: Vec<Vec<u32>> = out.collect().await;
        if versions.iter().any(|v| v.as_slice() == [5]) {
            saw_fold_alone_first = true;
        }
        if versions.iter().any(|v| v.as_slice() == [11]) {
            saw_fold_withholding = true;
        }
    });

    assert!(
        saw_fold_alone_first,
        "never explored the fold releasing its direct input first"
    );
    assert!(
        saw_fold_withholding,
        "the fold never withheld its buffered input while the co-located hook released"
    );
}

#[test]
fn sim_fold_commutative_explores_all_subset_sums() {
    use std::collections::HashSet;

    use crate::live_collections::stream::NoOrder;
    use crate::properties::manual_proof;

    // With inputs [1, 2, 4], the possible subset sums are:
    // {1}, {2}, {4}, {1,2}, {1,4}, {2,4}, {1,2,4} → sums: 1, 2, 4, 3, 5, 6, 7
    // The fold can be snapshotted after processing any prefix of subsets.
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();

    let (in_send, input) = node.sim_input::<i32, NoOrder, ExactlyOnce>();
    let folded = input.fold(
        q!(|| 0),
        q!(
            |acc, v| *acc += v,
            commutative = manual_proof!(/** addition is commutative */)
        ),
    );
    let out_recv = sliced! {
        let snapshot = use::snapshot(folded, nondet!(/** test */));
        snapshot.into_stream()
    }
    .sim_output();

    let mut observed_values = HashSet::new();

    flow.sim().exhaustive(async || {
        in_send.send_many_unordered([1, 2, 4]);
        let all: Vec<i32> = out_recv.collect().await;
        assert_eq!(*all.last().unwrap(), 7);
        for &v in &all {
            observed_values.insert(v);
        }
    });

    // The exhaustive exploration must observe every possible subset sum.
    // With inputs [1, 2, 4], the fold can be snapshotted after processing any
    // non-empty subset, so all values 1..=7 must appear, plus 0 (initial state).
    let expected: HashSet<i32> = (0..=7).collect();
    assert_eq!(
        observed_values, expected,
        "Should observe all subset sums across all executions"
    );
}

#[test]
fn sim_fold_total_order_no_permutation() {
    // Non-commutative fold on TotalOrder: no hook emitted, order is fixed.
    // Every intermediate must be a prefix-concatenation of "a","b","c".
    //
    // Snapshot ingress is lazy: a new accumulator version never wakes the tick on its
    // own, so an auxiliary trigger stream drives the tick and the snapshot is revealed
    // only when the tick fires on the trigger's account.
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();

    let (trigger_send, trigger) = node.sim_input::<i32, TotalOrder, ExactlyOnce>();
    let source = node.source_stream(q!(tokio_stream::iter(vec!["a", "b", "c"])));
    let folded = source.fold(q!(|| String::new()), q!(|acc, v| acc.push_str(v)));
    let out_recv = sliced! {
        let trigger = use::batch(trigger, nondet!(/** test */));
        let snapshot = use::snapshot(folded, nondet!(/** test */));
        trigger.cross_singleton(snapshot).map(q!(|(_, s)| s))
    }
    .sim_output();

    let mut all_observed = std::collections::HashSet::new();

    flow.sim().exhaustive(async || {
        trigger_send.send_many([1, 2]);
        let all: Vec<String> = out_recv.collect().await;
        for v in all {
            all_observed.insert(v);
        }
    });

    // Only valid prefixes should be observed (no permutations like "ba", "cab", etc.)
    for v in &all_observed {
        assert!(
            ["", "a", "ab", "abc"].contains(&v.as_str()),
            "Unexpected intermediate: {:?}",
            v
        );
    }
    // Some schedule must reveal the fully folded value.
    assert!(
        all_observed.contains("abc"),
        "the final accumulator state was never observed: {:?}",
        all_observed
    );
}

/// The simulator lowering of a root-level `fold` must evaluate `init` exactly once: the
/// initial value it exposes before any input and the state it then folds inputs into have to
/// be the same value (#3326). Previously the initial value came from a `source_iter` with its
/// own call of `init`, and the `scan` was seeded with a second call.
///
/// `init` needs to be observably non-deterministic for this to be detectable. A quoted closure
/// cannot reach test-local state (it is compiled into the simulation dylib), so `init` leaks a
/// one-byte allocation and returns its address, which differs on every call. If `init` ran
/// twice, the exposed initial value would not be the final value minus the single input `1`.
///
/// Snapshot ingress is lazy, so as in `sim_fold_total_order_no_permutation` an auxiliary
/// trigger stream drives the tick that reveals the snapshot.
#[test]
fn sim_root_fold_evaluates_init_once() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();

    let (trigger_send, trigger) = node.sim_input::<i32, TotalOrder, ExactlyOnce>();
    let source = node.source_stream(q!(tokio_stream::iter(vec![1usize])));
    let folded = source.fold(
        q!(|| Box::into_raw(Box::new(0u8)).addr()),
        q!(|acc, v| *acc += v),
    );
    let out_recv = sliced! {
        let trigger = use::batch(trigger, nondet!(/** test */));
        let snapshot = use::snapshot(folded, nondet!(/** test */));
        trigger.cross_singleton(snapshot).map(q!(|(_, s)| s))
    }
    .sim_output();

    flow.sim().exhaustive(async || {
        trigger_send.send_many([1, 2]);

        let observed: Vec<usize> = out_recv.collect().await;
        assert!(!observed.is_empty(), "no snapshot was observed");
        let last = *observed.last().unwrap();
        assert!(
            observed.iter().all(|v| *v == last || *v + 1 == last),
            "snapshots {observed:?} do not come from one initial value"
        );
    });
}

#[test]
fn sim_fold_keyed_no_order() {
    use crate::live_collections::stream::NoOrder;
    use crate::properties::manual_proof;

    // Snapshot ingress is lazy: new per-key accumulator versions never wake the tick on
    // their own, so an auxiliary trigger stream drives the tick and the keyed snapshot
    // is revealed only when the tick fires on the trigger's account.
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let (in_send, input) = node.sim_input::<(u32, i32), NoOrder, ExactlyOnce>();
    let (trigger_send, trigger) = node.sim_input::<i32, TotalOrder, ExactlyOnce>();

    let folded = input.into_keyed().fold(
        q!(|| 0),
        q!(
            |acc, v| *acc += v,
            commutative = manual_proof!(/** addition is commutative */)
        ),
    );
    let out_recv = sliced! {
        let trigger = use::batch(trigger, nondet!(/** test */));
        let snapshot = use::snapshot(folded, nondet!(/** test */));
        snapshot
            .entries()
            .cross_singleton(trigger.count())
            .map(q!(|(entry, _)| entry))
    }
    .sim_output();

    let mut saw_final_state = false;

    flow.sim().exhaustive(async || {
        in_send.send_many_unordered([(1, 10), (2, 20), (1, 30)]);
        trigger_send.send_many([1, 2]);
        let all: Vec<(u32, i32)> = out_recv.collect_sorted().await;
        let mut last_by_key = std::collections::HashMap::new();
        for (k, v) in all {
            // Every revealed version must be a valid partial sum for its key.
            match k {
                1 => assert!([10, 30, 40].contains(&v), "invalid version for key 1: {v}"),
                2 => assert_eq!(v, 20, "invalid version for key 2"),
                _ => panic!("unexpected key: {k}"),
            }
            last_by_key.insert(k, v);
        }
        if last_by_key.get(&1) == Some(&40) && last_by_key.get(&2) == Some(&20) {
            saw_final_state = true;
        }
    });

    // Some schedule must reveal the fully folded value for every key.
    assert!(
        saw_final_state,
        "the final accumulator state was never observed for both keys"
    );
}

/// Batching a `BoundedValue` keyed singleton (each key's value is fixed once it appears) is
/// defined to yield only the entries that are *new* since the previous batch, matching the
/// deployed `batch_eager()` semantics. The simulator must not model it as a snapshot, which
/// would re-deliver every previously revealed entry on each tick (and let the batch skip or
/// withhold "versions" that a `BoundedValue` keyed singleton can never have).
#[test]
fn sim_batch_bounded_value_keyed_singleton_yields_each_entry_once() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let (in_send, input) = node.sim_input::<(u32, char), TotalOrder, ExactlyOnce>();

    // `first()` on a keyed stream yields a `BoundedValue` keyed singleton.
    let firsts = input.into_keyed().first();
    let out = sliced! {
        let batch = use::batch(firsts, nondet!(/** test */));
        batch.entries()
    }
    .sim_output();

    flow.sim().exhaustive(async || {
        in_send.send_many([(1, 'a'), (2, 'b'), (3, 'c')]);
        // Across all ticks, each finalized entry is delivered exactly once, regardless of
        // how the entries are split into batches.
        out.assert_yields_only_unordered([(1, 'a'), (2, 'b'), (3, 'c')])
            .await;
    });
}

/// A fully `Bounded` keyed singleton can be *snapshotted* (as well as batched): every tick
/// observes all the entries revealed so far, so an entry is never lost once it has been
/// observed, and the snapshot eventually contains the complete contents.
#[test]
fn sim_snapshot_bounded_keyed_singleton_is_cumulative() {
    use std::collections::BTreeSet;

    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();
    let (trigger_send, trigger) = node.sim_input::<(), TotalOrder, ExactlyOnce>();

    // `first()` on a bounded keyed stream yields a `Bounded` keyed singleton.
    let bounded = node
        .source_iter(q!(vec![(1, 'a'), (2, 'b')]))
        .into_keyed()
        .first();
    let out = sliced! {
        let trigger = use::batch(trigger, nondet!(/** test */));
        let snapshot = use::snapshot(bounded, nondet!(/** test */));
        trigger.cross_singleton(snapshot.entries().sort().collect_vec())
            .map(q!(|(_, entries)| entries))
    }
    .sim_output();

    let mut saw_complete = false;
    flow.sim().exhaustive(async || {
        trigger_send.send_many([(), ()]);
        let per_tick: Vec<Vec<(u32, char)>> = out.collect().await;
        let mut seen_so_far = BTreeSet::new();
        for entries in &per_tick {
            let now: BTreeSet<(u32, char)> = entries.iter().copied().collect();
            assert!(
                seen_so_far.is_subset(&now),
                "a snapshot of a bounded keyed singleton must contain every previously observed entry; \
                 saw {per_tick:?}"
            );
            seen_so_far = now;
        }
        saw_complete |= seen_so_far == BTreeSet::from([(1, 'a'), (2, 'b')]);
    });
    assert!(
        saw_complete,
        "some execution must observe the complete contents of the bounded keyed singleton"
    );
}

#[test]
fn sim_fold_tee_downstream_sees_different_subsets() {
    use std::collections::HashSet;

    // Two downstream consumers of the same fold([1, 2, 3]) accumulator can
    // independently snapshot at different times. One might see 3 while the other sees
    // 6 — they are not forced to observe the same intermediate states.
    //
    // Snapshot ingress is lazy: new accumulator versions never wake either tick on
    // their own, so an auxiliary trigger stream (cloned into both slices) drives the
    // ticks and each snapshot is revealed only when its tick fires on the trigger's
    // account.
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();

    let (trigger_send, trigger) = node.sim_input::<i32, TotalOrder, ExactlyOnce>();
    let source = node.source_stream(q!(tokio_stream::iter(vec![1, 2, 3])));
    let folded = source.fold(q!(|| 0), q!(|acc, v| *acc += v));

    let out_a = sliced! {
        let trigger = use::batch(trigger.clone(), nondet!(/** test */));
        let snapshot = use::snapshot(folded.clone(), nondet!(/** test */));
        trigger.cross_singleton(snapshot).map(q!(|(_, s)| s))
    }
    .sim_output();

    let out_b = sliced! {
        let trigger = use::batch(trigger, nondet!(/** test */));
        let snapshot = use::snapshot(folded, nondet!(/** test */));
        trigger.cross_singleton(snapshot).map(q!(|(_, s)| s))
    }
    .sim_output();

    let mut observed_pairs: HashSet<(Vec<i32>, Vec<i32>)> = HashSet::new();

    flow.sim().exhaustive(async || {
        trigger_send.send(0);
        let a_values: Vec<i32> = out_a.collect().await;
        let b_values: Vec<i32> = out_b.collect().await;

        // Every observed value must be a valid intermediate state of the fold.
        for v in a_values.iter().chain(b_values.iter()) {
            assert!([0, 1, 3, 6].contains(v), "Unexpected intermediate: {v}");
        }

        observed_pairs.insert((a_values, b_values));
    });

    // There must exist at least one execution where the two downstreams
    // observed different intermediate states.
    #[expect(clippy::disallowed_methods, reason = "order is not used in test")]
    let has_divergent = observed_pairs.iter().any(|(a, b)| a != b);
    assert!(
        has_divergent,
        "Expected at least one execution where downstream consumers see different intermediate states, \
         but all observed pairs were identical: {:?}",
        observed_pairs
    );
    // Some schedule must reveal the fully folded value to both consumers.
    assert!(
        observed_pairs.contains(&(vec![6], vec![6])),
        "the final accumulator state was never observed by both consumers: {:?}",
        observed_pairs
    );
}

/// Demonstrates that the simulator catches a bug in a fold that falsely claims commutativity.
/// The exhaustive run should observe different final values (e.g. "ab" vs "ba"),
/// which would violate the invariant that a commutative fold's result is order-independent.
#[test]
fn sim_fold_catches_false_commutativity() {
    use std::collections::HashSet;

    use crate::live_collections::stream::NoOrder;
    use crate::properties::manual_proof;

    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();

    let (in_send, input) = node.sim_input::<String, NoOrder, ExactlyOnce>();
    // string concatenation is not commutative, but lets claim it is, what
    // could go wrong
    let folded = input.fold(
        q!(|| String::new()),
        q!(
            |acc, v| acc.push_str(&v),
            commutative = manual_proof!(/** WRONG */)
        ),
    );
    let out_recv = sliced! {
        let snapshot = use::snapshot(folded, nondet!(/** test */));
        snapshot.into_stream()
    }
    .sim_output();

    let mut final_values = HashSet::new();

    flow.sim().exhaustive(async || {
        in_send.send_many_unordered(["a".to_owned(), "b".to_owned()]);
        let all: Vec<String> = out_recv.collect().await;
        // Collect the first values we see to verify we're fully exploring
        // the state space. If we're _not_ then we wouldn't see a "ba"
        // permutation as the first result
        final_values.insert(all.first().unwrap().clone());
    });

    // If commutativity held, we wouldn't see "ba"
    assert!(
        final_values.contains("ab") && final_values.contains("ba"),
        "Expected both 'ab' and 'ba' to be observed, got: {:?}",
        final_values
    );
}

/// Verifies that the simulator catches false commutativity for in-tick folds on
/// `NoOrder` streams by permuting the batch before it reaches the fold.
///
/// Top-level folds ARE tested via cross-batch subset selection + permutation
/// (see `sim_fold_catches_false_commutativity`).
#[test]
fn sim_fold_in_tick_catches_false_commutativity() {
    use std::collections::HashSet;

    use crate::live_collections::stream::NoOrder;
    use crate::properties::manual_proof;

    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();

    let (in_send, input) = node.sim_input::<String, NoOrder, ExactlyOnce>();

    let tick = node.tick();
    let out_recv = input
        .batch(&tick, nondet!(/** test */))
        .fold(
            q!(|| String::new()),
            q!(
                |acc, v| acc.push_str(&v),
                commutative = manual_proof!(/** WRONG */)
            ),
        )
        .into_stream()
        .all_ticks()
        .sim_output();

    let mut final_values = HashSet::new();

    flow.sim().exhaustive(async || {
        in_send.send_many_unordered(["a".to_owned(), "b".to_owned()]);
        let all: Vec<String> = out_recv.collect().await;
        for v in all {
            final_values.insert(v);
        }
    });

    assert!(
        final_values.contains("ab") && final_values.contains("ba"),
        "Expected both \"ab\" and \"ba\" to be observed, got: {:?}",
        final_values
    );
}

/// A `sliced!` block that folds into a (per-tick) singleton produces an `InitNone` optional when
/// unsliced: null until the producing tick first runs, then monotonically present. This mirrors
/// `Singleton::latest()`.
///
/// Previously the unsliced result was typed as an always-present `Singleton`, so consuming it from
/// another `sliced!` block before the producer had run was ill-defined: the `SingletonHook` had to
/// block until the producer ran, otherwise it panicked with "No input and no last released item to
/// re-release". Now the `OptionalInitNoneHook` models the null prefix directly, so a consumer scheduled
/// before the producer simply observes *null* (the `cross_singleton` produces nothing) rather than
/// blocking or panicking. The exhaustive engine must witness both the null and the present case.
#[test]
fn sim_sliced_singleton_is_init_none_optional() {
    use crate::live_collections::stream::NoOrder;

    let mut flow = FlowBuilder::new();
    let p = flow.process::<()>();

    let (in_port, in_stream) = p.sim_input::<u32, TotalOrder, _>();
    let in_no_order = in_stream.weaken_ordering::<NoOrder>();

    // First sliced block: folds into a per-tick singleton, which unslices to an `InitNone` optional.
    let produced_singleton = sliced! {
        let batch = use::batch(in_no_order.clone(), nondet!(/** batch */));
        batch.assume_ordering::<TotalOrder>(nondet!(/** order */))
            .fold(q!(|| 0u32), q!(|acc, v| *acc += v))
    };

    // Second sliced block: consumes the optional. `cross_singleton` with a *null* optional produces
    // nothing, so a tick scheduled before the producer yields an empty output instead of panicking.
    let out = sliced! {
        let trigger = use::batch(in_no_order, nondet!(/** batch */));
        let snapshot = use::snapshot(produced_singleton, nondet!(/** snapshot */));
        trigger.cross_singleton(snapshot)
    }
    .assume_ordering::<TotalOrder>(nondet!(/** test */))
    .sim_output();

    let mut observed_null = false;
    let mut observed_value = false;

    flow.sim().exhaustive(async || {
        in_port.send(42);
        let all: Vec<(u32, u32)> = out.collect().await;
        if all.is_empty() {
            observed_null = true;
        } else {
            observed_value = true;
            assert_eq!(all, vec![(42, 42)]);
        }
    });

    assert!(
        observed_null,
        "a consumer scheduled before the producer must observe null (empty output)"
    );
    assert!(
        observed_value,
        "a consumer scheduled after the producer must observe the folded value"
    );
}

/// Positive counterpart to `sim_singleton_not_ready_until_producer_runs`.
///
/// Lifting a per-tick `Singleton` to a top-level optional via `Singleton::latest()` yields an
/// `InitNone` optional (null until the producing tick first runs, then monotonically present).
/// Unlike `SingletonHook` — which panics if consumed before its producer runs — the `OptionalInitNoneHook`
/// backing an `InitNone` optional is always ready and releases *null* before the producer runs.
/// So a consumer scheduled before the producer observes `None` (rather than panicking), and once
/// the producer runs it observes `Some(sum)`. The exhaustive engine must witness both.
#[test]
#[cfg_attr(target_os = "windows", ignore = "not yet supported on Windows")]
fn sim_singleton_latest_is_init_none_optional() {
    use std::collections::HashSet;

    use crate::live_collections::stream::NoOrder;

    let mut flow = FlowBuilder::new();
    let p = flow.process::<()>();

    let (in_port, in_stream) = p.sim_input::<u32, TotalOrder, _>();
    let in_no_order = in_stream.weaken_ordering::<NoOrder>();

    let tick = p.tick();
    // Per-tick `Singleton` (the fold has an initial value, so it is always present *within* the
    // tick), lifted to a top-level `Optional<_, _, InitNone>` via `latest()`.
    let latest = in_no_order
        .clone()
        .batch(&tick, nondet!(/** test */))
        .assume_ordering::<TotalOrder>(nondet!(/** test */))
        .fold(q!(|| 0u32), q!(|acc, v| *acc += v))
        .latest();

    // Consume the optional from a *separate* slice. `into_singleton()` turns the null/non-null
    // snapshot into an always-present `Option<u32>`, making both outcomes observable in the output.
    let out = sliced! {
        let trigger = use::batch(in_no_order, nondet!(/** test */));
        let snapshot = use::snapshot(latest, nondet!(/** test */));
        trigger
            .cross_singleton(snapshot.into_singleton())
            .map(q!(|(_, o)| o))
    }
    .assume_ordering::<TotalOrder>(nondet!(/** test */))
    .sim_output();

    let mut observed = HashSet::new();

    flow.sim().exhaustive(async || {
        in_port.send(42);
        let all: Vec<Option<u32>> = out.collect().await;
        for v in all {
            observed.insert(v);
        }
    });

    assert!(
        observed.contains(&None),
        "OptionalInitNoneHook should release null before the producing tick runs; observed: {observed:?}"
    );
    assert!(
        observed.contains(&Some(42)),
        "once the producing tick runs, the snapshot must be Some(sum); observed: {observed:?}"
    );
}

#[test]
#[cfg_attr(target_os = "windows", ignore = "not yet supported on Windows")]
fn sim_unbounded_keyed_singleton_rejected_snapshot() {
    use crate::compile::ir::KeyedSingletonBoundKind;

    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();

    let (input_port, input) = node.sim_input::<(u32, u32), TotalOrder, ExactlyOnce>();

    let monotone_keys_singleton = input
        .into_keyed()
        .fold(q!(|| 0u32), q!(|acc, v| *acc = (*acc).max(v)));

    // Patch the IR node's collection_kind to Unbounded.
    // There's currently no public API that produces an Unbounded keyed singleton.
    {
        let mut ir = monotone_keys_singleton.ir_node.borrow_mut();
        if let crate::compile::ir::CollectionKind::KeyedSingleton { ref mut bound, .. } =
            ir.metadata_mut().collection_kind
        {
            *bound = KeyedSingletonBoundKind::Unbounded;
        }
    }

    let output = monotone_keys_singleton
        .snapshot(&node.tick(), nondet!(/** test */))
        .entries()
        .all_ticks()
        .sim_output();

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        flow.sim().exhaustive(async || {
            input_port.send((1, 100));
            let _ = output.collect_sorted::<Vec<_>>().await;
        });
    }));

    let err = result.unwrap_err();
    let panic_msg = err
        .downcast_ref::<String>()
        .map(|s| s.as_str())
        .or_else(|| err.downcast_ref::<&str>().copied())
        .unwrap_or("(non-string panic)");

    hydro_build_utils::assert_snapshot!(panic_msg);
}

/// The simulator does not yet support non-atomic yield of an Optional (i.e., `latest()`
/// on a tick-level Optional that produces a top-level Unbounded Optional).
/// This snapshot test verifies the panic message.
#[test]
#[cfg_attr(target_os = "windows", ignore = "not yet supported on Windows")]
fn sim_unbounded_optional_rejected_snapshot() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();

    let (input_port, input) = node.sim_input::<u32, TotalOrder, ExactlyOnce>();

    let tick = node.tick();
    let optional = input
        .batch(&tick, nondet!(/** test */))
        .sort()
        .first()
        .latest();

    let output = sliced! {
        let snapshot = use::snapshot(optional, nondet!(/** test */));
        snapshot.into_stream()
    }
    .sim_output();

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        flow.sim().exhaustive(async || {
            input_port.send(42);
            let _ = output.collect::<Vec<_>>().await;
        });
    }));

    let err = result.unwrap_err();
    let panic_msg = err
        .downcast_ref::<String>()
        .map(|s| s.as_str())
        .or_else(|| err.downcast_ref::<&str>().copied())
        .unwrap_or("(non-string panic)");

    hydro_build_utils::assert_snapshot!(panic_msg);
}

/// `continue_if!` should discard instances that fail the assumption (rather than failing the test),
/// while instances that satisfy it continue executing. Covers the exhaustive engine.
#[test]
fn sim_continue_if_discards_instances_exhaustive() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();

    let (in_send, input) = node.sim_input();
    let tick = node.tick();
    let out_recv = input
        .batch(&tick, nondet!(/** test */))
        .count()
        .all_ticks()
        .sim_output();

    let mut accepted = 0;
    let total = flow.sim().exhaustive(async || {
        in_send.send(1);
        in_send.send(2);
        let counts: Vec<usize> = out_recv.collect().await;
        // Only consider executions where both values landed in the first batch.
        crate::sim::continue_if!(counts.first() == Some(&2), "first batch was {:?}", counts);
        accepted += 1;
        assert_eq!(counts, vec![2]);
    });

    assert!(
        accepted >= 1,
        "at least one execution should satisfy the assumption"
    );
    assert!(
        accepted < total,
        "some executions should be discarded by the assumption (accepted: {}, total: {})",
        accepted,
        total
    );
}

/// Same as above, but covers the RNG-based fuzz engine used by `cargo test`.
#[test]
fn sim_continue_if_discards_instances_fuzz() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();

    let (in_send, input) = node.sim_input();
    let tick = node.tick();
    let out_recv = input
        .batch(&tick, nondet!(/** test */))
        .count()
        .all_ticks()
        .sim_output();

    let mut accepted = 0;
    let mut discarded = 0;
    flow.sim().fuzz(async || {
        in_send.send(1);
        in_send.send(2);
        let counts: Vec<usize> = out_recv.collect().await;
        if counts.first() != Some(&2) {
            discarded += 1;
        }
        crate::sim::continue_if!(counts.first() == Some(&2), "first batch was {:?}", counts);
        accepted += 1;
        assert_eq!(counts, vec![2]);
    });

    assert!(
        accepted >= 1,
        "at least one execution should satisfy the assumption"
    );
    assert!(
        discarded >= 1,
        "some executions should be discarded by the assumption"
    );
}

/// A failing assertion after a passing `continue_if!` must still fail the test, and discarded
/// instances must not mask it (or pollute its error message).
#[test]
#[should_panic]
fn sim_continue_if_does_not_mask_failures() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();

    let (in_send, input) = node.sim_input();
    let tick = node.tick();
    let out_recv = input
        .batch(&tick, nondet!(/** test */))
        .count()
        .all_ticks()
        .sim_output();

    flow.sim().exhaustive(async || {
        in_send.send(1);
        in_send.send(2);
        let counts: Vec<usize> = out_recv.collect().await;
        crate::sim::continue_if!(counts.first() == Some(&2), "first batch was {:?}", counts);
        panic!("boom");
    });
}

/// A crash that is only reachable behind a passing `continue_if!`. Used by the
/// `fuzz_with_cargo_sim_continue_if` harness test (in `tests/sim_fuzzer.rs`) to verify that under
/// the libfuzzer engine, instances failing the assumption are discarded (counted as invalid)
/// without stopping the fuzzer, which must still find the real crash behind the assumption.
#[test]
#[should_panic]
fn sim_crash_behind_continue_if() {
    // run as PATH="$PATH:." cargo sim -p hydro_lang --features sim -- sim_crash_behind_continue_if
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();

    let (in_send, input) = node.sim_input();
    let tick = node.tick();
    let out_recv = input
        .batch(&tick, nondet!(/** test */))
        .count()
        .all_ticks()
        .sim_output();

    flow.sim().fuzz(async || {
        in_send.send(1);
        in_send.send(2);
        in_send.send(3);
        let counts: Vec<usize> = out_recv.collect().await;
        // Discard instances where the first batch is a singleton; roughly half of random
        // batchings will fail this, exercising the discard path under the fuzzer. The message
        // is deterministic so that `fuzz_with_cargo_sim_continue_if` can snapshot the logged output.
        crate::sim::continue_if!(
            counts.first().is_some_and(|c| *c >= 2),
            "first batch was a singleton"
        );
        // Only reachable in instances that passed the assumption.
        assert!(counts.first() != Some(&3), "boom")
    });
}

/// An `continue_if!` failure during `fuzz_repro` indicates a stale reproducer and should produce a
/// clear error message.
#[test]
#[should_panic(expected = "assumption failed while replaying")]
fn sim_continue_if_failure_in_fuzz_repro_is_reported() {
    let mut flow = FlowBuilder::new();
    let node = flow.process::<()>();

    let (in_send, input) = node.sim_input::<i32, _, _>();
    let out_recv = input.sim_output();

    flow.sim()
        .compiled()
        .fuzz_repro(vec![0; 64], async |compiled| {
            compiled
                .run_with_scheduler_and_logger(std::io::sink(), async move {
                    in_send.send(1);
                    let _: Vec<i32> = out_recv.collect().await;
                    crate::sim::continue_if!(false, "always fails");
                })
                .await;
        });
}

/// A tick driven only by `spin_batch` (no external input) must make progress in the
/// simulator: each tick is triggered autonomously and increments the counter, so awaiting the
/// 100th emitted count must terminate.
#[test]
fn sim_spin_drives_counter() {
    let mut flow = FlowBuilder::new();
    let process = flow.process::<()>();

    let tick = process.tick();
    let (count_handle, count) = tick.cycle_with_initial(tick.singleton(q!(0u32)));
    let count_mut = count.by_mut();
    let out_recv = tick
        .spin_batch(q!(1))
        .first()
        .into_stream()
        .map(q!(|_| {
            *count_mut += 1;
            *count_mut
        }))
        .all_ticks()
        .sim_output();
    count_handle.complete_next_tick(count);

    flow.sim().deterministic(async || {
        for expected in 1..=100u32 {
            assert_eq!(out_recv.next().await, expected);
        }
    });
}

mod exhausted_entropy;
mod retries_depth;
mod scripted;

mod custom_codec {
    use stageleft::q;

    use crate::location::Location;
    use crate::prelude::FlowBuilder;
    use crate::sim::test_codec::{RawMessage, RawMessageCodec};

    #[test]
    fn sim_custom_codec_round_trip() {
        let mut flow = FlowBuilder::new();
        let node = flow.process::<()>();

        let (send, input) = node.sim_input_with::<RawMessageCodec, _, _, _>();
        let out = input
            .map(q!(|message| RawMessage {
                id: message.id,
                value: message.value * 2,
            }))
            .sim_output_with::<RawMessageCodec>();

        flow.sim().exhaustive(async || {
            send.send(RawMessage { id: 7, value: 42 });
            assert_eq!(out.next().await, RawMessage { id: 7, value: 84 });
        });
    }

    #[test]
    fn sim_cluster_custom_codec_round_trip() {
        let mut flow = FlowBuilder::new();
        let cluster = flow.cluster::<(), u32>();

        let (send, input) = cluster.sim_input_with::<RawMessageCodec, _, _, _>();
        let out = input
            .map(q!(|message| RawMessage {
                id: message.id,
                value: message.value * 2,
            }))
            .sim_cluster_output_with::<RawMessageCodec>();

        flow.sim()
            .with_cluster_size(&cluster, 2)
            .exhaustive(async || {
                send.send(0, RawMessage { id: 0, value: 1 });
                send.send(1, RawMessage { id: 1, value: 2 });

                assert_eq!(out.next(0).await, RawMessage { id: 0, value: 2 });
                assert_eq!(out.next(1).await, RawMessage { id: 1, value: 4 });
            });
    }
}

mod dylib_panic;
