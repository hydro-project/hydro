//! DFIR's operators

use std::collections::HashMap;
use std::fmt::{Debug, Display};
use std::ops::{Bound, RangeBounds};
use std::sync::OnceLock;

use documented::DocumentedVariants;
use proc_macro2::{Ident, Literal, Span, TokenStream};
use quote::quote_spanned;
use serde::{Deserialize, Serialize};
use slotmap::Key;
use syn::punctuated::Punctuated;
use syn::{Expr, Token, parse_quote_spanned};

use super::{
    AsCodeOptions, GraphLoopId, GraphNode, GraphNodeId, GraphSubgraphId, OpInstGenerics,
    OperatorInstance, PortIndexValue,
};
use crate::diagnostic::{Diagnostic, Diagnostics, Level};
use crate::parse::{Operator, PortIndex};

/// The delay (soft barrier) type, for each input to an operator if needed.
#[derive(Clone, Copy, PartialOrd, Ord, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum DelayType {
    /// Input must be collected over the previous tick.
    Tick,
    /// Input must be collected over the previous tick but also not cause a new tick to occur.
    TickLazy,
    /// Input must be collected over the previous loop iteration. Causes the loop to re-fire.
    Loop,
    /// Input must be collected over the previous loop iteration. Does NOT cause the loop to re-fire.
    LoopLazy,
}

/// Specification of the named (or unnamed) ports for an operator's inputs or outputs.
pub enum PortListSpec {
    /// Any number of unnamed (or optionally named) ports.
    Variadic,
    /// A specific number of named ports.
    Fixed(Punctuated<PortIndex, Token![,]>),
}

/// An instance of this struct represents a single dfir operator.
pub struct OperatorConstraints {
    /// Operator's name.
    pub name: &'static str,
    /// Operator categories, for docs.
    pub categories: &'static [OperatorCategory],

    // TODO: generic argument ranges.
    /// Input argument range required to not show an error.
    pub hard_range_inn: &'static dyn RangeTrait<usize>,
    /// Input argument range required to not show a warning.
    pub soft_range_inn: &'static dyn RangeTrait<usize>,
    /// Output argument range required to not show an error.
    pub hard_range_out: &'static dyn RangeTrait<usize>,
    /// Output argument range required to not show an warning.
    pub soft_range_out: &'static dyn RangeTrait<usize>,
    /// Number of arguments i.e. `operator(a, b, c)` has `num_args = 3`.
    pub num_args: usize,
    /// How many persistence lifetime arguments can be provided.
    pub persistence_args: &'static dyn RangeTrait<usize>,
    // /// How many (non-persistence) lifetime arguments can be provided.
    // pub lifetime_args: &'static dyn RangeTrait<usize>,
    /// How many generic type arguments can be provided.
    pub type_args: &'static dyn RangeTrait<usize>,
    /// If this operator receives external inputs and therefore must be in
    /// stratum 0.
    pub is_external_input: bool,
    /// Flo semantics type.
    pub flo_type: Option<FloType>,

    /// What named or numbered input ports to expect?
    pub ports_inn: Option<fn() -> PortListSpec>,
    /// What named or numbered output ports to expect?
    pub ports_out: Option<fn() -> PortListSpec>,

    /// Determines if this input must be preceeded by a stratum barrier.
    pub input_delaytype_fn: fn(&PortIndexValue) -> Option<DelayType>,
    /// Whether the operator's own pipe stage may pend regardless of its ports, because it polls
    /// a future, stream or sink (`dest_sink*`, `resolve_futures*`, `*_blocking`,
    /// `scan_async_blocking`). Such an operator makes its subgraph's pivot asynchronous on its
    /// own; see [`PortPend`] for how asynchrony flows through the other operators.
    pub is_async: bool,
    /// How asynchrony flows through each port of the operator, toward its subgraph's pivot. Called
    /// with `(port, is_output)`; see [`PortPend`]. The analysis consults the input ports of
    /// pull-position operators and the output ports of push-position operators.
    pub port_pend_fn: fn(&PortIndexValue, bool) -> PortPend,
    /// The operator's codegen. Returns code that is emited is several different locations. See [`OperatorWriteOutput`].
    pub write_fn: WriteFn,
}

