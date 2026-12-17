//! Tests for the subgraph partitioner: see [`super::partition_graph`].

use super::flat_graph_builder::FlatGraphBuilder;
use super::{GraphNode, partition_graph};

/// Partitions the given surface syntax and returns `(handoff count, subgraph count)`.
fn partition_counts(code: crate::parse::DfirCode) -> (usize, usize) {
    let flat_graph = FlatGraphBuilder::from_dfir(code)
        .build()
        .expect("should build without errors")
        .flat_graph;
    let graph = partition_graph(flat_graph).expect("should partition without errors");
    let handoffs = graph
        .nodes()
        .filter(|(_, node)| matches!(node, GraphNode::Handoff { .. }))
        .count();
    (handoffs, graph.subgraphs().count())
}

/// A chain of linear (unary-in, unary-out) operators whose ends are both handoff boundaries
/// has no intrinsic push/pull color anywhere. The partitioner must still fuse the chain into
/// one subgraph, rather than giving up on every `(None, None)` edge and putting a handoff
/// between each pair of operators.
///
/// Regression test: this is the shape every Hydro tick input takes (`batch_eager()` after the
/// loop-entry handoff, `all_iterations()` after the loop-exit handoff), and it used to cost a
/// handoff per operator.
#[test]
fn linear_chain_between_loop_boundaries_is_one_subgraph() {
    let (handoffs, subgraphs) = partition_counts(syn::parse_quote! {
        inp = source_iter(1..=3u32);
        loop {
            inp -> batch_eager() -> map(|x| x + 1) -> filter_map(Some) -> out;
        };
        out = all_iterations() -> for_each(|x| println!("{x}"));
    });
    // Loop entry and loop exit only.
    assert_eq!(2, handoffs);
    // `source_iter` | `batch_eager -> map -> filter_map` | `all_iterations -> for_each`.
    assert_eq!(3, subgraphs);
}

/// The same chain at the root level, between two explicit `handoff()`s.
#[test]
fn linear_chain_between_handoffs_is_one_subgraph() {
    let (handoffs, subgraphs) = partition_counts(syn::parse_quote! {
        source_iter(1..=3u32) -> handoff() -> map(|x| x + 1) -> filter_map(Some) -> handoff() -> for_each(|x| println!("{x}"));
    });
    assert_eq!(2, handoffs);
    assert_eq!(3, subgraphs);
}

/// A chain seeded from one end (a sink inside the loop) was already fused; make sure it still is.
#[test]
fn linear_chain_ending_in_sink_is_one_subgraph() {
    let (handoffs, subgraphs) = partition_counts(syn::parse_quote! {
        inp = source_iter(1..=3u32);
        loop {
            inp -> batch_eager() -> map(|x| x + 1) -> filter_map(Some) -> for_each(|x| println!("{x}"));
        };
    });
    assert_eq!(1, handoffs);
    assert_eq!(2, subgraphs);
}

/// Seeding must not over-fuse: a `defer_tick()` back-edge is still a handoff, and the operators
/// on either side of it stay in separate subgraphs.
#[test]
fn defer_tick_edge_still_splits() {
    let (handoffs, subgraphs) = partition_counts(syn::parse_quote! {
        source_iter(1..=3u32) -> map(|x| x + 1) -> defer_tick() -> map(|x| x * 2) -> for_each(|x| println!("{x}"));
    });
    assert_eq!(1, handoffs);
    assert_eq!(2, subgraphs);
}
