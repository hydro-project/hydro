//! A reliable-delivery wrapper that re-establishes the [`GapFree`] guarantee over a transport
//! that can lose, duplicate or reorder messages, such as a TCP connection that was torn down
//! and re-established.
//!
//! # The protocol
//!
//! ```text
//!   Sender                                              Receiver
//!   ------                                              --------
//!   input: GapFree ──enumerate──► (seq, item) ──live──► resequencer ──► output: GapFree
//!                                     │                    ▲   │
//!                                     ▼                    │   │ next expected seq
//!                                replay log ◄── Resume(next) ──┘ (on every resume trigger)
//! ```
//!
//! 1. The sender numbers every item with its position in the (gap-free) input stream and
//!    remembers everything it has sent.
//! 2. Items are sent live, and they are sent again from the log whenever the receiver says
//!    where it is up to with a `Resume(next)` message.
//! 3. The receiver ignores items it already delivered, buffers items that arrive early, and
//!    releases the longest contiguous run starting at the next expected sequence number.
//!
//! A "reconnect" is therefore just the next resume trigger. In a deployment, pass
//! `receiver.source_interval(..)` as the trigger so the receiver periodically asks to resume.
//! After a failure, the first trigger that gets through makes the sender replay everything the
//! receiver is missing.
//!
//! # Why the output is `GapFree`
//!
//! The resequencer only ever releases the item whose sequence number equals `next`, then
//! increments `next`. The released stream is therefore `0, 1, 2, ...` with nothing skipped and
//! nothing repeated, for **any** arrival schedule, which is exactly the [`GapFree`] contract.
//! The type system cannot see this, so the final step is an explicit
//! [`Stream::assume_gap_free`] whose justification is this paragraph. The simulator tests at the
//! bottom of this file check it over all schedules.
//!
//! # Limitations
//!
//! * The sender's replay log is never truncated. A real implementation would have the receiver
//!   acknowledge a prefix and let the sender drop it. Doing so is safe because the receiver has
//!   confirmed it holds that prefix. A snapshot plays the same role in
//!   `crate::cluster::kv_replica::catchup`.
//! * Liveness needs resume triggers to keep firing. The simulator only checks safety here.
//! * Hydro has no notion of a connection. `TCP.lossy(..)` is only available in the Maelstrom
//!   deployment, and local deployments only accept `fail_stop()`. See the example in
//!   `hydro_test/examples/gap_free_reconnect.rs`.

use std::collections::BTreeMap;

use hydro_lang::live_collections::stream::{GapFree, MinOrder, NoOrder, TotalOrder};
use hydro_lang::networking::NetworkFor;
use hydro_lang::prelude::*;
use serde::Serialize;
use serde::de::DeserializeOwned;

pub struct Sender {}
pub struct Receiver {}

/// Receiver half of the protocol: turns numbered items that may be duplicated, reordered or
/// missing into a stream with no duplicates and no gaps, and produces the `Resume(next)`
/// messages for the sender.
///
/// `resume_trigger` decides when the receiver asks the sender to resume. Every element of the
/// trigger produces one `Resume(next)` carrying the next sequence number that is still missing.
#[expect(clippy::type_complexity, reason = "two outputs")]
pub fn resequence<'a, T: Clone + 'a>(
    arrivals: Stream<(usize, T), Process<'a, Receiver>, Unbounded, NoOrder>,
    resume_trigger: Stream<(), Process<'a, Receiver>, Unbounded, TotalOrder>,
) -> (
    Stream<T, Process<'a, Receiver>, Unbounded, GapFree>,
    Stream<usize, Process<'a, Receiver>, Unbounded, TotalOrder>,
) {
    let (released, requests) = sliced! {
        let arrivals = use(arrivals, nondet!(
            /// The released sequence is the contiguous prefix of what has arrived, which does
            /// not depend on how arrivals are split into batches.
        ));
        let trigger = use(resume_trigger, nondet!(
            /// Each trigger independently asks the sender to resume from the current position,
            /// and extra or delayed requests only cause redundant replays.
        ));
        // (buffered out-of-order items, next sequence number to release)
        let mut state = use::state(|l| l.singleton(q!((BTreeMap::new(), 0usize))));

        let arrived = arrivals.fold(
            q!(|| Vec::new()),
            q!(
                |acc, item| acc.push(item),
                commutative = manual_proof!(/** items are inserted into a map keyed by sequence number, which erases arrival order */)
            ),
        );

        let stepped = state.clone().zip(arrived).map(q!(|((mut buffer, mut next), arrived)| {
            for (seq, item) in arrived {
                // Anything below `next` was already delivered, so it is a duplicate.
                if seq >= next {
                    buffer.entry(seq).or_insert(item);
                }
            }
            let mut released = Vec::new();
            while let Some(item) = buffer.remove(&next) {
                released.push(item);
                next += 1;
            }
            ((buffer, next), released)
        }));

        let requests = trigger
            .cross_singleton(state.map(q!(|(_, next)| next)))
            .map(q!(|(_, next)| next));

        state = stepped.clone().map(q!(|(state, _)| state));
        (stepped.map(q!(|(_, released)| released)).flatten_ordered(), requests)
    };

    (
        released.assume_gap_free(nondet!(
            /// The only item ever released is the one numbered `next`, after which `next`
            /// increases by one. The output is `0, 1, 2, ...` with no gaps or repeats for any
            /// arrival schedule.
        )),
        requests,
    )
}

