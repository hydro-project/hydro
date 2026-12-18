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

// ---------------------------------------------------------------------------------------------
// Counterexamples for the "fall-through" simplification (coloring inside the fixpoint loop).
// ---------------------------------------------------------------------------------------------

/// Same graph as [`linear_chain_between_handoffs_is_one_subgraph`], but the chain's inner edge
/// is *declared first*, so it is visited before either boundary edge on every pass. Coloring at
/// a boundary does not set `progress`, so if the first pass colors but merges nothing, the
/// fixpoint stops before the newly-colored chain is ever revisited.
#[test]
fn linear_chain_between_handoffs_edge_order_inner_first() {
    let (handoffs, subgraphs) = partition_counts(syn::parse_quote! {
        mid = map(|x| x + 1) -> filter_map(Some);
        source_iter(1..=3u32) -> handoff() -> mid;
        mid -> handoff() -> for_each(|x| println!("{x}"));
    });
    assert_eq!(2, handoffs);
    assert_eq!(3, subgraphs);
}

/// Same as [`linear_chain_between_loop_boundaries_is_one_subgraph`] but with the chain's inner
/// edges declared before the loop-crossing edges, and nothing else in the graph that can merge
/// on the first pass.
#[test]
fn linear_chain_between_loop_boundaries_edge_order_inner_first() {
    let (handoffs, subgraphs) = partition_counts(syn::parse_quote! {
        inp = source_iter(1..=3u32);
        loop {
            mid = batch_eager() -> map(|x| x + 1) -> filter_map(Some);
            inp -> mid;
            mid -> out;
        };
        out = all_iterations() -> handoff() -> for_each(|x| println!("{x}"));
    });
    // Loop entry, loop exit, explicit handoff.
    assert_eq!(3, handoffs);
    // `source_iter` | `batch_eager -> map -> filter_map` | `all_iterations` | `for_each`.
    assert_eq!(4, subgraphs);
}

/// The cross-loop branch unconditionally overwrites `src` to `Push`. If `src` is a multi-input
/// (`Pull`) operator like `union()`, a `Push` predecessor (`tee()`) then sees `(Push, Push)` and
/// merges into the same subgraph as the union: a push op feeding a pull op inside one subgraph.
#[test]
fn cross_loop_edge_must_not_recolor_pull_union_to_push() {
    let (handoffs, subgraphs) = partition_counts(syn::parse_quote! {
        t = source_iter(1..=3u32) -> tee();
        u = union();
        loop {
            u -> batch_eager() -> for_each(|x| println!("{x}"));
        };
        t -> u;
        t -> map(|x| x * 2) -> u;
    });
    // `tee -> union` (push-to-pull), `map -> union` (push-to-pull), loop entry.
    assert_eq!(3, handoffs);
    // `source_iter -> tee -> map` | `union` | `batch_eager -> for_each`.
    assert_eq!(3, subgraphs);
}

/// A pure cycle of linear operators has no source, sink, handoff, or loop boundary anywhere, so
/// nothing can seed a color; only the `defer_tick()` barrier edge can.
#[test]
fn pure_linear_cycle_colors() {
    let (handoffs, subgraphs) = partition_counts(syn::parse_quote! {
        x = map(|x: u32| x + 1) -> map(|x| x * 2) -> defer_tick() -> x;
    });
    // `defer_tick()` cannot join the subgraph of its input (barrier enemy pair), so the best
    // partition is `{map, map}` | `{defer_tick}` with two handoffs.
    assert_eq!(2, handoffs);
    assert_eq!(2, subgraphs);
}

/// An isolated `(0, 0)` operator can never be colored; it must be rejected with a diagnostic
/// before the coloring fixpoint rather than tripping the "all nodes colored" assertion.
#[test]
fn isolated_node_is_a_diagnostic() {
    let flat_graph = FlatGraphBuilder::from_dfir(syn::parse_quote! {
        null();
    })
    .build()
    .expect("should build without errors")
    .flat_graph;
    let err = partition_graph(flat_graph).expect_err("isolated node should fail to partition");
    assert!(
        format!("{}", err.diagnostic).contains("Degenerate subgraph detected"),
        "unexpected diagnostic: {}",
        err.diagnostic
    );
}
