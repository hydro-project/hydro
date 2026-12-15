//! A tick-driven stream client embedded in a host application.
//!
//! The shape of a protocol state machine that a host runs through Hydro rather than calling
//! directly: three inputs the host pushes one item at a time (a [`HostTick`] from its event loop
//! on every iteration, and [`Control`] and [`Data`] messages from a cluster of servers), a
//! plain-Rust [`ClientState`] held as sliced state and stepped by each input in source order, and
//! two outputs (a [`Decision`] sent back to a server, and the records the state machine accepted,
//! handed back to the host). All channels are [`EMBEDDED`], so nothing is serialized.
//!
//! `hydro_test_embedded/benches/stream_client.rs` measures what the generated dataflow adds to
//! each event over calling the state machine directly.

use hydro_lang::live_collections::stream::{ExactlyOnce, TotalOrder};
use hydro_lang::location::MemberId;
use hydro_lang::prelude::*;

pub struct Client {}
pub struct Server {}

/// The host's view of its own progress, snapshotted once per event-loop iteration.
#[derive(Clone, Copy, Debug)]
pub struct HostTick {
    /// The host's monotonic clock.
    pub now: u64,
    /// The next record the host still needs.
    pub next_seq: u64,
    /// The server the host would like a stream from, if it needs one.
    pub open_to: Option<u32>,
}

#[derive(Clone, Copy, Debug)]
pub struct ClientConfig {
    /// Records the client may receive past its last acknowledgement.
    pub window: u64,
    /// How long the client lets a stream go without an acknowledgement.
    pub keepalive: u64,
}

/// A server's answer to a [`Decision::Open`].
#[derive(Clone, Copy, Debug)]
pub struct Control {
    pub stream: u32,
    pub start: u64,
    pub accepted: bool,
}

/// A run of records on a stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Data {
    pub stream: u32,
    pub first_seq: u64,
    pub count: u16,
    pub payload: [u64; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Open { stream: u32, start: u64 },
    Ack { stream: u32, up_to: u64 },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    Opening,
    Streaming,
}

/// The client's state machine: at most one stream at a time, opened on a tick that asks for one,
/// acknowledged every half window of progress or every `keepalive`.
#[derive(Clone, Copy, Debug, Default)]
pub struct ClientState {
    phase: Phase,
    stream: u32,
    server: u32,
    received_to: u64,
    acked_to: u64,
    last_sent: u64,
}

impl ClientState {
    pub fn idle() -> Self {
        Self::default()
    }

    pub fn on_control(&mut self, message: Control) {
        if self.phase != Phase::Opening || message.stream != self.stream {
            return;
        }
        if message.accepted {
            self.phase = Phase::Streaming;
            self.received_to = message.start;
            self.acked_to = message.start;
        } else {
            self.phase = Phase::Idle;
        }
    }

    /// Accepts a run of records on the open stream that is not already acknowledged.
    pub fn on_data(&mut self, message: Data) -> Option<Data> {
        if self.phase != Phase::Streaming || message.stream != self.stream {
            return None;
        }
        let end = message.first_seq + u64::from(message.count);
        if end <= self.acked_to {
            return None;
        }
        self.received_to = self.received_to.max(end);
        Some(message)
    }

    /// Decides what to send a server, if anything, given the host's progress.
    pub fn on_tick(&mut self, tick: HostTick, config: &ClientConfig) -> Option<(u32, Decision)> {
        match self.phase {
            Phase::Idle => {
                let server = tick.open_to?;
                self.stream = self.stream.wrapping_add(1);
                self.server = server;
                self.phase = Phase::Opening;
                self.received_to = tick.next_seq;
                self.acked_to = tick.next_seq;
                self.last_sent = tick.now;
                Some((
                    server,
                    Decision::Open {
                        stream: self.stream,
                        start: tick.next_seq,
                    },
                ))
            }
            Phase::Opening => {
                if tick.now.saturating_sub(self.last_sent) >= config.keepalive {
                    self.phase = Phase::Idle;
                }
                None
            }
            Phase::Streaming => {
                let progress = tick.next_seq.max(self.acked_to);
                let half_window_due = progress - self.acked_to >= config.window / 2;
                let keepalive_due = tick.now.saturating_sub(self.last_sent) >= config.keepalive;
                if !(half_window_due || keepalive_due) {
                    return None;
                }
                self.acked_to = progress;
                self.last_sent = tick.now;
                Some((
                    self.server,
                    Decision::Ack {
                        stream: self.stream,
                        up_to: progress,
                    },
                ))
            }
        }
    }
}