/// Sender half of the protocol: numbers the input, sends it live, and replays from its log
/// whenever a `Resume(next)` arrives.
///
/// The output is what should be sent to the receiver. It has duplicates (live items that are
/// also replayed) and no particular order.
pub fn number_and_replay<'a, T: Clone + 'a>(
    input: Stream<T, Process<'a, Sender>, Unbounded, GapFree>,
    resume_requests: Stream<usize, Process<'a, Sender>, Unbounded, NoOrder>,
) -> Stream<(usize, T), Process<'a, Sender>, Unbounded, NoOrder> {
    // `enumerate` is one-to-one, so numbering keeps the gap-free guarantee.
    let numbered = input.enumerate();

    let replays = sliced! {
        let new_items = use(numbered.clone(), nondet!(
            /// The log is a prefix of the input and only grows, so batching only changes how
            /// soon a replay can include the newest items.
        ));
        let requests = use(resume_requests, nondet!(
            /// A replay is idempotent for the receiver, so which requests share a batch does
            /// not change the delivered sequence.
        ));
        let mut log = use::state(|l| l.singleton(q!(Vec::new())));

        let new_items = new_items.fold(q!(|| Vec::new()), q!(|acc, item| acc.push(item)));
        let log_now = log.zip(new_items).map(q!(|(mut log, new_items)| {
            log.extend(new_items);
            log
        }));
        log = log_now.clone();

        // Replaying from the smallest requested position covers every other request too.
        requests
            .min()
            .zip(log_now)
            .into_stream()
            .flat_map_unordered(q!(|(next, log)| log
                .into_iter()
                .filter(move |(seq, _)| *seq >= next)))
    };

    numbered
        .weaken_ordering::<NoOrder>()
        .merge_unordered(replays)
}

/// Sends `input` from `sender` to `receiver` and re-establishes the [`GapFree`] guarantee on
/// the receiving side, whatever `data_via` and `resume_via` do to messages.
///
/// `resume_trigger` makes the receiver ask the sender to resume (see the module docs).
pub fn gap_free_over_unreliable<'a, T, N1, N2>(
    sender: &Process<'a, Sender>,
    receiver: &Process<'a, Receiver>,
    input: Stream<T, Process<'a, Sender>, Unbounded, GapFree>,
    resume_trigger: Stream<(), Process<'a, Receiver>, Unbounded, TotalOrder>,
    data_via: N1,
    resume_via: N2,
) -> Stream<T, Process<'a, Receiver>, Unbounded, GapFree>
where
    T: Clone + Serialize + DeserializeOwned + 'a,
    N1: NetworkFor<(usize, T)>,
    N2: NetworkFor<usize>,
    NoOrder: MinOrder<N1::OrderingGuarantee>,
    TotalOrder: MinOrder<N2::OrderingGuarantee>,
{
    let (resume_complete, resume_requests) =
        sender.forward_ref::<Stream<usize, Process<'a, Sender>, Unbounded, NoOrder>>();

    let to_send = number_and_replay(input, resume_requests);
    let arrivals = to_send
        .send(receiver, data_via)
        .weaken_ordering::<NoOrder>();

    let (output, requests) = resequence(arrivals, resume_trigger);
    resume_complete.complete(
        requests
            .send(sender, resume_via)
            .weaken_ordering::<NoOrder>(),
    );

    output
}

