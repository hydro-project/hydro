use quote::quote_spanned;

use super::{
    OperatorCategory, OperatorConstraints, OperatorWriteOutput, Persistence, RANGE_0, RANGE_1,
    WriteContextArgs,
};

/// > 1 input stream, 1 output stream
///
/// > Arguments: a closure which itself takes two arguments:
/// > an `&mut Accum` accumulator mutable reference, and an `Item`. The closure should merge the item
/// > into the accumulator.
///
/// Like the `reduce` operator, but does not replay the accumulated value on ticks where there is
/// no new input.
pub const REDUCE_NO_REPLAY: OperatorConstraints = OperatorConstraints {
    name: "reduce_no_replay",
    categories: &[OperatorCategory::Fold],
    hard_range_inn: RANGE_1,
    soft_range_inn: RANGE_1,
    hard_range_out: &(0..=1),
    soft_range_out: &(0..=1),
    num_args: 1,
    persistence_args: &(0..=1),
    type_args: RANGE_0,
    is_external_input: false,
    flo_type: None,
    ports_inn: None,
    ports_out: None,
    input_delaytype_fn: |_| None,
    write_fn: |wc @ &WriteContextArgs {
                   root,
                   context,
                   op_span,
                   work_fn,
                   ident,
                   inputs,
                   outputs,
                   is_pull,
                   arguments,
                   ..
               },
               diagnostics| {
        let [persistence] = wc.persistence_args(diagnostics);

        let singleton_output_ident = wc.make_ident("singleton_output");

        let write_prologue = quote_spanned! {op_span=>
            let mut #singleton_output_ident = ::std::option::Option::None;
        };

        let write_tick_end = match persistence {
            Persistence::Tick => quote_spanned! {op_span=>
                #singleton_output_ident = ::std::option::Option::None;
            },
            _ => Default::default(),
        };

        let func = &arguments[0];
        let accumulator_ident = wc.make_ident("accumulator");
        let item_ident = wc.make_ident("item");

        let foreach_body = quote_spanned! {op_span=>
            #[inline(always)]
            fn call_comb_type<Item>(
                accum: &mut ::std::option::Option<Item>,
                item: Item,
                mut func: impl ::std::ops::FnMut(&mut Item, Item),
            ) {
                match accum {
                    accum @ ::std::option::Option::None => *accum = ::std::option::Option::Some(item),
                    ::std::option::Option::Some(accum) => (func)(accum, item),
                }
            }
            #[allow(clippy::redundant_closure_call)]
            call_comb_type(&mut *#accumulator_ident, #item_ident, #func);
        };

        let assign_accum_ident = quote_spanned! {op_span=>
            #[allow(unused_mut)]
            let mut #accumulator_ident = &mut #singleton_output_ident;
        };

        let run_fut = wc.run_eager(wc.any_port_may_pend(), quote_spanned! {op_span=> __fut});
        let write_iterator = if is_pull {
            let input = &inputs[0];
            quote_spanned! {op_span=>
                #assign_accum_ident

                let mut __was_updated = false;
                // Eagerly consume input to ensure updated state.
                {
                    let __fut = #root::dfir_pipes::pull::Pull::for_each(#input, |#item_ident| {
                        #foreach_body
                        __was_updated = true;
                    });
                    let () = #run_fut;
                }

                let #ident = if __was_updated || #context.current_tick().0 == 0 {
                    #work_fn(
                        || #root::dfir_pipes::pull::iter(
                            #root::util::clone_generic(&*#accumulator_ident)
                        )
                    )
                } else {
                    #work_fn(
                        || #root::dfir_pipes::pull::iter(::std::option::Option::None)
                    )
                };
            }
        } else if outputs.is_empty() {
            // Terminal push: reduce_no_replay is a singleton reference target with no downstream.
            quote_spanned! {op_span=>
                let #ident = #root::dfir_pipes::push::for_each(|#item_ident| {
                    #assign_accum_ident

                    #foreach_body
                });
            }
        } else {
            let output = &outputs[0];
            let was_updated_ident = wc.make_ident("was_updated");
            quote_spanned! {op_span=>
                let #was_updated_ident = ::std::cell::Cell::new(false);
                let #ident = #root::dfir_pipes::push::reduce_ref(
                    &mut #singleton_output_ident,
                    |#accumulator_ident: &mut _, #item_ident| {
                        #was_updated_ident.set(true);
                        #[allow(clippy::redundant_closure_call)]
                        (#func)(#accumulator_ident, #item_ident);
                    },
                    #root::dfir_pipes::push::filter(
                        {
                            let __was_updated = &#was_updated_ident;
                            let __context: &_ = #context;
                            move |_| __was_updated.get() || __context.current_tick().0 == 0
                        },
                        #root::dfir_pipes::push::map(
                            |__val: &mut _| #root::util::clone_generic(&*__val),
                            #output,
                        ),
                    ),
                );
            }
        };

        Ok(OperatorWriteOutput {
            write_prologue,
            write_iterator,
            write_iterator_after: Default::default(),
            write_tick_end,
            // In pull position, drains its inputs up front, then emits from its own state. In push
            // position, emits into its outputs when finalized.
            may_pend: !wc.is_pull && wc.any_port_may_pend(),
        })
    },
};