/// How asynchrony ("may this pend?") flows through one port of an operator, toward the pivot of
/// its subgraph. Returned by [`OperatorConstraints::port_pend_fn`].
///
/// Pending-ness originates at operators which are [`OperatorConstraints::is_async`] and flows
/// toward the pivot of the subgraph: forward along the pull side (an upstream pull that pends makes
/// the downstream pull pend) and backward along the push side (a downstream push that pends makes
/// the upstream push pend, as backpressure). The two flags say how an operator transmits that flow
/// through a given port:
///
/// - `propagates`: pending at this port is visible on the operator's pivot side. The port is
///   consumed lazily, as the pivot pulls or pushes. (`map`, `filter`, `union` inputs; `tee`
///   outputs.)
/// - `eager`: the operator consumes this port eagerly, up front, before producing anything, so
///   the operator's own step (an `.await` in the generated code) pends iff this port does.
///   (`fold`, `sort`, `anti_join`'s `neg` side.)
///
/// All four combinations are meaningful: [`Self::PASSTHROUGH`], [`Self::BARRIER`] (an eager
/// operator is a synchrony boundary: whatever came in, its output is synchronous),
/// [`Self::EAGER_PASSTHROUGH`] (`join`: drained at the start of a tick, streamed afterwards), and
/// `{ propagates: false, eager: false }` (the port does not affect asynchrony).
///
/// Only over-approximation is safe: claiming pending where there is none costs an unneeded
/// `.await`, while claiming synchrony where a stage can pend is a type error when the generated
/// code runs the stage synchronously (see `dfir_pipes::RunSync`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PortPend {
    /// Pending at this port is visible on the operator's pivot side.
    pub propagates: bool,
    /// The operator consumes this port eagerly, so its own step pends iff this port does.
    pub eager: bool,
}

impl PortPend {
    /// Consumed lazily and passed through: pending at this port reaches the pivot side. The
    /// default for streaming operators.
    pub const PASSTHROUGH: Self = Self {
        propagates: true,
        eager: false,
    };
    /// Consumed eagerly, up front: the operator's own step pends iff this port does, and nothing
    /// of it reaches the pivot side. Accumulators such as `fold` and `sort`.
    pub const BARRIER: Self = Self {
        propagates: false,
        eager: true,
    };
    /// Consumed eagerly *and* passed through: `join`, which drains its inputs at the start of a
    /// tick and streams them afterwards.
    pub const EAGER_PASSTHROUGH: Self = Self {
        propagates: true,
        eager: true,
    };
}

/// Type alias for [`OperatorConstraints::write_fn`]'s type.
pub type WriteFn = fn(&WriteContextArgs<'_>, &mut Diagnostics) -> Result<OperatorWriteOutput, ()>;

impl Debug for OperatorConstraints {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OperatorConstraints")
            .field("name", &self.name)
            .field("hard_range_inn", &self.hard_range_inn)
            .field("soft_range_inn", &self.soft_range_inn)
            .field("hard_range_out", &self.hard_range_out)
            .field("soft_range_out", &self.soft_range_out)
            .field("num_args", &self.num_args)
            .field("persistence_args", &self.persistence_args)
            .field("type_args", &self.type_args)
            .field("is_external_input", &self.is_external_input)
            .field("ports_inn", &self.ports_inn)
            .field("ports_out", &self.ports_out)
            // .field("input_delaytype_fn", &self.input_delaytype_fn)
            // .field("flow_prop_fn", &self.flow_prop_fn)
            // .field("write_fn", &self.write_fn)
            .finish()
    }
}

/// The code generated and returned by a [`OperatorConstraints::write_fn`].
///
/// This type intentionally does not implement [`Default`]. Constructing it with
/// `..` or `..Default::default()` silently drops newly added fields (this once
/// dropped `write_tick_end` from `lattice_reduce`). List every field explicitly
/// when constructing or destructuring.
pub struct OperatorWriteOutput {
    /// Code which runs once outside any subgraphs to set up external state
    /// (channels, network connections, etc.) to be used by the subgraph.
    pub write_prologue: TokenStream,
    /// Iterator (or pusherator) code inside the subgraphs. The code for each
    /// operator is emitted in order.
    ///
    /// Emitted code should assign to [`WriteContextArgs::ident`] and use
    /// [`WriteContextArgs::inputs`] (pull `Stream`s) or
    /// [`WriteContextArgs::outputs`] (push `Sink`s).
    pub write_iterator: TokenStream,
    /// Code which runs after `Stream`s/`Sink`s have been run. Mainly for flushing IO.
    pub write_iterator_after: TokenStream,
    /// Code which runs at the end of each tick, after all subgraphs have run.
    /// Used for resetting state with `'tick` persistence.
    pub write_tick_end: TokenStream,
}

