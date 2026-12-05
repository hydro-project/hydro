//! Tests for the asynchrony ("may pend") analysis in [`DfirGraph`]: see `DfirGraph::compute_pend`.

use super::flat_graph_builder::FlatGraphBuilder;
use super::{DfirGraph, GraphNodeId, GraphSubgraphId, partition_graph};

/// Builds and partitions the given surface syntax.
fn graph(code: crate::parse::DfirCode) -> DfirGraph {
    let flat_graph = FlatGraphBuilder::from_dfir(code)
        .build()
        .expect("should build without errors")
        .flat_graph;
    partition_graph(flat_graph).expect("should partition without errors")
}

/// The (unique) operator node with the given name.
fn op(graph: &DfirGraph, name: &str) -> GraphNodeId {
    let mut found = graph.node_ids().filter(|&node_id| {
        graph
            .node_op_inst(node_id)
            .is_some_and(|op_inst| op_inst.op_constraints.name == name)
    });
    let node_id = found
        .next()
        .unwrap_or_else(|| panic!("no `{name}` operator"));
    assert!(found.next().is_none(), "multiple `{name}` operators");
    node_id
}

/// The subgraph containing the given operator.
fn sg(graph: &DfirGraph, name: &str) -> GraphSubgraphId {
    graph.node_subgraph(op(graph, name)).unwrap()
}

/// Nothing pends in a purely synchronous dataflow.
#[test]
fn all_sync() {
    let g = graph(syn::parse_quote! {
        source_iter([1, 2, 3]) -> map(|x| x + 1) -> fold(|| 0, |acc, x| *acc += x) -> for_each(std::mem::drop);
    });
    assert!(!g.may_pend());
    assert!(!g.pivot_may_pend(sg(&g, "fold")));
    assert!(!g.op_eager_may_pend(op(&g, "fold")));
}

/// An `is_async` push operator makes the pivot pend, via the push side, even through a `tee`.
/// Other subgraphs are unaffected.
#[test]
fn async_sink_through_tee() {
    let g = graph(syn::parse_quote! {
        t = source_iter([1, 2, 3]) -> tee();
        t[0] -> for_each(std::mem::drop);
        t[1] -> map(|x| x) -> dest_sink(my_sink);
        source_iter([4]) -> for_each(std::mem::drop);
    });
    assert!(g.may_pend());
    assert!(g.pivot_may_pend(sg(&g, "tee")));
    // The other subgraph (the second `source_iter`) is synchronous.
    let other = g
        .subgraph_ids()
        .find(|&sg_id| sg_id != sg(&g, "tee"))
        .unwrap();
    assert!(!g.pivot_may_pend(other));
}

/// A barrier operator pends itself when its input does, but its output is synchronous.
#[test]
fn barrier_cuts_pending() {
    let g = graph(syn::parse_quote! {
        source_iter([1, 2, 3]) -> resolve_futures() -> fold(|| 0, |acc, x| *acc += x) -> for_each(std::mem::drop);
    });
    assert!(g.may_pend());
    assert!(g.op_eager_may_pend(op(&g, "fold")));
    assert!(!g.pivot_may_pend(sg(&g, "fold")));
}

/// `anti_join` drains `neg` eagerly and streams `pos` (draining it too under `'static`
/// persistence): pending on `neg` makes its eager step pend but not its output; pending on
/// `pos` makes both pend.
#[test]
fn anti_join_is_asymmetric() {
    let g = graph(syn::parse_quote! {
        source_iter([1]) -> [pos]aj;
        source_iter([2]) -> resolve_futures() -> [neg]aj;
        aj = anti_join() -> for_each(std::mem::drop);
    });
    assert!(g.op_eager_may_pend(op(&g, "anti_join")));
    assert!(!g.pivot_may_pend(sg(&g, "anti_join")));

    let g = graph(syn::parse_quote! {
        source_iter([1]) -> resolve_futures() -> [pos]aj;
        source_iter([2]) -> [neg]aj;
        aj = anti_join() -> for_each(std::mem::drop);
    });
    assert!(g.op_eager_may_pend(op(&g, "anti_join")));
    assert!(g.pivot_may_pend(sg(&g, "anti_join")));
}

/// `join` drains at tick start *and* streams: one pending input pends both its eager step and
/// its output.
#[test]
fn join_is_eager_passthrough() {
    let g = graph(syn::parse_quote! {
        source_iter([(1, 1)]) -> [0]j;
        source_iter([(1, 2)]) -> resolve_futures() -> [1]j;
        j = join() -> for_each(std::mem::drop);
    });
    assert!(g.op_eager_may_pend(op(&g, "join")));
    assert!(g.pivot_may_pend(sg(&g, "join")));
}
