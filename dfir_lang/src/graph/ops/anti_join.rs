use quote::quote_spanned;
use syn::parse_quote;

use super::{
    OperatorCategory, OperatorConstraints, OperatorWriteOutput, PortIndexValue, PortListSpec,
    PortPend, RANGE_0, RANGE_1, WriteContextArgs,
};
use crate::graph::ops::Persistence;

// `difference` is implemented in terms of `anti_join` (see `difference.rs`).
/// > 2 input streams the first of type (K, T), the second of type K,
/// > with output type (K, T)
///
/// For a given tick, computes the anti-join of the items in the input
/// streams, returning items in the `pos` input that do not have matching keys
/// in the `neg` input. NOTE this uses multiset semantics only on the positive side,
/// so duplicated positive inputs will appear in the output either 0 times (if matched in `neg`)
/// or as many times as they appear in the input (if not matched in `neg`)
///
/// ```dfir
/// source_iter(vec![("cat", 2), ("cat", 2), ("elephant", 3), ("elephant", 3)]) -> [pos]diff;
/// source_iter(vec!["dog", "cat", "gorilla"]) -> [neg]diff;
/// diff = anti_join() -> assert_eq([("elephant", 3), ("elephant", 3)]);
/// ```
pub const ANTI_JOIN: OperatorConstraints = OperatorConstraints {
    name: "anti_join",
    categories: &[OperatorCategory::MultiIn],
    hard_range_inn: &(2..=2),
    soft_range_inn: &(2..=2),
    hard_range_out: RANGE_1,
    soft_range_out: RANGE_1,
    num_args: 0,
    persistence_args: &(0..=2),
    type_args: RANGE_0,
    is_external_input: false,
    flo_type: None,
    ports_inn: Some(|| PortListSpec::Fixed(parse_quote! { pos, neg })),
    ports_out: None,
    input_delaytype_fn: |_| None,
    is_async: false,
    port_pend_fn: |port, _is_output| {
        // The `neg` side is drained into a set up front. The `pos` side streams through it under
        // `'tick` persistence but is drained into a vec (and replayed) under `'static`, so it is
        // both eager and passthrough.
        match port {
            PortIndexValue::Path(path) if path.path.is_ident("neg") => PortPend::BARRIER,
            _ => PortPend::EAGER_PASSTHROUGH,
        }
    },
    write_fn: |wc @ &WriteContextArgs {
                   root,
                   op_span,
                   ident,
                   is_pull,
                   inputs,
                   ..
               },
               diagnostics| {
        assert!(is_pull);

        let persistences: [_; 2] = wc.persistence_args(diagnostics);

        let pos_ident = wc.make_ident("pos");
        let neg_ident = wc.make_ident("neg");

        let pos_persist = match persistences[0] {
            Persistence::Tick => false,
            Persistence::Static => true,
        };

        let write_prologue_pos = pos_persist.then(|| {
            quote_spanned! {op_span=>
                let mut #pos_ident: ::std::vec::Vec<_> = ::std::vec::Vec::new();
            }
        });
        let write_tick_end_pos = if pos_persist {
            match persistences[0] {
                Persistence::Tick => quote_spanned! {op_span=>
                    #pos_ident.clear();
                },
                Persistence::Static => Default::default(),
            }
        } else {
            Default::default()
        };

        let write_prologue_neg = quote_spanned! {op_span=>
            let mut #neg_ident: #root::rustc_hash::FxHashSet<_> = #root::rustc_hash::FxHashSet::default();
        };
        let write_tick_end_neg = match persistences[1] {
            Persistence::Tick => quote_spanned! {op_span=>
                #neg_ident.clear();
            },
            Persistence::Static => Default::default(),
        };

        let input_neg = &inputs[0]; // N before P
        let input_pos = &inputs[1];

        let run_fut = wc.run_eager(quote_spanned! {op_span=> fut});
        let accum_neg = quote_spanned! {op_span=>
            let fut = #root::dfir_pipes::pull::Pull::for_each(#input_neg, |k| {
                // Negative-side membership only; the "newly inserted" bool is unused.
                let _ = #neg_ident.insert(k);
            });
            let () = #run_fut;
        };

        let write_iterator = if !pos_persist {
            quote_spanned! {op_span=>
                let #ident = {
                    #accum_neg

                    #root::dfir_pipes::pull::Pull::filter(#input_pos, |(k, _v)| {
                        !#neg_ident.contains(k)
                    })
                };
            }
        } else {
            quote_spanned! {op_span =>
                let #ident = {
                    #accum_neg

                    // Accum into pos vec
                    let fut = #root::dfir_pipes::pull::Pull::for_each(#input_pos, |kv| {
                        #pos_ident.push(kv);
                    });
                    let () = #run_fut;

                    // Replay out of pos vec
                    let iter = ::std::iter::Iterator::filter(#pos_ident.iter(), |(k, _v)| {
                        !#neg_ident.contains(k)
                    });
                    let iter = ::std::iter::Iterator::cloned(iter);
                    #root::dfir_pipes::pull::iter(iter)
                };
            }
        };

        Ok(OperatorWriteOutput {
            write_prologue: quote_spanned! {op_span=>
                #write_prologue_pos
                #write_prologue_neg
            },
            write_iterator,
            write_iterator_after: Default::default(),
            write_tick_end: quote_spanned! {op_span=>
                #write_tick_end_pos
                #write_tick_end_neg
            },
        })
    },
};