/// Convenience range: zero or more (any number).
pub const RANGE_ANY: &'static dyn RangeTrait<usize> = &(0..);
/// Convenience range: exactly zero.
pub const RANGE_0: &'static dyn RangeTrait<usize> = &(0..=0);
/// Convenience range: exactly one.
pub const RANGE_1: &'static dyn RangeTrait<usize> = &(1..=1);

/// Helper to write the `write_iterator` portion of [`OperatorConstraints::write_fn`] output for
/// unary identity operators.
///
/// When no explicit type argument is given and
/// [`AsCodeOptions::exclude_type_guards`](super::AsCodeOptions::exclude_type_guards) is set, the
/// identity `check_input`/`check_output` type guard is omitted and the input/output is simply
/// rebound.
pub fn identity_write_iterator_fn(
    &WriteContextArgs {
        root,
        op_span,
        ident,
        inputs,
        outputs,
        is_pull,
        options,
        op_inst:
            OperatorInstance {
                generics: OpInstGenerics { type_args, .. },
                ..
            },
        ..
    }: &WriteContextArgs<'_>,
) -> TokenStream {
    if type_args.is_empty() && options.exclude_type_guards {
        // No user-provided type to pin down, so the guard would be a pure (verbose) no-op.
        let src = if is_pull { &inputs[0] } else { &outputs[0] };
        return quote_spanned! {op_span=>
            let #ident = #src;
        };
    }

    let generic_type = type_args
        .first()
        .map(quote::ToTokens::to_token_stream)
        .unwrap_or_else(|| quote_spanned!(op_span=> _));

    if is_pull {
        let input = &inputs[0];
        quote_spanned! {op_span=>
            let #ident = {
                fn check_input<Pull, Item>(pull: Pull) -> impl for<'ctx> #root::dfir_pipes::pull::Pull<Ctx<'ctx> = Pull::Ctx<'ctx>, Item = Item, Meta = Pull::Meta, CanPend = Pull::CanPend, CanEnd = Pull::CanEnd>
                where
                    Pull: #root::dfir_pipes::pull::Pull<Item = Item>,
                {
                    pull
                }
                check_input::<_, #generic_type>(#input)
            };
        }
    } else {
        let output = &outputs[0];
        quote_spanned! {op_span=>
            let #ident = {
                fn check_output<Psh, Item>(push: Psh) -> impl for<'ctx> #root::dfir_pipes::push::Push<Item, (), Ctx<'ctx> = Psh::Ctx<'ctx>, CanPend = Psh::CanPend>
                where
                    Psh: #root::dfir_pipes::push::Push<Item, ()>,
                {
                    push
                }
                check_output::<_, #generic_type>(#output)
            };
        }
    }
}

/// [`OperatorConstraints::write_fn`] for unary identity operators.
pub const IDENTITY_WRITE_FN: WriteFn = |write_context_args, _| {
    let write_iterator = identity_write_iterator_fn(write_context_args);
    Ok(OperatorWriteOutput {
        write_prologue: Default::default(),
        write_iterator,
        write_iterator_after: Default::default(),
        write_tick_end: Default::default(),
    })
};

/// Helper to write the `write_iterator` portion of [`OperatorConstraints::write_fn`] output for
/// the null operator - an operator that ignores all inputs and produces no output.
pub fn null_write_iterator_fn(
    &WriteContextArgs {
        root,
        op_span,
        ident,
        inputs,
        outputs,
        is_pull,
        op_inst:
            OperatorInstance {
                generics: OpInstGenerics { type_args, .. },
                ..
            },
        ..
    }: &WriteContextArgs<'_>,
) -> TokenStream {
    let default_type = parse_quote_spanned! {op_span=> _};
    let iter_type = type_args.first().unwrap_or(&default_type);

    if is_pull {
        // A `null()` source is an empty pull. A pull-positioned `null()` with an input drains the
        // input (so its side effects still happen) and yields nothing. Neither pends on its own, so
        // the pull's `Ctx`/`CanPend` are `()`/`No` or the input's, respectively.
        //
        // `null()` itself has at most one input; this is also the stand-in codegen for operators
        // whose own codegen failed, which may have more. Those are simply dropped, since the
        // dataflow will not compile anyway.
        match inputs.split_first() {
            None => quote_spanned! {op_span=>
                let #ident = #root::dfir_pipes::pull::empty::<#iter_type>();
            },
            Some((input, rest)) => quote_spanned! {op_span=>
                #( let _ = #rest; )*
                let #ident = #root::dfir_pipes::pull::Pull::filter_map(
                    #input,
                    |_item| ::std::option::Option::<#iter_type>::None,
                );
            },
        }
    } else {
        quote_spanned! {op_span=>
            #[allow(clippy::let_unit_value, clippy::ignored_unit_patterns)]
            let _ = (#(#outputs),*);
            let #ident = #root::dfir_pipes::push::for_each::<_, #iter_type>(::std::mem::drop::<#iter_type>);
        }
    }
}

