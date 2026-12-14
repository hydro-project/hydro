//! What the generated dataflow adds to each event of a host-driven state machine.
//!
//! [`hydro_test::embedded::stream_client`] is a protocol state machine a host runs through Hydro:
//! on each event the host puts one item into an input, runs the graph with
//! [`Dfir::run_available_sync`](dfir_rs::scheduled::context::Dfir::run_available_sync), and
//! takes at most one item from each output. The `state_machine` variants call the same
//! [`ClientState`] directly and are the floor; the `embedded` variants go through the graph, so
//! their difference is the cost of the scheduler, the handoffs, the three `batch`es, the
//! `state_null` + `by_mut` state and the embedded channels, per event.
//!
//! Three events, each on an open stream and none sending anything the state machine does not:
//! - `data`: one run of records, accepted.
//! - `tick_idle`: a tick with no progress and no timer due.
//! - `tick_ack`: a tick half a window past the last acknowledgement, so an `Ack` goes out.
//!
//! Run with `cargo bench -p hydro_test_embedded --features test_embedded --bench stream_client`.

use std::cell::Cell;
use std::hint::black_box;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll};

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use dfir_rs::scheduled::context::DfirErasedSync;
use hydro_lang::compile::embedded_runtime::{
    Acknowledgements, ChannelConfiguration, EmbeddedInputChannel, EmbeddedNetworkInputChannel,
    EmbeddedNetworkOutputChannel, EmbeddedOutputChannel, Promises,
};
use hydro_lang::networking::EMBEDDED;
use hydro_lang::prelude::manual_proof;
use hydro_test::embedded::stream_client::{
    ClientConfig, ClientState, Control, Data, Decision, HostTick,
};
use hydro_test_embedded::stream_client_embedded::stream_client;

const SERVER: u32 = 7;
const START: u64 = 1_000;
/// Every event happens at this time, so no keepalive fires during a run.
const NOW: u64 = 1_000_000;
const CONFIG: ClientConfig = ClientConfig {
    window: 256,
    keepalive: 100,
};
/// Half the window, so every tick that advances this far owes an acknowledgement.
const HALF_WINDOW: u64 = CONFIG.window / 2;

/// Holds at most one item passing between the host and the graph, so no event allocates.
///
/// One slot is enough because the host runs the graph as soon as it gives it an input, and each
/// run emits at most one item per output, which the host takes before the next run. As an input
/// `Stream`, `Pending` only ends this tick's pull: the graph polls every input on each tick, so
/// it needs no waker.
struct Mailbox<T>(Rc<Cell<Option<T>>>);

impl<T> Mailbox<T> {
    fn new() -> Self {
        Self(Rc::new(Cell::new(None)))
    }

    fn share(&self) -> Self {
        Self(Rc::clone(&self.0))
    }

    fn put(&self, item: T) {
        assert!(
            self.0.replace(Some(item)).is_none(),
            "mailbox for {} already holds an item",
            std::any::type_name::<T>()
        );
    }

    fn take(&self) -> Option<T> {
        self.0.take()
    }
}

impl<T> dfir_rs::futures::Stream for Mailbox<T> {
    type Item = T;

    fn poll_next(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Option<T>> {
        self.take()
            .map_or(Poll::Pending, |item| Poll::Ready(Some(item)))
    }
}

/// The host's side of the generated client graph. Network channels carry the peer's raw member
/// id (`u32`) at the host boundary.
struct Host {
    graph: DfirErasedSync<()>,
    ticks: Mailbox<HostTick>,
    control: Mailbox<(u32, Control)>,
    data: Mailbox<(u32, Data)>,
    accepted: Mailbox<Data>,
    decisions: Mailbox<(u32, Decision)>,
}

impl Host {
    fn new() -> Self {
        let (ticks, control, data) = (Mailbox::new(), Mailbox::new(), Mailbox::new());
        let (accepted, decisions) = (Mailbox::new(), Mailbox::new());
        let (accepted_sink, decision_sink) = (accepted.share(), decisions.share());

        let graph = stream_client(
            stream_client::EmbeddedInputs {
                ticks: EmbeddedInputChannel::new(
                    ticks.share(),
                    Promises::new()
                        .total_order(manual_proof!(
                            /// The host pushes one tick per iteration, in iteration order.
                        ))
                        .exactly_once(manual_proof!(
                            /// Each tick is one iteration's snapshot, pushed once.
                        )),
                ),
                config: CONFIG,
            },
            stream_client::EmbeddedOutputs {
                accepted: EmbeddedOutputChannel::new(
                    move |item| accepted_sink.put(item),
                    Acknowledgements::new().no_order(),
                ),
            },
            stream_client::EmbeddedNetworkIn {
                control: EmbeddedNetworkInputChannel::new(
                    control.share(),
                    ChannelConfiguration::new(
                        EMBEDDED.may_reorder().may_duplicate().may_delay_forever(),
                    ),
                    Promises::new(),
                ),
                data: EmbeddedNetworkInputChannel::new(
                    data.share(),
                    ChannelConfiguration::new(
                        EMBEDDED.may_reorder().may_duplicate().may_delay_forever(),
                    ),
                    Promises::new(),
                ),
            },
            stream_client::EmbeddedNetworkOut {
                decisions: EmbeddedNetworkOutputChannel::new(
                    move |item| decision_sink.put(item),
                    ChannelConfiguration::new(
                        EMBEDDED.may_reorder().may_duplicate().may_delay_forever(),
                    ),
                    Acknowledgements::new(),
                ),
            },
        );

        Self {
            graph: graph.into_erased_sync(),
            ticks,
            control,
            data,
            accepted,
            decisions,
        }
    }

