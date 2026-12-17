//! Catch-up for a KVS replica from a snapshot plus a log feed, with a [`GapFree`] guarantee on
//! the resulting stream of state updates.
//!
//! # The protocol
//!
//! A new (or restarted) replica receives two inputs:
//!
//! * a **snapshot**: the complete key-value state as of log record `n`, meaning that it reflects
//!   every record with `seq <= n` and nothing later, and
//! * a **log feed** that starts at some record `k <= n + 1` and continues indefinitely. It may be
//!   duplicated and reordered on arrival, and its early part overlaps the snapshot when `k <= n`.
//!
//! The replica must end up applying exactly the records `n + 1, n + 2, ...` on top of the
//! snapshot: nothing skipped (a hole would silently lose a write) and nothing older than the
//! snapshot applied (a stale record would overwrite a newer value from the snapshot).
//!
//! [`sequence_after_snapshot`] does this and returns the result as a stream whose **first element
//! is the snapshot itself** and whose following elements are the records `n + 1, n + 2, ...`:
//!
//! ```text
//!   Base{n, state}, Apply(n+1), Apply(n+2), ...
//! ```
//!
//! Read as state transitions (empty to version `n`, then `n` to `n + 1`, and so on), this stream
//! is complete from its first element, so it is [`GapFree`]. [`materialize`] then folds it into
//! the local KVS and only accepts a [`GapFree`] stream, so applying a log with holes (for
//! example one that went through a `filter`) does not type-check.
//!
//! # Does the strict definition of `GapFree` fit?
//!
//! `GapFree` means "the complete sequence from the first element". A raw log can never be
//! `GapFree` once it has been truncated, because after truncation it starts at `k > 0`. Reifying
//! the snapshot as the first element of the stream resolves that without changing the
//! definition: the snapshot stands in for the truncated prefix, and everything after it is
//! checked for contiguity. What is *not* checked by the type system is the convention that the
//! first element is a `Base`. [`sequence_after_snapshot`] establishes it with an explicit
//! [`assume_gap_free`](hydro_lang::live_collections::stream::Stream::assume_gap_free), and
//! [`materialize`] re-checks it at runtime with assertions.
//!
//! # Filtering and truncation
//!
//! * **Truncation** of the log prefix is what makes the snapshot necessary. It is safe as long
//!   as the snapshot is at least as new as the truncation point, that is `k <= n + 1`. The
//!   checkpoint sequence number that [`kv_replica`](super::kv_replica) already emits is the
//!   natural truncation point: a replica may discard the log below `checkpoint` once a snapshot
//!   at or after `checkpoint - 1` exists.
//! * **Content filters** (dropping no-op records, selecting keys) correctly produce a
//!   `TotalOrder` stream, because sequence numbers now have holes. If the filtered view must
//!   itself be catch-up-able, number it densely, so the view has its own sequence and its own
//!   snapshot, rather than reusing the parent log's numbers.
//! * **Compaction** (keeping only the last write per key) also leaves holes, but replaying the
//!   compacted log gives the same state. Treat the compacted region as part of the snapshot.
//!
//! Stalling is the intended behavior when the precondition `k <= n + 1` fails. Records beyond a
//! hole stay buffered, nothing is applied past the snapshot, and the state remains a valid
//! prefix state.

use std::collections::{BTreeMap, HashMap};

use hydro_lang::live_collections::stream::{GapFree, NoOrder};
use hydro_lang::location::Location;
use hydro_lang::prelude::*;

use super::{KvKey, KvPayload, KvValue, SequencedKv};

/// One element of the catch-up stream.
#[derive(PartialEq, Eq, Clone, Debug)]
pub enum Update<K: KvKey, V: KvValue> {
    /// The snapshot: the complete state as of record `seq`. Always the first element.
    Base { seq: usize, entries: HashMap<K, V> },
    /// Record `seq`, applied on top of everything before it. Always `previous seq + 1`.
    Apply(SequencedKv<K, V>),
}

/// The key-value snapshot and the log position it corresponds to, as a single value.
///
/// Keeping both in one [`Singleton`] guarantees that they describe the same instant. The state
/// is a map, and the position is the highest record that the map reflects.
pub type Snapshot<K, V> = (usize, HashMap<K, V>);