/// [`OperatorConstraints::write_fn`] for the null operator - an operator that ignores all inputs
/// and produces no output.
pub const NULL_WRITE_FN: WriteFn = |write_context_args, _| {
    let write_iterator = null_write_iterator_fn(write_context_args);
    Ok(OperatorWriteOutput {
        write_prologue: Default::default(),
        write_iterator,
        write_iterator_after: Default::default(),
        write_tick_end: Default::default(),
    })
};

macro_rules! declare_ops {
    ( $( $mod:ident :: $op:ident, )* ) => {
        $( pub(crate) mod $mod; )*
        /// All DFIR operators.
        pub const OPERATORS: &[OperatorConstraints] = &[
            $( $mod :: $op, )*
        ];
    };
}
declare_ops![
    all_iterations::ALL_ITERATIONS,
    anti_join::ANTI_JOIN,
    assert::ASSERT,
    assert_eq::ASSERT_EQ,
    batch::BATCH,
    batch_eager::BATCH_EAGER,
    batch_lazy::BATCH_LAZY,
    chain::CHAIN,
    chain_first_n::CHAIN_FIRST_N,
    _counter::_COUNTER,
    cross_join::CROSS_JOIN,
    cross_join_multiset::CROSS_JOIN_MULTISET,
    cross_singleton::CROSS_SINGLETON,
    demux_enum::DEMUX_ENUM,
    dest_file::DEST_FILE,
    dest_sink::DEST_SINK,
    dest_sink_serde::DEST_SINK_SERDE,
    difference::DIFFERENCE,
    enumerate::ENUMERATE,
    filter::FILTER,
    filter_map::FILTER_MAP,
    flat_map::FLAT_MAP,
    flat_map_stream_blocking::FLAT_MAP_STREAM_BLOCKING,
    flatten::FLATTEN,
    flatten_stream_blocking::FLATTEN_STREAM_BLOCKING,
    fold::FOLD,
    fold_no_replay::FOLD_NO_REPLAY,
    for_each::FOR_EACH,
    identity::IDENTITY,
    initialize::INITIALIZE,
    inspect::INSPECT,
    iter_ref::ITER_REF,
    join::JOIN,
    join_fused::JOIN_FUSED,
    join_fused_lhs::JOIN_FUSED_LHS,
    join_fused_rhs::JOIN_FUSED_RHS,
    join_multiset::JOIN_MULTISET,
    join_multiset_half::JOIN_MULTISET_HALF,
    fold_keyed::FOLD_KEYED,
    reduce_keyed::REDUCE_KEYED,
    lattice_bimorphism::LATTICE_BIMORPHISM,
    _lattice_fold_batch::_LATTICE_FOLD_BATCH,
    lattice_fold::LATTICE_FOLD,
    _lattice_join_fused_join::_LATTICE_JOIN_FUSED_JOIN,
    lattice_reduce::LATTICE_REDUCE,
    map::MAP,
    union::UNION,
    multiset_delta::MULTISET_DELTA,
    defer_signal::DEFER_SIGNAL,
    defer_tick::DEFER_TICK,
    defer_tick_lazy::DEFER_TICK_LAZY,
    null::NULL,
    partition::PARTITION,
    persist::PERSIST,
    resolve_futures::RESOLVE_FUTURES,
    resolve_futures_blocking::RESOLVE_FUTURES_BLOCKING,
    resolve_futures_blocking_ordered::RESOLVE_FUTURES_BLOCKING_ORDERED,
    resolve_futures_ordered::RESOLVE_FUTURES_ORDERED,
    reduce::REDUCE,
    reduce_no_replay::REDUCE_NO_REPLAY,
    scan::SCAN,
    scan_async_blocking::SCAN_ASYNC_BLOCKING,
    snapshot::SNAPSHOT,
    snapshot_keyed::SNAPSHOT_KEYED,
    snapshot_prefix::SNAPSHOT_PREFIX,
    spin::SPIN,
    sort::SORT,
    sort_by_key::SORT_BY_KEY,
    source_file::SOURCE_FILE,
    source_interval::SOURCE_INTERVAL,
    source_iter::SOURCE_ITER,
    source_json::SOURCE_JSON,
    source_stdin::SOURCE_STDIN,
    source_stream::SOURCE_STREAM,
    source_stream_serde::SOURCE_STREAM_SERDE,
    state::STATE,
    state_by::STATE_BY,
    tee::TEE,
    unique::UNIQUE,
    unzip::UNZIP,
    zip::ZIP,
    zip_longest::ZIP_LONGEST,
];