#[cfg(test)]
mod tests {
    use hydro_lang::live_collections::stream::{NoOrder, TotalOrder};
    use hydro_lang::prelude::*;

    use super::*;

    /// Whatever arrives (duplicated, reordered, with a hole), the output is the contiguous
    /// prefix `a, b, c`, and the item beyond the hole is held back.
    #[test]
    fn resequence_releases_only_the_contiguous_prefix() {
        let mut flow = FlowBuilder::new();
        let node = flow.process::<Receiver>();

        let (in_send, arrivals) = node.sim_input::<(usize, char), NoOrder, _>();
        let trigger = node.source_iter(q!([()])).weaken_boundedness();
        let (released, _requests) = resequence(arrivals, trigger);

        let out_recv = released.weaken_ordering::<TotalOrder>().sim_output();

        flow.sim().exhaustive(async || {
            in_send.send_many_unordered([(2, 'c'), (0, 'a'), (0, 'a'), (1, 'b'), (4, 'e')]);
            out_recv.assert_yields_only(['a', 'b', 'c']).await;
        });
    }

    /// The resume request carries the first sequence number that is still missing.
    #[test]
    fn resequence_requests_the_first_missing_item() {
        let mut flow = FlowBuilder::new();
        let node = flow.process::<Receiver>();

        let (in_send, arrivals) = node.sim_input::<(usize, char), NoOrder, _>();
        let trigger = node.source_iter(q!([()])).weaken_boundedness();
        let (_released, requests) = resequence(arrivals, trigger);
        let out_recv = requests.sim_output();

        flow.sim().exhaustive(async || {
            in_send.send_many_unordered([(0, 'a'), (2, 'c')]);
            let requests = out_recv.collect::<Vec<usize>>().await;
            // The trigger can fire before or after the arrivals are processed, so the request
            // is either 0 (nothing seen yet) or 1 (`a` seen, `b` missing), but never beyond the
            // hole.
            assert_eq!(requests.len(), 1);
            assert!(requests[0] <= 1, "requested {}", requests[0]);
        });
    }

    /// Over a transport that reorders and delays messages arbitrarily, the receiver ends up with
    /// exactly the input sequence: nothing skipped, repeated or reordered.
    ///
    /// The simulator models a dropped message as one that is delayed, and it releases every
    /// delayed message before `collect` returns. So this checks safety (the output is the input,
    /// in order, for every schedule) but not that a message lost *forever* leaves a clean prefix.
    /// The prefix property for a permanent loss is covered by
    /// `resequence_releases_only_the_contiguous_prefix`, which feeds a hole directly.
    #[test]
    fn full_protocol_output_is_the_input_for_every_schedule() {
        let mut flow = FlowBuilder::new();
        let sender = flow.process::<Sender>();
        let receiver = flow.process::<Receiver>();

        let input = sender
            .source_iter(q!(0..2u32))
            .assume_gap_free(nondet!(/** source_iter yields the whole range from its start */))
            .weaken_boundedness::<Unbounded>();
        let trigger = receiver.source_iter(q!([()])).weaken_boundedness();

        let out_recv = gap_free_over_unreliable(
            &sender,
            &receiver,
            input,
            trigger,
            TCP.lossy_delayed_forever().bincode(),
            TCP.lossy_delayed_forever().bincode(),
        )
        .weaken_ordering::<TotalOrder>()
        .sim_output();

        let instances = flow.sim().test_safety_only().exhaustive(async || {
            out_recv.assert_yields_only([0u32, 1]).await;
        });
        assert!(instances > 1, "expected several schedules, saw {instances}");
    }
}