/// Applies the snapshot, discards log records it already covers, buffers records that arrive
/// early, and releases records `n + 1, n + 2, ...` strictly in order.
///
/// See the [module docs](self) for the protocol and its preconditions.
pub fn sequence_after_snapshot<'a, K: KvKey + 'a, V: KvValue + 'a, L: Location<'a>>(
    snapshot: Singleton<Snapshot<K, V>, L, Bounded>,
    log: Stream<SequencedKv<K, V>, L, Unbounded, NoOrder>,
) -> Stream<Update<K, V>, L::DropConsistency, Unbounded, GapFree> {
    let released = sliced! {
        let snapshot = use(snapshot, nondet!(
            /// The snapshot is a finished value, so the tick that first observes it only changes
            /// how soon the log starts applying.
        ));
        let batch = use(log, nondet!(
            /// Records are buffered by sequence number and released only in order, so how
            /// arrivals are split into batches does not change the released sequence.
        ));
        // (highest applied seq, records buffered above it)
        let mut state = use::state(|l| {
            let initial: Singleton<(Option<usize>, BTreeMap<usize, Option<KvPayload<K, V>>>), _, _> =
                l.singleton(q!((None, BTreeMap::new())));
            initial
        });

        let arrived = batch.fold(
            q!(|| Vec::new()),
            q!(
                |acc, record| acc.push(record),
                commutative = manual_proof!(/** records are inserted into a map keyed by sequence number, which erases arrival order */)
            ),
        );

        let stepped = state
            .clone()
            .zip(arrived)
            .zip(snapshot)
            .map(q!(|(((applied, mut buffer), arrived), (snapshot_seq, snapshot_entries))| {
                let mut out = Vec::new();

                // The snapshot is adopted exactly once, before anything else is released.
                let applied = match applied {
                    Some(applied) => applied,
                    None => {
                        out.push(Update::Base { seq: snapshot_seq, entries: snapshot_entries });
                        snapshot_seq
                    }
                };

                // Identical records for one seq are interchangeable, so the first one wins.
                for record in arrived {
                    buffer.entry(record.seq).or_insert(record.kv);
                }

                // Records at or below `applied` are covered by the snapshot or already released.
                // Applying them would roll the state back.
                let mut next = applied + 1;
                buffer = buffer.split_off(&next);

                while let Some(kv) = buffer.remove(&next) {
                    out.push(Update::Apply(SequencedKv { seq: next, kv }));
                    next += 1;
                }

                ((Some(next - 1), buffer), out)
            }));

        state = stepped.clone().map(q!(|(state, _)| state));
        stepped.map(q!(|(_, out)| out)).flatten_ordered()
    };

    released.assume_gap_free(nondet!(
        /// The first element is the snapshot, and each later element is the record numbered one
        /// more than the previous one. Nothing is released out of order, repeated or skipped, for
        /// any arrival schedule, so the stream is complete from its first element.
    ))
}