/// Get the operator lookup table, generating it if needed.
pub fn operator_lookup() -> &'static HashMap<&'static str, &'static OperatorConstraints> {
    pub static OPERATOR_LOOKUP: OnceLock<HashMap<&'static str, &'static OperatorConstraints>> =
        OnceLock::new();
    OPERATOR_LOOKUP.get_or_init(|| OPERATORS.iter().map(|op| (op.name, op)).collect())
}
/// Find an operator by [`GraphNode`].
pub fn find_node_op_constraints(node: &GraphNode) -> Option<&'static OperatorConstraints> {
    if let GraphNode::Operator(operator) = node {
        find_op_op_constraints(operator)
    } else {
        None
    }
}
/// Find an operator by an AST [`Operator`].
pub fn find_op_op_constraints(operator: &Operator) -> Option<&'static OperatorConstraints> {
    let name = &*operator.name_string();
    operator_lookup().get(name).copied()
}

/// Context arguments provided to [`OperatorConstraints::write_fn`].
#[derive(Clone)]
pub struct WriteContextArgs<'a> {
    /// `dfir` crate name for `use #root::something`.
    pub root: &'a TokenStream,
    /// `context` ident, the name of the provided
    /// [`dfir_rs::scheduled::Context`](https://hydro.run/rustdoc/dfir_rs/scheduled/context/struct.Context.html).
    pub context: &'a Ident,
    /// `df` ident, the name of the
    /// [`dfir_rs::scheduled::graph::Dfir`](https://hydro.run/rustdoc/dfir_rs/scheduled/graph/struct.Dfir.html)
    /// instance.
    pub df_ident: &'a Ident,
    /// Subgraph ID in which this operator is contained.
    pub subgraph_id: GraphSubgraphId,
    /// Node ID identifying this operator in the flat or partitioned graph meta-datastructure.
    pub node_id: GraphNodeId,
    /// Loop ID in which this operator is contained, or `None` if not in a loop.
    pub loop_id: Option<GraphLoopId>,
    /// The source span of this operator.
    pub op_span: Span,
    /// Tag for this operator appended to the generated identifier.
    pub op_tag: Option<String>,
    /// Identifier for a function to call when doing work outside the stream.
    pub work_fn: &'a Ident,
    /// Identifier for a function to wrap futures when doing work outside the stream.
    pub work_fn_async: &'a Ident,

    /// Ident the `Stream` or `Sink` should be assigned to.
    pub ident: &'a Ident,
    /// If a pull `Stream` (true) or push `Sink` (false) should be used.
    pub is_pull: bool,
    /// Input `Stream` operator idents (or ref idents; used for pull).
    pub inputs: &'a [Ident],
    /// Output `Sink` operator idents (or ref idents; used for push).
    pub outputs: &'a [Ident],

    /// Operator name.
    pub op_name: &'static str,
    /// Operator instance arguments object.
    pub op_inst: &'a OperatorInstance,
    /// Arguments provided by the user into the operator as arguments.
    /// I.e. the `a, b, c` in `-> my_op(a, b, c) -> `.
    ///
    /// These arguments include singleton postprocessing codegen, with
    /// [`std::cell::RefCell::borrow_mut`] code pre-generated.
    pub arguments: &'a Punctuated<Expr, Token![,]>,

    /// The codegen options passed to
    /// [`DfirGraph::as_code_with_options`](super::DfirGraph::as_code_with_options).
    ///
    /// Operators may consult these, e.g. to omit their own type-guard helper functions when
    /// [`AsCodeOptions::exclude_type_guards`] is set.
    pub options: &'a AsCodeOptions,

    /// Whether this operator's own eager step (draining an input up front, e.g. `fold`) may
    /// pend, per [`DfirGraph::op_eager_may_pend`](super::DfirGraph::op_eager_may_pend). When
    /// `false`, the step's pipeline futures are statically synchronous and should be run via
    /// [`Self::run_eager`] rather than `.await`ed.
    pub eager_may_pend: bool,
}
impl WriteContextArgs<'_> {
    /// Emits code running the pipeline future `fut` (e.g. a `Pull::fold` or `Pull::for_each`) to
    /// completion as this operator's eager step, attributed to the operator's work function for
    /// profiling.
    ///
    /// If the step may pend ([`Self::eager_may_pend`]) this `.await`s the future; otherwise it runs
    /// it synchronously via `dfir_pipes::RunSync`, whose bounds make the type checker verify that
    /// the pipeline indeed cannot pend.
    pub fn run_eager(&self, fut: TokenStream) -> TokenStream {
        let root = self.root;
        let op_span = self.op_span;
        if self.eager_may_pend {
            let work_fn_async = self.work_fn_async;
            quote_spanned! {op_span=> #work_fn_async(#fut).await }
        } else {
            let work_fn = self.work_fn;
            quote_spanned! {op_span=> #work_fn(|| #root::dfir_pipes::RunSync::run_sync(#fut)) }
        }
    }

    /// Generate a (almost certainly) unique identifier with the given suffix.
    ///
    /// Includes the subgraph and node IDs in the generated identifier.
    ///
    /// This will always return the same identifier for a given `suffix`.
    pub fn make_ident(&self, suffix: impl AsRef<str>) -> Ident {
        Ident::new(
            &format!(
                "sg_{:?}_node_{:?}_{}",
                self.subgraph_id.data(),
                self.node_id.data(),
                suffix.as_ref(),
            ),
            self.op_span,
        )
    }

    /// Returns the given number of persistence arguments, defaulting to `'tick` when unspecified.
    pub fn persistence_args<const N: usize>(
        &self,
        diagnostics: &mut Diagnostics,
    ) -> [Persistence; N] {
        let len = self.op_inst.generics.persistence_args.len();
        if 0 != len && 1 != len && N != len {
            diagnostics.push(Diagnostic::spanned(
                self.op_span,
                Level::Error,
                format!(
                    "The operator `{}` only accepts 0, 1, or {} persistence arguments",
                    self.op_name, N
                ),
            ));
        }

        let mut out = [Persistence::Tick; N];
        self.op_inst
            .generics
            .persistence_args
            .iter()
            .copied()
            .cycle() // Re-use the first element for both persistences.
            .take(N)
            .enumerate()
            .for_each(|(i, p)| {
                out[i] = p;
            });
        out
    }
}

/// An object-safe version of [`RangeBounds`].
pub trait RangeTrait<T>: Send + Sync + Debug
where
    T: ?Sized,
{
    /// Start (lower) bound.
    fn start_bound(&self) -> Bound<&T>;
    /// End (upper) bound.
    fn end_bound(&self) -> Bound<&T>;
    /// Returns if `item` is contained in this range.
    fn contains(&self, item: &T) -> bool
    where
        T: PartialOrd<T>;

    /// Turn this range into a human-readable string.
    fn human_string(&self) -> String
    where
        T: Display + PartialEq,
    {
        match (self.start_bound(), self.end_bound()) {
            (Bound::Unbounded, Bound::Unbounded) => "any number of".to_owned(),

            (Bound::Included(n), Bound::Included(x)) if n == x => {
                format!("exactly {}", n)
            }
            (Bound::Included(n), Bound::Included(x)) => {
                format!("at least {} and at most {}", n, x)
            }
            (Bound::Included(n), Bound::Excluded(x)) => {
                format!("at least {} and less than {}", n, x)
            }
            (Bound::Included(n), Bound::Unbounded) => format!("at least {}", n),
            (Bound::Excluded(n), Bound::Included(x)) => {
                format!("more than {} and at most {}", n, x)
            }
            (Bound::Excluded(n), Bound::Excluded(x)) => {
                format!("more than {} and less than {}", n, x)
            }
            (Bound::Excluded(n), Bound::Unbounded) => format!("more than {}", n),
            (Bound::Unbounded, Bound::Included(x)) => format!("at most {}", x),
            (Bound::Unbounded, Bound::Excluded(x)) => format!("less than {}", x),
        }
    }
}

impl<R, T> RangeTrait<T> for R
where
    R: RangeBounds<T> + Send + Sync + Debug,
{
    fn start_bound(&self) -> Bound<&T> {
        self.start_bound()
    }

    fn end_bound(&self) -> Bound<&T> {
        self.end_bound()
    }

    fn contains(&self, item: &T) -> bool
    where
        T: PartialOrd<T>,
    {
        self.contains(item)
    }
}

/// Persistence lifetimes: `'none`, `'loop`, `'tick`, or `'static`.
#[derive(Clone, Copy, PartialOrd, Ord, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Persistence {
    /// Persistence for one "tick" (or loop iteration), i.e. no persistance at all
    Tick,
    /// Persistence across the entire program execution.
    Static,
}
impl Persistence {
    /// Returns a lowercase string for the persistence type.
    pub fn to_str_lowercase(self) -> &'static str {
        match self {
            Persistence::Tick => "tick",
            Persistence::Static => "static",
        }
    }
}

