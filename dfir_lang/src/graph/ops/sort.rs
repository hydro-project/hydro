use quote::quote_spanned;

use super::{
    OperatorCategory, OperatorConstraints, OperatorWriteOutput, RANGE_0, RANGE_1,
    WriteContextArgs,
};

/// Takes a stream as input and produces a sorted version of the stream as output.
///
/// ```dfir
/// source_iter(vec![2, 3, 1])
///     -> sort()
///     -> assert_eq([1, 2, 3]);
/// ```
/// Within a tick, only the values received within that tick will be sorted and emitted.
pub const SORT: OperatorConstraints = OperatorConstraints {
    name: "sort",
    categories: &[OperatorCategory::Persistence],
    hard_range_inn: RANGE_1,
    soft_range_inn: RANGE_1,
    hard_range_out: RANGE_1,
    soft_range_out: RANGE_1,
    num_args: 0,
    persistence_args: RANGE_0,
    type_args: RANGE_0,
    is_external_input: false,
    flo_type: None,
    ports_inn: None,
    ports_out: None,
    input_delaytype_fn: |_| None,
    write_fn: |wc @ &WriteContextArgs {
                   root,
                   op_span,
                   ident,
                   inputs,
                   outputs,
                   is_pull,
                   ..
               },
               _| {
        let write_iterator = if is_pull {
            let input = &inputs[0];
            let collect_all = wc.run_eager(wc.any_port_may_pend(), quote_spanned! {op_span=>
                #root::dfir_pipes::pull::Pull::collect::<::std::vec::Vec<_>>(#input)
            });
            quote_spanned! {op_span=>
                let #ident = {
                    let mut tmp = #collect_all;
                    <[_]>::sort_unstable(&mut tmp);
                    #root::dfir_pipes::pull::iter(tmp)
                };
            }
        } else {
            let output = &outputs[0];
            quote_spanned! {op_span=>
                let #ident = #root::dfir_pipes::push::Sort::new(#output);
            }
        };
        Ok(OperatorWriteOutput {
            write_prologue: Default::default(),
            write_iterator,
            write_iterator_after: Default::default(),
            write_tick_end: Default::default(),
            // In pull position, drains its inputs up front, then emits from its own state. In push
            // position, emits into its outputs when finalized.
            may_pend: !wc.is_pull && wc.any_port_may_pend(),
        })
    },
};
