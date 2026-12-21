//! Tests for the code generated when the dataflow's `Context` owns an I/O struct: see
//! [`AsCodeOptions::tick_io`].

use proc_macro2::TokenStream;
use quote::quote;

use super::flat_graph_builder::FlatGraphBuilder;
use super::{AsCodeOptions, TickIo, partition_graph};
use crate::diagnostic::Diagnostics;

/// Builds and partitions the given surface syntax, then generates its code with the given
/// options, as a string of tokens.
fn code(code: crate::parse::DfirCode, options: &AsCodeOptions) -> String {
    let flat_graph = FlatGraphBuilder::from_dfir(code)
        .build()
        .expect("should build without errors")
        .flat_graph;
    let graph = partition_graph(flat_graph).expect("should partition without errors");
    graph
        .as_code_with_options(
            &quote! { dfir_rs },
            options,
            TokenStream::new(),
            &mut Diagnostics::new(),
        )
        .expect("should generate code without errors")
        .to_string()
}

fn io_graph() -> crate::parse::DfirCode {
    syn::parse_quote! {
        source_per_tick(in_a.drain(..)) -> map(|x: u32| x + 1) -> for_each(|x| out_b.push(x));
    }
}

fn tick_io_options(path: syn::Path) -> AsCodeOptions {
    AsCodeOptions {
        exclude_type_guards: true,
        tick_io: Some(TickIo {
            path,
            fields: vec![syn::parse_quote!(in_a), syn::parse_quote!(out_b)],
            init: syn::parse_quote!(__io),
        }),
        ..Default::default()
    }
}

/// The position of `needle` (a token string) in `haystack`, panicking if it is missing.
fn position(haystack: &str, needle: &TokenStream) -> usize {
    let needle = needle.to_string();
    haystack
        .find(&needle)
        .unwrap_or_else(|| panic!("expected `{needle}` in generated code:\n{haystack}"))
}

/// The I/O struct is attached to the context at construction, named in the tick closure's
/// parameter type, and split off and destructured first thing in the tick.
#[test]
fn tick_io_split_and_destructure() {
    let code = code(io_graph(), &tick_io_options(syn::parse_quote!(my_mod::Io)));

    let construct = position(
        &code,
        &quote! { let mut df = dfir_rs::scheduled::context::Context::new().with_io(__io); },
    );
    let header = position(
        &code,
        &quote! {
            let __dfir_inline_tick = move |df: &mut dfir_rs::scheduled::context::Context<(), my_mod::Io>|
        },
    );
    let split = position(
        &code,
        &quote! {
            let (df, __dfir_io) = df.__split_io();
            #[allow(clippy::rest_pat_in_fully_bound_structs, reason = "codegen")]
            let my_mod::Io { in_a, out_b, .. } = __dfir_io;
        },
    );
    assert!(
        construct < header,
        "context constructed before the tick closure"
    );
    assert!(header < split, "I/O split first thing in the tick closure");
    let closure = split;

    // The source's argument is evaluated inside the tick, after the destructuring.
    let source = position(
        &code,
        &quote! { ::std::iter::IntoIterator::into_iter(in_a.drain(..)) },
    );
    assert!(
        closure < source,
        "source argument evaluated inside the tick closure"
    );
    let sink = position(&code, &quote! { |x| out_b.push(x) });
    assert!(
        closure < sink,
        "sink argument evaluated inside the tick closure"
    );
}

/// With metrics tracking, the metrics type comes first and the I/O type second.
#[test]
fn tick_io_with_metrics() {
    let options = AsCodeOptions {
        include_metrics_tracking: true,
        ..tick_io_options(syn::parse_quote!(my_mod::Io))
    };
    let code = code(io_graph(), &options);
    position(
        &code,
        &quote! { Context<dfir_rs::scheduled::metrics::DfirMetrics, my_mod::Io> },
    );
    position(&code, &quote! { .with_io(__io); });
}

/// Generic arguments are kept for the parameter type, and stripped for the destructuring
/// pattern (where they would need a turbofish, and are inferred anyway).
#[test]
fn tick_io_generic_path() {
    let code = code(
        io_graph(),
        &tick_io_options(syn::parse_quote!(my_mod::Io<u32>)),
    );
    position(&code, &quote! { Context<(), my_mod::Io<u32> });
    position(
        &code,
        &quote! { let my_mod::Io { in_a, out_b, .. } = __dfir_io; },
    );
}

/// Without `tick_io`, nothing about the I/O struct is emitted.
#[test]
fn no_tick_io() {
    let code = code(
        syn::parse_quote! {
            source_per_tick(0..2) -> for_each(std::mem::drop);
        },
        &AsCodeOptions::default(),
    );
    assert!(!code.contains("__split_io"), "{code}");
    assert!(!code.contains("with_io"), "{code}");
    position(&code, &quote! { Context<()> });
}

/// `source_per_tick`'s argument is evaluated inside the tick closure (every tick), never in the
/// prologue, unlike `source_iter`'s.
#[test]
fn source_per_tick_evaluated_in_tick() {
    let options = AsCodeOptions {
        exclude_type_guards: true,
        ..Default::default()
    };
    let per_tick = code(
        syn::parse_quote! { source_per_tick(make_iter()) -> for_each(std::mem::drop); },
        &options,
    );
    let closure = position(&per_tick, &quote! { let __dfir_inline_tick = });
    let arg = position(&per_tick, &quote! { make_iter() });
    assert!(
        closure < arg,
        "evaluated inside the tick closure:\n{per_tick}"
    );

    let once = code(
        syn::parse_quote! { source_iter(make_iter()) -> for_each(std::mem::drop); },
        &options,
    );
    let closure = position(&once, &quote! { let __dfir_inline_tick = });
    let arg = position(&once, &quote! { make_iter() });
    assert!(arg < closure, "evaluated in the prologue:\n{once}");
}