/// Helper which creates a error message string literal for when the Tokio runtime is not found.
fn make_missing_runtime_msg(op_name: &str) -> Literal {
    Literal::string(&format!(
        "`{}()` must be used within a Tokio runtime. For example, use `#[dfir_rs::main]` on your main method.",
        op_name
    ))
}

/// Operator categories, for docs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, DocumentedVariants)]
pub enum OperatorCategory {
    /// Maps: Simple one-in-one-out operators.
    Map,
    /// Filters: One-in zero-or-one-out operators.
    Filter,
    /// Flattens: One-in multiple-out operators.
    Flatten,
    /// Folds: Operators which accumulate elements together.
    Fold,
    /// Keyed Folds: Operators which accumulate elements together by key.
    KeyedFold,
    /// Lattice Folds: Folds based on lattice-merge.
    LatticeFold,
    /// Persistent Operators: Persistent (stateful) operators.
    Persistence,
    /// Multi-Input Operators: Operators with multiple inputs.
    MultiIn,
    /// Multi-Output Operators: Operators with multiple outputs.
    MultiOut,
    /// Sources: Operators which produce output elements (and consume no inputs).
    Source,
    /// Sinks: Operators which consume input elements (and produce no outputs).
    Sink,
    /// Control Flow Operators: Operators which affect control flow/scheduling.
    Control,
    /// Compiler Fusion Operators: Operators which are necessary to implement certain optimizations and rewrite rules.
    CompilerFusionOperator,
    /// Windowing Operators: Operators for windowing `loop` inputs.
    Windowing,
    /// Un-Windowing Operators: Operators for collecting `loop` outputs.
    Unwindowing,
}
impl OperatorCategory {
    /// Human-readible heading name, for docs.
    pub fn name(self) -> &'static str {
        self.get_variant_docs().split_once(':').unwrap().0
    }
    /// Human description, for docs.
    pub fn description(self) -> &'static str {
        self.get_variant_docs().split_once(':').unwrap().1
    }
}

