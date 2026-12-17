//! Streams the numbers 0..10 from one process to another with the reconnecting wrapper from
//! `hydro_test::distributed::gap_free_reconnect`, and prints what the receiver gets.
//!
//! The receiver's output has the `GapFree` ordering guarantee, so it can feed APIs that need a
//! complete, ordered sequence, even though the wrapper tolerates lost, duplicated and reordered
//! messages on the wire. Local deployments only support `TCP.fail_stop()`, which never loses
//! messages in the middle, so this run exercises the happy path. The simulator tests in the
//! library module cover reordering and delay, and the module docs explain how a lossy transport
//! plugs in (`TCP.lossy(..)` under Maelstrom).

use std::time::Duration;

use hydro_deploy::Deployment;
use hydro_lang::deploy::TrybuildHost;
use hydro_lang::live_collections::stream::GapFree;
use hydro_lang::prelude::*;
use hydro_test::distributed::gap_free_reconnect::{Receiver, Sender, gap_free_over_unreliable};

#[tokio::main]
async fn main() {
    let mut deployment = Deployment::new();

    let mut flow = FlowBuilder::new();
    let sender = flow.process::<Sender>();
    let receiver = flow.process::<Receiver>();

    // The sender's input is a complete sequence from its first element.
    let input: Stream<u32, _, Unbounded, GapFree> = sender
        .source_iter(q!(0..10u32))
        .assume_gap_free(nondet!(/** `source_iter` yields the whole range from its start */))
        .weaken_boundedness();

    // Ask the sender to resume every second. After a reconnect, the first request that gets
    // through makes the sender replay whatever the receiver is missing.
    let resume_trigger = receiver.source_interval(q!(Duration::from_secs(1)));

    let output = gap_free_over_unreliable(
        &sender,
        &receiver,
        input,
        resume_trigger,
        TCP.fail_stop().bincode(),
        TCP.fail_stop().bincode(),
    );

    // `for_each` needs an ordered, exactly-once stream, and the output satisfies that.
    output.for_each(q!(|n| println!("received {n}")));

    let _nodes = flow
        .with_process(&sender, TrybuildHost::new(deployment.Localhost()))
        .with_process(&receiver, TrybuildHost::new(deployment.Localhost()))
        .deploy(&mut deployment);

    deployment.deploy().await.unwrap();
    deployment.start().await.unwrap();

    tokio::time::sleep(Duration::from_secs(5)).await;
    deployment.stop().await.unwrap();
}

#[test]
fn test() {
    use example_test::run_current_example;

    let mut run = run_current_example!();
    for n in 0..10 {
        run.read_string(&format!(
            "[hydro_test::distributed::gap_free_reconnect::Receiver (process loc2v1)] received {n}\n"
        ));
    }
}
