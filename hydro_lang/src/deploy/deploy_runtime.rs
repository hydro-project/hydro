#![allow(
    unused,
    reason = "unused in trybuild but the __staged version is needed"
)]

use std::collections::HashMap;
use std::marker::PhantomData;
use std::pin::Pin;

use bytes::{Bytes, BytesMut};
use futures::sink::Buffer;
use futures::{Sink, SinkExt, StreamExt};
use hydro_deploy_integration::{
    ConnectedDemux, ConnectedDirect, ConnectedSink, ConnectedSource, ConnectedTagged, DeployPorts,
};
use serde::{Deserialize, Serialize};
use slotmap::SparseSecondaryMap;
use stageleft::{QuotedWithContext, RuntimeData, q};

use crate::compile::ir::NetworkSink;
use crate::location::cluster::ClusterIds;
use crate::location::dynamic::LocationId;
use crate::location::{LocationKey, MemberId, MembershipEvent};

#[derive(Default, Serialize, Deserialize)]
pub(super) struct HydroMeta {
    pub clusters: SparseSecondaryMap<LocationKey, Vec<u32>>,
    pub cluster_id: Option<u32>,
}

pub(super) fn cluster_members(
    cli: RuntimeData<&DeployPorts<HydroMeta>>,
    of_cluster: LocationKey,
) -> impl QuotedWithContext<'_, &[u32], ()> + Clone {
    q!(cli
        .meta
        .clusters
        .get(of_cluster)
        .map(|v| v.as_slice())
        .unwrap_or(&[])) // we default to empty slice because this is the scenario where the cluster is unused in the graph
}

pub(super) fn cluster_self_id(
    cli: RuntimeData<&DeployPorts<HydroMeta>>,
) -> impl QuotedWithContext<'_, u32, ()> + Clone {
    q!(cli
        .meta
        .cluster_id
        .expect("Tried to read Cluster Self ID on a non-cluster node"))
}

pub fn cluster_membership_stream<'a>(
    location_id: &LocationId,
) -> impl QuotedWithContext<'a, Box<dyn futures::Stream<Item = (u32, MembershipEvent)> + Unpin>, ()>
{
    let cluster_ids = ClusterIds::<u32> {
        key: location_id.key(),
        _phantom: Default::default(),
    };

    q!(Box::new(futures::stream::iter(
        cluster_ids
            .iter()
            .cloned()
            .map(|member_id| (member_id, MembershipEvent::Joined))
    ))
        as Box<
            dyn futures::Stream<Item = (u32, MembershipEvent)> + Unpin,
        >)
}

pub(super) fn deploy_o2o(
    env: RuntimeData<&DeployPorts<HydroMeta>>,
    p1_port: &str,
    p2_port: &str,
) -> (NetworkSink, syn::Expr) {
    (
        NetworkSink::Sink(Box::new(
            q!(env.port(p1_port).connect::<ConnectedDirect>().into_sink()).splice_untyped_ctx(&()),
        )),
        {
            q!(env.port(p2_port).connect::<ConnectedDirect>().into_source()).splice_untyped_ctx(&())
        },
    )
}

pub(super) fn deploy_o2m(
    env: RuntimeData<&DeployPorts<HydroMeta>>,
    p1_port: &str,
    c2_port: &str,
) -> (NetworkSink, syn::Expr) {
    (
        NetworkSink::Sink(Box::new(
            q!(env
                .port(p1_port)
                .connect::<ConnectedDemux<ConnectedDirect>>()
                .into_sink())
            .splice_untyped_ctx(&()),
        )),
        {
            q!(env.port(c2_port).connect::<ConnectedDirect>().into_source()).splice_untyped_ctx(&())
        },
    )
}

pub(super) fn deploy_m2o(
    env: RuntimeData<&DeployPorts<HydroMeta>>,
    c1_port: &str,
    p2_port: &str,
) -> (NetworkSink, syn::Expr) {
    (
        NetworkSink::Sink(Box::new(
            q!(env.port(c1_port).connect::<ConnectedDirect>().into_sink()).splice_untyped_ctx(&()),
        )),
        {
            q!(env
                .port(p2_port)
                .connect::<ConnectedTagged<ConnectedDirect>>()
                .into_source())
            .splice_untyped_ctx(&())
        },
    )
}

pub(super) fn deploy_m2m(
    env: RuntimeData<&DeployPorts<HydroMeta>>,
    c1_port: &str,
    c2_port: &str,
) -> (NetworkSink, syn::Expr) {
    (
        NetworkSink::Sink(Box::new(
            q!(env
                .port(c1_port)
                .connect::<ConnectedDemux<ConnectedDirect>>()
                .into_sink())
            .splice_untyped_ctx(&()),
        )),
        {
            q!(env
                .port(c2_port)
                .connect::<ConnectedTagged<ConnectedDirect>>()
                .into_source())
            .splice_untyped_ctx(&())
        },
    )
}

pub(super) fn deploy_e2o(
    env: RuntimeData<&DeployPorts<HydroMeta>>,
    _e1_port: &str,
    p2_port: &str,
) -> syn::Expr {
    q!(env.port(p2_port).connect::<ConnectedDirect>().into_source()).splice_untyped_ctx(&())
}

pub(super) fn deploy_o2e(
    env: RuntimeData<&DeployPorts<HydroMeta>>,
    p1_port: &str,
    _e2_port: &str,
) -> syn::Expr {
    q!(env.port(p1_port).connect::<ConnectedDirect>().into_sink()).splice_untyped_ctx(&())
}