/// Operator type for Flo semantics.
#[derive(Clone, Copy, PartialOrd, Ord, PartialEq, Eq, Debug)]
pub enum FloType {
    /// A source operator, which must be at the top level.
    Source,
    /// A windowing operator, for moving data into a loop context.
    Windowing,
    /// A lazy windowing operator — moves data into a loop context but does not trigger the loop.
    /// Data is dropped if the loop does not fire that tick.
    WindowingLazy,
    /// A retaining windowing operator — moves data into a loop context but does not trigger the
    /// loop. Unlike [`FloType::WindowingLazy`], state is retained across ticks and emitted, as
    /// clones, every time the loop fires — it is not consumed. The shape of the retained state
    /// depends on the operator: `snapshot()` keeps a single last-write-wins value,
    /// `snapshot_keyed()` the latest value per key, and `snapshot_prefix()` every element received
    /// so far. Only valid at the entry of a root-level loop (nested loops iterate within a single
    /// tick, so cross-tick retention does not apply).
    WindowingRetain,
    /// An eager windowing operator — moves data into a loop context and always triggers the loop,
    /// even when the windowed input is empty. Only valid at the entry of a root-level loop (it is
    /// disallowed in nested loops, where it would prevent the fixpoint iteration from terminating).
    WindowingEager,
    /// An un-windowing operator, for moving data out of a loop context.
    Unwindowing,
}
