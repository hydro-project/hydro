//! Tests for the asynchrony ("may pend") analysis computed during codegen: see
//! [`OperatorWriteOutput::may_pend`](super::ops::OperatorWriteOutput::may_pend) and
//! [`PendAnalysis`].

use proc_macro2::TokenStream;
use quote::quote;

use super::flat_graph_builder::FlatGraphBuilder;
use super::{
    AsCodeOptions, DfirGraph, GraphNodeId, GraphSubgraphId, PendAnalysis, partition_graph,
};
use crate::diagnostic::Diagnostics;

/// Builds and partitions the given surface syntax, then generates its code to get its
/// [`PendAnalysis`].
fn graph(code: crate::parse::DfirCode) -> (DfirGraph, PendAnalysis) {
    let flat_graph = FlatGraphBuilder::from_dfir(code)
        .build()
        .expect("should build without errors")
        .flat_graph;
    let graph = partition_graph(flat_graph).expect("should partition without errors");
    let (_code, pend) = graph
        .as_code_with_pend(
            &quote! { dfir_rs },
            &AsCodeOptions::default(),
            TokenStream::new(),
            &mut Diagnostics::new(),
        )
        .expect("should generate code without errors");
    (graph, pend)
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
    let (g, pend) = graph(syn::parse_quote! {
        source_iter([1, 2, 3]) -> map(|x| x + 1) -> fold(|| 0, |acc, x| *acc += x) -> for_each(std::mem::drop);
    });
    assert!(!pend.may_pend());
    assert!(!pend.pivot_may_pend(sg(&g, "fold")));
}

/// `source_stream` polls its stream with `#context`'s waker and treats `Pending` as the end of the
/// tick's items, so it does not pend, and neither does a `fold` draining it.
#[test]
fn source_stream_does_not_pend() {
    let (_g, pend) = graph(syn::parse_quote! {
        source_stream(my_stream) -> fold(|| 0, |acc, x| *acc += x) -> for_each(std::mem::drop);
    });
    assert!(!pend.may_pend());
}

/// A pending push operator makes the pivot pend, via the push half, even through a `tee`. Other
/// subgraphs are unaffected.
#[test]
fn async_sink_through_tee() {
    let (g, pend) = graph(syn::parse_quote! {
        t = source_iter([1, 2, 3]) -> tee();
        t[0] -> for_each(std::mem::drop);
        t[1] -> map(|x| x) -> dest_sink(my_sink);
        source_iter([4]) -> for_each(std::mem::drop);
    });
    assert!(pend.may_pend());
    assert!(pend.pivot_may_pend(sg(&g, "tee")));
    // The other subgraph (the second `source_iter`) is synchronous.
    let other = g
        .subgraph_ids()
        .find(|&sg_id| sg_id != sg(&g, "tee"))
        .unwrap();
    assert!(!pend.pivot_may_pend(other));
}

/// Pending does not cross a handoff, including a `defer_tick_lazy` one out of a pending subgraph.
#[test]
fn pending_does_not_cross_handoff() {
    let (g, pend) = graph(syn::parse_quote! {
        t = source_iter([1, 2, 3]) -> tee();
        t -> dest_sink(my_sink);
        t -> defer_tick_lazy() -> map(|x| x) -> for_each(std::mem::drop);
    });
    assert!(pend.pivot_may_pend(sg(&g, "dest_sink")));
    assert_ne!(sg(&g, "dest_sink"), sg(&g, "map"));
    assert!(!pend.pivot_may_pend(sg(&g, "map")));
}

/// Subgraphs inside a `loop { }` block are analyzed like any other.
#[test]
fn loop_block() {
    let (g, pend) = graph(syn::parse_quote! {
        inp = source_iter([1, 2, 3]);
        loop {
            inp -> batch() -> map(|x| x) -> dest_sink(my_sink);
        };
        source_iter([4]) -> filter(|_| true) -> for_each(std::mem::drop);
    });
    assert!(pend.pivot_may_pend(sg(&g, "map")));
    assert!(!pend.pivot_may_pend(sg(&g, "filter")));
}

/// In pull position, an accumulator drains its pending input up front, so its output does not
/// pend.
#[test]
fn pull_fold_cuts_pending() {
    let (g, pend) = graph(syn::parse_quote! {
        source_iter([1, 2, 3]) -> flatten_stream_blocking() -> fold(|| 0, |acc, x| *acc += x) -> for_each(std::mem::drop);
    });
    assert!(pend.may_pend());
    assert!(!pend.pivot_may_pend(sg(&g, "fold")));
}

/// In pull position, `null()` drains its input and pends iff the input does.
#[test]
fn null_pends_iff_input_does() {
    let (_g, pend) = graph(syn::parse_quote! {
        source_iter([1, 2, 3]) -> null() -> for_each(|_: ()| {});
    });
    assert!(!pend.may_pend());

    let (_g, pend) = graph(syn::parse_quote! {
        null() -> for_each(|_: ()| {});
    });
    assert!(!pend.may_pend());

    let (g, pend) = graph(syn::parse_quote! {
        source_iter([1, 2, 3]) -> flatten_stream_blocking() -> null() -> for_each(|_: ()| {});
    });
    assert!(pend.pivot_may_pend(sg(&g, "null")));
}

