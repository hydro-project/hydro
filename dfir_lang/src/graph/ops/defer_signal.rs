use quote::quote_spanned;
use syn::parse_quote;

use super::{
    OperatorCategory, OperatorConstraints, OperatorWriteOutput, RANGE_0, RANGE_1,
    WriteContextArgs,
};

/// > 2 input streams, 1 output stream, no arguments.
///
/// Defers streaming input and releases it downstream when a signal is delivered. The order of input is preserved. This allows for buffering data and delivering it at a later, chosen, tick.
///
/// There are two inputs to `defer_signal`, they are `input` and `signal`.
/// `input` is the input data flow. Data that is delivered on this input is collected in order inside of the `defer_signal` operator.
/// When anything is sent to `signal` the collected data is released downstream. The entire `signal` input is consumed each tick, so sending 5 things on `signal` will not release inputs on the next 5 consecutive ticks.
///
/// ```dfir
/// gate = defer_signal();
///
/// source_iter([1, 2, 3]) -> [input]gate;
/// source_iter([()]) -> [signal]gate;
///
/// gate -> assert_eq([1, 2, 3]);
/// ```
pub const DEFER_SIGNAL: OperatorConstraints = OperatorConstraints {
    name: "defer_signal",
    categories: &[OperatorCategory::Persistence],
    persistence_args: RANGE_0,
    type_args: RANGE_0,
    hard_range_inn: &(2..=2),
    soft_range_inn: &(2..=2),
    hard_range_out: RANGE_1,
    soft_range_out: RANGE_1,
    num_args: 0,
    is_external_input: false,
    flo_type: None,
    ports_inn: Some(|| super::PortListSpec::Fixed(parse_quote! { input, signal })),
    ports_out: None,
    input_delaytype_fn: |_| None,
    write_fn: |wc @ &WriteContextArgs {
                   root,
                   ident,
                   op_span,
                   inputs,
                   is_pull,
                   ..
               },
               _| {
        assert!(is_pull);

        let buffer_ident = wc.make_ident("buffer");
        let signal_ident = wc.make_ident("signal");

        // TODO(mingwei): different lifetimes? `'tick`?
        let write_prologue = quote_spanned! {op_span=>
            let mut #buffer_ident = ::std::vec::Vec::new();
        };

        let input = &inputs[0];
        let signal = &inputs[1];

        let run_input = wc.run_eager(wc.inputs_may_pend[0], quote_spanned! {op_span=> fut});
        let run_signal = wc.run_eager(wc.inputs_may_pend[1], quote_spanned! {op_span=> fut});
        let write_iterator = {
            quote_spanned! {op_span=>
                // Eagerly consume input to ensure updated state.
                {
                    let fut = #root::dfir_pipes::pull::Pull::for_each(#input, |item| {
                        ::std::vec::Vec::push(&mut #buffer_ident, item);
                    });
                    let () = #run_input;
                }

                let #signal_ident = {
                    // Short-circuit after first signal message.
                    let fut = #root::dfir_pipes::pull::Pull::next(#signal);
                    #run_signal.is_some()
                };

                let #ident = #root::dfir_pipes::pull::iter(if #signal_ident {
                    #buffer_ident.drain(..)
                } else {
                    #buffer_ident.drain(..0) // Hack for empty.
                });
            }
        };

        Ok(OperatorWriteOutput {
            write_prologue,
            write_iterator,
            write_iterator_after: Default::default(),
            write_tick_end: Default::default(),
            // Drains its inputs up front, then emits from its own state.
            may_pend: false,
        })
    },
};
