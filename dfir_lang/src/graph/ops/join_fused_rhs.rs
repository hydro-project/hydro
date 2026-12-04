use quote::quote_spanned;
use syn::parse_quote;

use super::{
    OperatorCategory, OperatorConstraints, OperatorWriteOutput, PortIndexValue, PortListSpec,
    PortPend, RANGE_0, RANGE_1, WriteContextArgs,
};

/// See `join_fused_lhs`
///
/// This operator is identical to `join_fused_lhs` except that it is the right hand side that is fused instead of the left hand side.
pub const JOIN_FUSED_RHS: OperatorConstraints = OperatorConstraints {
    name: "join_fused_rhs",
    categories: &[OperatorCategory::MultiIn],
    hard_range_inn: &(2..=2),
    soft_range_inn: &(2..=2),
    hard_range_out: RANGE_1,
    soft_range_out: RANGE_1,
    num_args: 1,
    persistence_args: &(0..=2),
    type_args: RANGE_0,
    is_external_input: false,
    flo_type: None,
    ports_inn: Some(|| PortListSpec::Fixed(parse_quote! { 0, 1 })),
    ports_out: None,
    input_delaytype_fn: |_| None,
    is_async: false,
    port_pend_fn: |port, _is_output| {
        // Input `1` is folded up front. Input `0` streams through it under `'tick` persistence
        // but is drained into a vec (and replayed) under `'static`, so it is both eager and
        // passthrough.
        match port {
            PortIndexValue::Int(idx) if idx.value == 1 => PortPend::BARRIER,
            _ => PortPend::EAGER_PASSTHROUGH,
        }
    },
    write_fn: |wc @ &WriteContextArgs {
                   root,
                   op_span,
                   ident,
                   inputs,
                   ..
               },
               diagnostics| {
        let inputs = inputs.iter().cloned().rev().collect::<Vec<_>>();

        let wc = WriteContextArgs {
            inputs: &inputs[..],
            ..wc.clone()
        };

        let OperatorWriteOutput {
            write_prologue,
            write_iterator,
            write_iterator_after,
            write_tick_end,
        } = (super::join_fused_lhs::JOIN_FUSED_LHS.write_fn)(&wc, diagnostics)?;

        let write_iterator = quote_spanned! {op_span=>
            #write_iterator
            let #ident = #root::dfir_pipes::pull::Pull::map(#ident, |(k, (v1, v2))| (k, (v2, v1)));
        };

        Ok(OperatorWriteOutput {
            write_prologue,
            write_iterator,
            write_iterator_after,
            write_tick_end,
        })
    },
};
