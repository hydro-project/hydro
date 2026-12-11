//! Interfaces to access DFIR runtime metadata from Hydro programs.

use dfir_rs::scheduled::context::Context;
use quote::quote;
use stageleft::runtime_support::{FreeVariableWithContextWithProps, QuoteTokens};

use crate::live_collections::ContextWithLocation;

/// Exposes the DFIR [`Context`] inside quoted code.
pub static RUNTIME_CONTEXT: RuntimeContext<'static> = RuntimeContext { _private: &() };

/// A handle to DFIR [`Context`] which can be used inside quoted code.
///
/// When spliced, it turns into a reference to [`Context`].
///
/// The exposed type is `&Context<()>` (the "no metrics" typestate), since whether the actual
/// runtime context tracks metrics is only decided at deploy time (e.g. by telemetry sidecars).
/// `Context<()>` only exposes the methods available on *every* `Context<M>` (e.g.
/// [`ContextCore::current_tick`](dfir_rs::scheduled::context::ContextCore::current_tick), reached
/// through `Deref`), so quoted code type-checked against it will also compile against the real
/// context regardless of which metrics typestate (or I/O struct) it ends up with.
#[derive(Clone, Copy)]
pub struct RuntimeContext<'a> {
    _private: &'a (),
}

impl<'a, Ctx> FreeVariableWithContextWithProps<Ctx, ()> for RuntimeContext<'a>
where
    Ctx: ContextWithLocation<'a>,
{
    type O = &'a Context<()>;

    fn to_tokens(self, _ctx: &Ctx) -> (QuoteTokens, ()) {
        (
            QuoteTokens {
                prelude: None,
                expr: Some(quote!(&context)),
            },
            (),
        )
    }
}

#[cfg(test)]
mod tests {
    use futures::StreamExt;
    use hydro_deploy::Deployment;
    use stageleft::q;

    use super::RUNTIME_CONTEXT;
    use crate::compile::builder::FlowBuilder;
    use crate::location::Location;

    struct P1 {}

    #[tokio::test]
    async fn runtime_context() {
        let mut deployment = Deployment::new();

        let mut flow = FlowBuilder::new();
        let node = flow.process::<P1>();
        let external = flow.external::<()>();

        let out_port = node
            .source_iter(q!(0..5))
            .map(q!(|v| (v, RUNTIME_CONTEXT.current_tick().0)))
            .send_bincode_external(&external);

        let nodes = flow
            .with_process(&node, deployment.Localhost())
            .with_external(&external, deployment.Localhost())
            .deploy(&mut deployment);

        deployment.deploy().await.unwrap();

        let mut external_out = nodes.connect(out_port).await;

        deployment.start().await.unwrap();

        for i in 0..5 {
            assert_eq!(external_out.next().await.unwrap(), (i, 0));
        }
    }
}
