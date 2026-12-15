use quote::quote_spanned;

use super::{
    OperatorCategory, OperatorConstraints, OperatorWriteOutput, Persistence, RANGE_0,
    RANGE_1, WriteContextArgs,
};

/// > 1 input stream, 1 output stream
///
/// > Arguments: a closure which itself takes two arguments:
/// > an `&mut Accum` accumulator mutable reference, and an `Item`. The closure should merge the item
/// > into the accumulator.
///
/// Akin to Rust's built-in [`reduce`](https://doc.rust-lang.org/std/iter/trait.Iterator.html#method.reduce)
/// operator, except that it takes the accumulator by `&mut` instead of by value. Reduces every
/// item into an accumulator by applying a closure, returning the final result.
///
/// > Note: The closure has access to the [`context` object](surface_flows.mdx#the-context-object).
///
/// `reduce` can also be provided with one generic lifetime persistence argument, either
/// `'tick` or `'static`, to specify how data persists. With `'tick`, values will only be collected
/// within the same tick. With `'static`, the accumulated value will be remembered across ticks and
/// items are aggregated with items arriving in later ticks. When not explicitly specified
/// persistence defaults to `'tick`.
///
/// ```dfir
/// source_iter([1,2,3,4,5])
///     -> reduce::<'tick>(|accum: &mut _, elem| {
///         *accum *= elem;
///     })
///     -> assert_eq([120]);
/// ```
pub const REDUCE: OperatorConstraints = OperatorConstraints {
    name: "reduce",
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
                   op_span,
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

        // For `'static` the accumulator state lives in the prologue, persisting across ticks.
        // For `'tick` the accumulator is created fresh each tick (within `write_iterator`), so it
        // can be moved (not cloned) into the output.
        let write_prologue = match persistence {
            Persistence::Static => quote_spanned! {op_span=>
                let mut #singleton_output_ident = ::std::option::Option::None;
            },
            Persistence::Tick => Default::default(),
        };
        let make_tick_state = matches!(persistence, Persistence::Tick).then(|| {
            quote_spanned! {op_span=>
                let mut #singleton_output_ident = ::std::option::Option::None;
            }
        });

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

        let write_iterator = if is_pull {
            let input = &inputs[0];
            let reduce_owned = wc.run_eager(wc.any_port_may_pend(), quote_spanned! {op_span=>
                #root::dfir_pipes::pull::Pull::reduce(#input, #func)
            });
            let reduce_ref = wc.run_eager(wc.any_port_may_pend(), quote_spanned! {op_span=>
                #root::dfir_pipes::pull::Pull::reduce_ref(
                    #input,
                    &mut #singleton_output_ident,
                    #func,
                )
            });
            match persistence {
                // `'tick`: owned-mode reduce. The accumulator is created fresh this tick and the
                // output pull emits it by move (not cloned); 1 or 0 items (`Some` or `None`).
                Persistence::Tick => quote_spanned! {op_span=>
                    // Eagerly consumes the input to ensure updated state.
                    let #ident = #reduce_owned;
                },
                // `'static`: borrowed-mode reduce. The accumulator persists in the prologue state,
                // and the output pull emits a clone of its current value; 1 or 0 items (`Some` or
                // `None`).
                Persistence::Static => quote_spanned! {op_span=>
                    let #ident = {
                        // Eagerly consumes the input to ensure updated state.
                        let __accumulated = #reduce_ref;
                        #root::dfir_pipes::pull::Pull::map(
                            __accumulated,
                            |__val: &mut _| #root::util::clone_generic(&*__val),
                        )
                    };
                },
            }
        } else if outputs.is_empty() {
            // Terminal push: reduce is a singleton reference target with no downstream.
            quote_spanned! {op_span=>
                #make_tick_state
                let #ident = #root::dfir_pipes::push::for_each(|#item_ident| {
                    #assign_accum_ident

                    #foreach_body
                });
            }
        } else if Persistence::Tick == persistence {
            // `'tick`: owned-mode reduce. The accumulator is created fresh each tick and moved
            // (not cloned) into the output on finalize.
            let output = &outputs[0];
            quote_spanned! {op_span=>
                let #ident = #root::dfir_pipes::push::reduce(
                    ::std::option::Option::None,
                    #func,
                    #output,
                );
            }
        } else {
            // `'static`: borrowed-mode reduce. The accumulator persists in the prologue state, so
            // emit a clone of its current value on finalize.
            let output = &outputs[0];
            quote_spanned! {op_span=>
                let #ident = #root::dfir_pipes::push::reduce_ref(
                    &mut #singleton_output_ident,
                    #func,
                    #root::dfir_pipes::push::map(
                        |__val: &mut _| #root::util::clone_generic(&*__val),
                        #output,
                    ),
                );
            }
        };

        Ok(OperatorWriteOutput {
            write_prologue,
            write_iterator,
            write_iterator_after: Default::default(),
            write_tick_end: Default::default(),
            // In pull position, drains its inputs up front, then emits from its own state. In push
            // position, emits into its outputs when finalized.
            may_pend: !wc.is_pull && wc.any_port_may_pend(),
        })
    },
};