    fn run_tick(&mut self, tick: HostTick) -> Option<Decision> {
        self.ticks.put(tick);
        self.graph.run_available_sync();
        self.decisions.take().map(|(_, decision)| decision)
    }

    fn feed_control(&mut self, message: Control) {
        self.control.put((SERVER, message));
        self.graph.run_available_sync();
    }

    fn feed_data(&mut self, message: Data) -> Option<Data> {
        self.data.put((SERVER, message));
        self.graph.run_available_sync();
        self.accepted.take()
    }
}

fn tick(next_seq: u64, open_to: Option<u32>) -> HostTick {
    HostTick {
        now: NOW,
        next_seq,
        open_to,
    }
}

fn data(first_seq: u64) -> Data {
    Data {
        stream: 1,
        first_seq,
        count: 15,
        payload: [0xDEAD_BEEF, 0xCAFE_F00D],
    }
}

/// The server's acceptance of the stream the first tick opens.
fn acceptance() -> Control {
    Control {
        stream: 1,
        start: START,
        accepted: true,
    }
}

/// A state machine whose stream to `SERVER` was accepted at `START`.
fn streaming_state() -> ClientState {
    let mut state = ClientState::idle();
    assert!(state.on_tick(tick(START, Some(SERVER)), &CONFIG).is_some());
    state.on_control(acceptance());
    state
}

/// A host whose graph's stream to `SERVER` was accepted at `START`.
fn streaming_host() -> Host {
    let mut host = Host::new();
    assert!(host.run_tick(tick(START, Some(SERVER))).is_some());
    host.feed_control(acceptance());
    host
}

fn bench_data(c: &mut Criterion) {
    let mut group = c.benchmark_group("embedded/stream_client/data");
    group.bench_function(BenchmarkId::from_parameter("state_machine"), |b| {
        let mut state = streaming_state();
        b.iter(|| {
            state
                .on_data(black_box(data(START)))
                .map(|accepted| accepted.count)
        });
    });
    group.bench_function(BenchmarkId::from_parameter("embedded"), |b| {
        let mut host = streaming_host();
        b.iter(|| {
            host.feed_data(black_box(data(START)))
                .map(|accepted| accepted.count)
        });
    });
    group.finish();
}

fn bench_tick_idle(c: &mut Criterion) {
    let mut group = c.benchmark_group("embedded/stream_client/tick_idle");
    group.bench_function(BenchmarkId::from_parameter("state_machine"), |b| {
        let mut state = streaming_state();
        b.iter(|| {
            assert!(
                state
                    .on_tick(black_box(tick(START, None)), &CONFIG)
                    .is_none()
            )
        });
    });
    group.bench_function(BenchmarkId::from_parameter("embedded"), |b| {
        let mut host = streaming_host();
        b.iter(|| assert!(host.run_tick(black_box(tick(START, None))).is_none()));
    });
    group.finish();
}

fn bench_tick_ack(c: &mut Criterion) {
    let mut group = c.benchmark_group("embedded/stream_client/tick_ack");
    group.bench_function(BenchmarkId::from_parameter("state_machine"), |b| {
        let mut state = streaming_state();
        let mut at = START;
        b.iter(|| {
            at += HALF_WINDOW;
            assert!(state.on_tick(black_box(tick(at, None)), &CONFIG).is_some());
        });
    });
    group.bench_function(BenchmarkId::from_parameter("embedded"), |b| {
        let mut host = streaming_host();
        let mut at = START;
        b.iter(|| {
            at += HALF_WINDOW;
            assert!(host.run_tick(black_box(tick(at, None))).is_some());
        });
    });
    group.finish();
}

criterion_group!(benches, bench_data, bench_tick_idle, bench_tick_ack);
criterion_main!(benches);