/// Folds a catch-up stream into the local key-value state.
///
/// Returns the sequence number of the last applied record and the key-value map.
///
/// This function requires a [`GapFree`] input on purpose. A log that has lost records, such as
/// one that went through `filter`, would silently produce a wrong state, so it is rejected at
/// compile time:
///
/// ```compile_fail
/// use hydro_lang::live_collections::stream::{GapFree, TotalOrder};
/// use hydro_lang::prelude::*;
/// use hydro_test::cluster::kv_replica::catchup::{Update, materialize};
///
/// fn reject<'a>(updates: Stream<Update<u32, u32>, Process<'a, ()>, Unbounded, GapFree>) {
///     let filtered: Stream<_, _, _, TotalOrder> = updates.filter(q!(|_| true));
///     // error: expected `GapFree`, found `TotalOrder`
///     let _ = materialize(filtered);
/// }
/// ```
///
/// The fold also asserts the stream's shape at runtime: the first element is the snapshot, and
/// every later record is exactly one higher than the previous one. The assertions back up the
/// `assume_gap_free` in [`sequence_after_snapshot`] and catch a mistaken upstream producer.
#[expect(clippy::type_complexity, reason = "state is a pair")]
pub fn materialize<'a, K: KvKey + 'a, V: KvValue + 'a, L: Location<'a>>(
    updates: Stream<Update<K, V>, L, Unbounded, GapFree>,
) -> Singleton<(Option<usize>, HashMap<K, V>), L, Unbounded> {
    updates.fold(
        q!(|| (None, HashMap::new())),
        q!(|state, update| {
            let (applied, map) = state;
            match update {
                Update::Base { seq, entries } => {
                    assert!(applied.is_none(), "the snapshot must be the first update");
                    *applied = Some(seq);
                    *map = entries;
                }
                Update::Apply(record) => {
                    let expected = applied.expect("the snapshot must come first") + 1;
                    assert_eq!(record.seq, expected, "gap in the log: expected {expected}");
                    if let Some(kv) = record.kv {
                        map.insert(kv.key, kv.value);
                    }
                    *applied = Some(record.seq);
                }
            }
        }),
    )
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use hydro_lang::live_collections::stream::NoOrder;
    use hydro_lang::prelude::*;

    use super::super::{KvPayload, SequencedKv};
    use super::*;

    fn put(seq: usize, key: u32, value: u32) -> SequencedKv<u32, u32> {
        SequencedKv {
            seq,
            kv: Some(KvPayload { key, value }),
        }
    }

    /// The expected state after applying `records` (in seq order) up to and including `through`
    /// on top of a snapshot at `n`.
    fn state_through(
        snapshot: &HashMap<u32, u32>,
        n: usize,
        records: &[SequencedKv<u32, u32>],
        through: usize,
    ) -> HashMap<u32, u32> {
        let mut state = snapshot.clone();
        for record in records {
            if record.seq > n && record.seq <= through {
                if let Some(kv) = &record.kv {
                    state.insert(kv.key, kv.value);
                }
            }
        }
        state
    }

    /// The log starts at `k = n` (overlapping the snapshot). Under every arrival order, the
    /// replica never applies a stale record, never skips one, and every observable state is the
    /// snapshot plus a contiguous prefix of the log.
    #[test]
    fn catch_up_applies_a_contiguous_suffix_of_the_log() {
        let snapshot_state = HashMap::from([(1, 10), (2, 20)]);
        let n = 2;
        // seq 2 is covered by the snapshot, and applying it would overwrite 2 -> 20 with 2 -> 99.
        let records = vec![put(2, 2, 99), put(3, 1, 30), put(4, 3, 40), put(5, 3, 50)];

        let mut flow = FlowBuilder::new();
        let node = flow.process::<()>();

        let snapshot = node.singleton(q!((2usize, HashMap::from([(1u32, 10u32), (2u32, 20u32)]))));

        let (log_send, log) = node.sim_input::<SequencedKv<u32, u32>, NoOrder, _>();
        let kv_state = materialize(sequence_after_snapshot(snapshot, log));

        let out_recv = sliced! {
            let current = use(kv_state, nondet!(/** test observes intermediate states */));
            current.into_stream()
        }
        .sim_output();

        let instances = flow.sim().exhaustive(async || {
            log_send.send_many_unordered(records.clone());

            let observed = out_recv
                .collect::<Vec<(Option<usize>, HashMap<u32, u32>)>>()
                .await;

            // Before the snapshot is adopted the replica is explicitly "not caught up": no
            // position and an empty map. It must never go back to that state afterwards.
            let mut last_applied = None;
            for (applied, map) in &observed {
                match applied {
                    None => {
                        assert!(
                            last_applied.is_none(),
                            "went back to the uninitialized state"
                        );
                        assert!(map.is_empty());
                    }
                    Some(applied) => {
                        assert!(
                            *applied >= last_applied.unwrap_or(n),
                            "applied went backwards"
                        );
                        last_applied = Some(*applied);
                        // Every visible state is exactly the snapshot plus a contiguous prefix.
                        assert_eq!(map, &state_through(&snapshot_state, n, &records, *applied));
                    }
                }
            }
            let (applied, map) = observed.last().expect("at least one state");
            assert_eq!(*applied, Some(5));
            assert_eq!(map, &HashMap::from([(1, 30), (2, 20), (3, 50)]));
        });
        assert!(instances > 1, "expected several schedules, saw {instances}");
    }

    /// If the log starts after the snapshot (`k > n + 1`), a record is missing. The replica must
    /// stall at the snapshot rather than apply records across the hole.
    #[test]
    fn catch_up_stalls_when_the_log_has_a_hole() {
        let mut flow = FlowBuilder::new();
        let node = flow.process::<()>();

        let snapshot = node.singleton(q!((2usize, HashMap::from([(1u32, 10u32)]))));

        let (log_send, log) = node.sim_input::<SequencedKv<u32, u32>, NoOrder, _>();
        let kv_state = materialize(sequence_after_snapshot(snapshot, log));

        let out_recv = sliced! {
            let current = use(kv_state, nondet!(/** test observes intermediate states */));
            current.into_stream()
        }
        .sim_output();

        flow.sim().exhaustive(async || {
            // Record 3 is missing, so 4 and 5 cannot be applied.
            log_send.send_many_unordered([put(4, 1, 99), put(5, 1, 100)]);

            let observed = out_recv
                .collect::<Vec<(Option<usize>, HashMap<u32, u32>)>>()
                .await;
            for (applied, map) in observed {
                match applied {
                    // not caught up yet
                    None => assert!(map.is_empty()),
                    // adopted the snapshot, and nothing beyond the hole
                    Some(applied) => {
                        assert_eq!(applied, 2);
                        assert_eq!(map, HashMap::from([(1, 10)]));
                    }
                }
            }
        });
    }
}
