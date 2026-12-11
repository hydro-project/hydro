use quote::quote_spanned;

use super::{
    FloType, OperatorCategory, OperatorConstraints, OperatorWriteOutput, RANGE_0, RANGE_1,
    WriteContextArgs,
};

/// > 0 input streams, 1 output stream
///
/// > Arguments: An iterable Rust expression, evaluated on every tick.
///
/// Like [`source_iter`](#source_iter), but the argument is evaluated anew at the start of **every**
/// tick (inside the tick), rather than once when the dataflow is built. Each tick, the elements of
/// that tick's iterator are delivered downstream one by one, and the iterator is then dropped.
///
/// Because the argument is evaluated inside the tick, it may borrow state that only lives for the
/// duration of the tick, such as the `context` or a field of the I/O struct owned by the dataflow's
/// `Context` (e.g. `source_per_tick(in_foo.drain(..))`, which drains a buffer the host filled
/// between ticks). Note that this operator does not register a waker: new data does not schedule a
/// tick by itself, so whoever supplies the data must also run the dataflow.
///
/// ```dfir
///     // Emits the current tick number, once per tick.
///     source_per_tick([context.current_tick()])
///         -> for_each(|tick| println!("{:?}", tick));
/// ```
pub const SOURCE_PER_TICK: OperatorConstraints = OperatorConstraints {
    name: "source_per_tick",
    categories: &[OperatorCategory::Source],
    hard_range_inn: RANGE_0,
    soft_range_inn: RANGE_0,
    hard_range_out: RANGE_1,
    soft_range_out: RANGE_1,
    num_args: 1,
    persistence_args: RANGE_0,
    type_args: RANGE_0,
    // Like `source_iter`: there is no waker, so nothing external wakes the dataflow.
    is_external_input: false,
    flo_type: Some(FloType::Source),
    ports_inn: None,
    ports_out: None,
    input_delaytype_fn: |_| None,
    write_fn: |wc @ &WriteContextArgs {
                   root,
                   op_span,
                   ident,
                   arguments,
                   ..
               },
               _| {
        let iter = &arguments[0];
        let iter_ident = wc.make_ident("iter");
        // Evaluated in the tick body (not the prologue), so the expression is re-evaluated every
        // tick and may borrow tick-local state.
        let iter_init = if wc.options.exclude_type_guards {
            quote_spanned! {op_span=>
                let mut #iter_ident = ::std::iter::IntoIterator::into_iter(#iter);
            }
        } else {
            quote_spanned! {op_span=>
                let mut #iter_ident = {
                    #[inline(always)]
                    fn check_iter<IntoIter, Item>(into_iter: IntoIter) -> impl ::std::iter::Iterator<Item = Item>
                    where
                        IntoIter: ::std::iter::IntoIterator<Item = Item>,
                    {
                        ::std::iter::IntoIterator::into_iter(into_iter)
                    }
                    check_iter(#iter)
                };
            }
        };
        let write_iterator = quote_spanned! {op_span=>
            #iter_init
            let #ident = #root::dfir_pipes::pull::iter(&mut #iter_ident);
        };

        // Ensure this tick's contents are always fully drained.
        let write_iterator_after = quote_spanned! {op_span=>
            ::std::iter::Iterator::for_each(&mut #iter_ident, ::std::mem::drop);
        };

        Ok(OperatorWriteOutput {
            write_prologue: Default::default(),
            write_iterator,
            write_iterator_after,
            write_tick_end: Default::default(),
            // `pull::iter` is typed `Ctx = ()`, `CanPend = No`.
            may_pend: false,
        })
    },
};