/// The client cluster's dataflow and the server cluster it talks to. The servers have no logic
/// here: their embedded inputs are what a host feeds in on their behalf, and the decisions sent
/// to them are dropped.
pub fn stream_client<'a>(flow: &mut FlowBuilder<'a>) -> (Cluster<'a, Client>, Cluster<'a, Server>) {
    let client = flow.cluster::<Client, u32>();
    let server = flow.cluster::<Server, u32>();

    let ticks: Stream<HostTick, Cluster<'a, Client>> = client.embedded_input("ticks");
    let config: Singleton<ClientConfig, Cluster<'a, Client>, Bounded> =
        client.embedded_singleton_input("config");
    let control: Stream<(MemberId<Client>, Control), Cluster<'a, Server>> =
        server.embedded_input("control");
    let data: Stream<(MemberId<Client>, Data), Cluster<'a, Server>> = server.embedded_input("data");

    // The host's transport may reorder, duplicate and drop; the state machine ignores what it
    // cannot use, so each message only needs to arrive at most once per send.
    let control = control
        .demux(
            &client,
            EMBEDDED
                .may_reorder()
                .may_duplicate()
                .may_delay_forever()
                .name("control"),
        )
        .entries()
        .assume_retries::<ExactlyOnce>(nondet!(
            /// A duplicate `Control` re-applies a transition `on_control` already took, or misses
            /// its stream and is ignored.
        ));
    let data = data
        .demux(
            &client,
            EMBEDDED
                .may_reorder()
                .may_duplicate()
                .may_delay_forever()
                .name("data"),
        )
        .entries()
        .assume_retries::<ExactlyOnce>(nondet!(
            /// A duplicate `Data` is accepted again; the host deduplicates by sequence number.
        ));

    let (decisions, accepted) = sliced! {
        let tick_batch = use::batch(ticks, nondet!(
            /// Only the newest tick in a slice decides, and a tick is a full snapshot, so
            /// which ticks share a slice only changes when a decision goes out.
        ));
        let control_batch = use::batch(control, nondet!(
            /// A control message lands before or after a tick; either order is a valid run.
        ));
        let data_batch = use::batch(data, nondet!(
            /// Data lands before or after a tick or a control message; the state machine
            /// accepts it either way once the stream is open.
        ));
        // Starts empty, not from an initial singleton, which Hydro would clone on every tick
        // (<https://github.com/hydro-project/hydro/issues/3219>).
        let mut state = use::state_null::<Optional<ClientState, Tick<_>, Bounded>>();

        // `by_mut` accesses run in source order: control, then data, then the newest tick.
        let control_state = state.by_mut();
        control_batch
            .assume_ordering::<TotalOrder>(nondet!(
                /// A stream gets one `Control` per `Open`, so there is nothing to order.
            ))
            .for_each(q!(move |(_server, message): (MemberId<Server>, Control)| {
                control_state
                    .get_or_insert_with(ClientState::idle)
                    .on_control(message);
            }));

        let data_state = state.by_mut();
        let accepted = data_batch.filter_map(q!(
            move |(_server, message): (MemberId<Server>, Data)| {
                data_state
                    .get_or_insert_with(ClientState::idle)
                    .on_data(message)
            },
            commutative = manual_proof!(
                /// `on_data` accepts a run iff it reaches past `acked_to`, which only ticks
                /// move, and records `received_to` as a max, so any order accepts the same runs.
            )
        ));

        let tick_state = state.by_mut();
        let config = config.clone_into_tick(tick_batch.location());
        let config_reader = config.by_ref();
        let decisions = tick_batch
            .last()
            .into_stream()
            .filter_map(q!(move |tick: HostTick| {
                let (server, decision) = tick_state
                    .get_or_insert_with(ClientState::idle)
                    .on_tick(tick, config_reader)?;
                Some((MemberId::from_raw_id(server), decision))
            }));

        (decisions, accepted)
    };

    _ = decisions
        .demux(
            &server,
            EMBEDDED
                .may_reorder()
                .may_duplicate()
                .may_delay_forever()
                .name("decisions"),
        )
        .values();

    accepted
        .assume_ordering::<TotalOrder>(nondet!(
            /// The host handles each accepted run by its own sequence number.
        ))
        .embedded_output("accepted");

    (client, server)
}
