use quote::quote_spanned;

use super::{
    OpInstGenerics, OperatorCategory, OperatorConstraints, OperatorInstance, OperatorWriteOutput,
    Persistence, RANGE_1, WriteContextArgs,
};
use crate::diagnostic::{Diagnostic, Level};

/// Stores each item as it passes through, and replays all item every tick.
///
/// ```dfir
/// // Normally `source_iter(...)` only emits once, but `persist::<'static>()` will replay the `"hello"`
/// // on every tick.
/// source_iter(["hello"])
///     -> persist::<'static>()
///     -> assert_eq(["hello"]);
/// ```
///
/// `persist()` can be used to introduce statefulness into stateless pipelines. In the example below, the
/// join only stores data for single tick. The `persist::<'static>()` operator introduces statefulness
/// across ticks. This can be useful for optimization transformations within the dfir
/// compiler. Equivalently, we could specify that the join has `static` persistence (`my_join = join::<'static>()`).
/// ```rustbook
/// let (input_send, input_recv) = dfir_rs::util::unbounded_channel::<(&str, &str)>();
/// let mut flow = dfir_rs::dfir_syntax! {
///     source_iter([("hello", "world")]) -> persist::<'static>() -> [0]my_join;
///     source_stream(input_recv) -> persist::<'static>() -> [1]my_join;
///     my_join = join::<'tick>() -> for_each(|(k, (v1, v2))| println!("({}, ({}, {}))", k, v1, v2));
/// };
/// input_send.send(("hello", "oakland")).unwrap();
/// flow.run_tick();
/// input_send.send(("hello", "san francisco")).unwrap();
/// flow.run_tick();
/// // (hello, (world, oakland))
/// // (hello, (world, oakland))
/// // (hello, (world, san francisco))
/// ```
pub const PERSIST: OperatorConstraints = OperatorConstraints {
    name: "persist",
    categories: &[OperatorCategory::Persistence],
    hard_range_inn: RANGE_1,
    soft_range_inn: RANGE_1,
    hard_range_out: RANGE_1,
    soft_range_out: RANGE_1,
    num_args: 0,
    persistence_args: RANGE_1,
    type_args: &(0..=1),
    is_external_input: false,
    flo_type: None,
    ports_inn: None,
    ports_out: None,
    input_delaytype_fn: |_| None,
    write_fn: |wc @ &WriteContextArgs {
                   root,
                   op_span,
                   ident,
                   is_pull,
                   inputs,
                   outputs,
                   op_name,
                   op_inst:
                       OperatorInstance {
                           generics:
                               OpInstGenerics {
                                   persistence_args,
                                   type_args,
                                   ..
                               },
                           ..
                       },
                   ..
               },
               diagnostics| {
        if [Persistence::Static] != persistence_args[..] {
            diagnostics.push(Diagnostic::spanned(
                op_span,
                Level::Error,
                format!("{} only supports `'static`.", op_name),
            ));
        }
        let generic_type = type_args
            .first()
            .map(quote::ToTokens::to_token_stream)
            .unwrap_or_else(|| quote_spanned!(op_span=> _));

        let persistdata_ident = wc.make_ident("persistdata");
        let vec_ident = wc.make_ident("persistvec");
        let write_prologue = quote_spanned! {op_span=>
            let mut #persistdata_ident = ::std::vec::Vec::<#generic_type>::new();
        };

        let run_fut = wc.run_eager(wc.any_port_may_pend(), quote_spanned! {op_span=> fut});
        let write_iterator = if is_pull {
            let input = &inputs[0];
            quote_spanned! {op_span=>
                let #vec_ident = &mut #persistdata_ident;

                let #ident = {
                    let fut = #root::dfir_pipes::pull::Pull::for_each(#input, |item| {
                        #vec_ident.push(item);
                    });
                    let () = #run_fut;

                    fn make_iter<'ctx, Item>(vec: &'ctx [Item]) -> impl 'ctx + ::std::iter::ExactSizeIterator<Item = Item>
                    where
                        Item: ::std::clone::Clone,
                    {
                        vec.iter().cloned()
                    }
                    #root::dfir_pipes::pull::iter(make_iter(#vec_ident))
                };
            }
        } else {
            let output = &outputs[0];
            quote_spanned! {op_span=>
                let #vec_ident = &mut #persistdata_ident;

                let #ident = {
                    fn constrain_types<'ctx, Psh, Item>(vec: &'ctx mut Vec<Item>, output: Psh, is_new_tick: bool) -> impl 'ctx + for<'c> #root::dfir_pipes::push::Push<Item, (), Ctx<'c> = Psh::Ctx<'c>, CanPend = Psh::CanPend>
                    where
                        Psh: 'ctx + #root::dfir_pipes::push::Push<Item, ()>,
                        Item: ::std::clone::Clone,
                    {
                        #root::dfir_pipes::push::persist_state(vec, is_new_tick, output)
                    }
                    constrain_types(&mut *#vec_ident, #output, true)
                };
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