/// Non-blocking `resolve_futures` polls with `#context`'s waker, so its pull does not pend.
/// `resolve_futures_blocking` (always in push position) polls with the task context, so it does.
#[test]
fn resolve_futures_blocking_pends() {
    let (g, pend) = graph(syn::parse_quote! {
        source_iter([1, 2, 3]) -> resolve_futures() -> fold(|| 0, |acc, x| *acc += x) -> for_each(std::mem::drop);
    });
    assert!(!pend.may_pend());
    assert!(!pend.pivot_may_pend(sg(&g, "resolve_futures")));

    let (g, pend) = graph(syn::parse_quote! {
        source_iter([1, 2, 3]) -> resolve_futures_blocking() -> map(|x| x) -> for_each(std::mem::drop);
    });
    assert!(pend.pivot_may_pend(sg(&g, "map")));
}

/// In push position, an accumulator emits into its output when finalized, so a pending output
/// makes it pend.
#[test]
fn push_fold_passes_pending_back() {
    let (g, pend) = graph(syn::parse_quote! {
        t = source_iter([1, 2, 3]) -> tee();
        t -> for_each(std::mem::drop);
        t -> fold(|| 0, |acc, x| *acc += x) -> dest_sink(my_sink);
    });
    assert!(pend.pivot_may_pend(sg(&g, "tee")));
}

/// `anti_join` drains `neg` up front. `pos` is streamed under `'tick` and drained under `'static`.
#[test]
fn anti_join_depends_on_persistence() {
    let (g, pend) = graph(syn::parse_quote! {
        source_iter([(1, 1)]) -> [pos]aj;
        source_iter([2]) -> flatten_stream_blocking() -> [neg]aj;
        aj = anti_join() -> for_each(std::mem::drop);
    });
    assert!(!pend.pivot_may_pend(sg(&g, "anti_join")));

    let (g, pend) = graph(syn::parse_quote! {
        source_iter([(1, 1)]) -> flatten_stream_blocking() -> [pos]aj;
        source_iter([2]) -> [neg]aj;
        aj = anti_join::<'tick>() -> for_each(std::mem::drop);
    });
    assert!(pend.pivot_may_pend(sg(&g, "anti_join")));

    let (g, pend) = graph(syn::parse_quote! {
        source_iter([(1, 1)]) -> flatten_stream_blocking() -> [pos]aj;
        source_iter([2]) -> [neg]aj;
        aj = anti_join::<'static, 'tick>() -> for_each(std::mem::drop);
    });
    assert!(!pend.pivot_may_pend(sg(&g, "anti_join")));
}

/// `join_multiset_half` drains `build` up front. `probe` is streamed under `'tick` and drained
/// under `'static`.
#[test]
fn join_multiset_half_depends_on_persistence() {
    let (g, pend) = graph(syn::parse_quote! {
        source_iter([(1, 1)]) -> flatten_stream_blocking() -> [build]j;
        source_iter([(1, 2)]) -> [probe]j;
        j = join_multiset_half() -> for_each(std::mem::drop);
    });
    assert!(!pend.pivot_may_pend(sg(&g, "join_multiset_half")));

    let (g, pend) = graph(syn::parse_quote! {
        source_iter([(1, 1)]) -> [build]j;
        source_iter([(1, 2)]) -> flatten_stream_blocking() -> [probe]j;
        j = join_multiset_half::<'tick>() -> for_each(std::mem::drop);
    });
    assert!(pend.pivot_may_pend(sg(&g, "join_multiset_half")));

    let (g, pend) = graph(syn::parse_quote! {
        source_iter([(1, 1)]) -> [build]j;
        source_iter([(1, 2)]) -> flatten_stream_blocking() -> [probe]j;
        j = join_multiset_half::<'tick, 'static>() -> for_each(std::mem::drop);
    });
    assert!(!pend.pivot_may_pend(sg(&g, "join_multiset_half")));
}

/// `join_fused_rhs` reuses `join_fused_lhs`'s codegen with its inputs swapped, so the drained and
/// streamed sides swap too.
#[test]
fn join_fused_rhs_swaps_sides() {
    // `join_fused_rhs` drains port `1` and streams port `0` under `'tick`.
    let (g, pend) = graph(syn::parse_quote! {
        source_iter([(1, 1)]) -> flatten_stream_blocking() -> [0]j;
        source_iter([(1, 2)]) -> [1]j;
        j = join_fused_rhs(Fold(|| 0, |acc: &mut i32, x: i32| *acc += x)) -> for_each(std::mem::drop);
    });
    assert!(pend.pivot_may_pend(sg(&g, "join_fused_rhs")));
}

/// `join`'s pull type follows its inputs' `CanPend`, so one pending input makes it pend.
#[test]
fn join_passes_pending() {
    let (g, pend) = graph(syn::parse_quote! {
        source_iter([(1, 1)]) -> [0]j;
        source_iter([(1, 2)]) -> flatten_stream_blocking() -> [1]j;
        j = join() -> for_each(std::mem::drop);
    });
    assert!(pend.pivot_may_pend(sg(&g, "join")));
}
