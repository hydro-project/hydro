//! [`PendAnalysis`]: which parts of a [`DfirGraph`](super::DfirGraph)'s generated code may pend.

use slotmap::SecondaryMap;

use crate::graph_ids::GraphSubgraphId;

/// Which parts of the generated code may pend, computed during codegen by
/// [`DfirGraph::as_code_with_pend`](super::DfirGraph::as_code_with_pend) from each operator's
/// [`OperatorWriteOutput::may_pend`](super::ops::OperatorWriteOutput::may_pend).
#[derive(Clone, Debug, Default)]
pub struct PendAnalysis {
    /// Whether each subgraph's pivot (the pull-to-push `send_push`) may pend.
    pub(super) subgraph_pivot: SecondaryMap<GraphSubgraphId, bool>,
    /// Whether any operator may pend.
    pub(super) may_pend: bool,
}

impl PendAnalysis {
    /// Whether the subgraph's pivot (the pull-to-push `send_push`) may pend.
    pub fn pivot_may_pend(&self, subgraph_id: GraphSubgraphId) -> bool {
        *self
            .subgraph_pivot
            .get(subgraph_id)
            .expect("Subgraph not found.")
    }

    /// Whether anything in the dataflow may pend. Any pending eager step pends through an input,
    /// which is itself an operator which may pend.
    ///
    /// If `false`, codegen emits the tick as a plain `FnMut` closure rather than an `async` one.
    /// With [`AsCodeOptions::include_metrics_tracking`](super::AsCodeOptions::include_metrics_tracking),
    /// each subgraph whose operators may pend is wrapped in an instrumented `async` block, and each
    /// synchronous subgraph in an instrumented closure.
    pub fn may_pend(&self) -> bool {
        self.may_pend
    }
}
