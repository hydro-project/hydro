//! "Embedded" deployment backend for Hydro.
//!
//! Instead of compiling each location into a standalone binary, this backend generates
//! a Rust source file containing one function per location. Each function returns a
//! `dfir_rs::scheduled::context::Dfir` that can be manually driven by the caller.
//!
//! This is useful when you want full control over where and how the projected DFIR
//! code runs (e.g. embedding it into an existing application).
//!
//! # I/O
//!
//! Every stream crossing a location's boundary is a field of one generated struct, the
//! location's `EmbeddedIo`, which the generated function takes and the returned `Dfir` owns (in
//! its `Context`). Each field is a `Vec` wrapped in the type that records the host's agreement to
//! its guarantees (see [`embedded_runtime`](crate::compile::embedded_runtime)):
//!
//! - `in_<name>`: a stream input ([`EmbeddedInputChannel`](crate::compile::embedded_runtime::EmbeddedInputChannel)).
//! - `out_<name>`: an output ([`EmbeddedOutputChannel`](crate::compile::embedded_runtime::EmbeddedOutputChannel)).
//! - `net_in_<name>` / `net_out_<name>`: the receiving / sending end of a network channel
//!   ([`EmbeddedNetworkInputChannel`](crate::compile::embedded_runtime::EmbeddedNetworkInputChannel) /
//!   [`EmbeddedNetworkOutputChannel`](crate::compile::embedded_runtime::EmbeddedNetworkOutputChannel)).
//! - `membership_<cluster>`: the membership events of a cluster
//!   ([`EmbeddedInputChannel`](crate::compile::embedded_runtime::EmbeddedInputChannel)).
//!
//! On every tick the dataflow drains the `in_*`, `net_in_*` and `membership_*` fields and appends
//! to the `out_*` and `net_out_*` fields. Between ticks the host fills and drains them through
//! `Dfir::io_mut`. Filling a field does not schedule a tick; the host runs ticks itself (e.g.
//! with `Dfir::run_tick_sync` or `Dfir::run_available_sync`).
//!
//! Singleton inputs are plain values, passed once (in an `EmbeddedSingletons` struct) when the
//! dataflow is built.
//!
//! # Networking
//!
//! Process and cluster networking (o2o, o2m, m2o, m2m) is supported. Network channels must be
//! named via `.name()` on the networking config; the name names the channel's fields.
//!
//! Each location's module also has a marker type per channel end (`outgoing::*` and
//! `incoming::*`) implementing
//! [`EmbeddedNetworkChannel`](crate::compile::embedded_runtime::EmbeddedNetworkChannel), which
//! describes the field's channel end: the guarantees of the stream there (the stream sent, or the
//! one delivered) and the channel's network config, which the host agrees to.
//!
//! The exact field types depend on the channel's serialization:
//! - With [`bincode`](crate::networking::Bincode) serialization, Hydro serializes to bytes, so both
//!   ends are `Vec<Bytes>`, and the host can move a channel's messages from one end to the other
//!   directly (e.g. with `std::mem::swap`).
//! - With [`embedded`](crate::networking::Embedded) serialization, the raw element type `T` flows
//!   across the channel, so both ends are `Vec<T>`.
//!
//! Channels addressed to cluster members (demux, cluster sends) also carry the member's ID, as
//! `(Id, payload)` items: the destination at the sending end and the sender at the receiving
//! end. Its type is the `Id` the cluster was created with, which the host chooses.
//!
//! The caller is responsible for moving messages between the ends of each channel (e.g. via
//! in-memory buffers, sockets, etc.). External ports are not supported.

use std::future::Future;
use std::io::Error;
use std::pin::Pin;

use bytes::{Bytes, BytesMut};
use dfir_lang::diagnostic::Diagnostics;
use dfir_lang::graph::{AsCodeOptions, DfirGraph};
use futures::{Sink, Stream};
use proc_macro2::Span;
use quote::quote;
use serde::Serialize;
use serde::de::DeserializeOwned;
use slotmap::SparseSecondaryMap;

use super::deploy_provider::{ClusterSpec, Deploy, ExternalSpec, Node, ProcessSpec, RegisterPort};
use crate::compile::builder::ExternalPortId;
use crate::compile::ir::NetworkSink;
use crate::location::dynamic::LocationId;
use crate::location::{LocationKey, NetworkHint};

/// Marker type for the embedded deployment backend.
///
/// All networking methods panic — this backend only supports pure local computation.
pub enum EmbeddedDeploy {}

/// A trivial node type for embedded deployment. Stores a user-provided function name.
#[derive(Clone)]
pub struct EmbeddedNode {
    /// The function name to use in the generated code for this location.
    pub fn_name: String,
    /// The location key for this node, used to register network ports.
    pub location_key: LocationKey,
}

impl Node for EmbeddedNode {
    type Port = ();
    type Meta = ();
    type InstantiateEnv = EmbeddedInstantiateEnv;

    fn next_port(&self) -> Self::Port {}

    fn update_meta(&self, _meta: &Self::Meta) {}

    fn instantiate(
        &self,
        _env: &mut Self::InstantiateEnv,
        _meta: &mut Self::Meta,
        _graph: DfirGraph,
        _extra_stmts: &[syn::Stmt],
        _sidecars: &[syn::Expr],
        _as_code_options: &AsCodeOptions,
    ) {
        // No-op: embedded mode doesn't instantiate nodes at deploy time.
    }
}

impl<'a> RegisterPort<'a, EmbeddedDeploy> for EmbeddedNode {
    fn register(&self, _external_port_id: ExternalPortId, _port: Self::Port) {
        panic!("EmbeddedDeploy does not support external ports");
    }

    #[expect(clippy::manual_async_fn, reason = "false positive, involves lifetimes")]
    fn as_bytes_bidi(
        &self,
        _external_port_id: ExternalPortId,
    ) -> impl Future<
        Output = super::deploy_provider::DynSourceSink<Result<BytesMut, Error>, Bytes, Error>,
    > + 'a {
        async { panic!("EmbeddedDeploy does not support external ports") }
    }

    #[expect(clippy::manual_async_fn, reason = "false positive, involves lifetimes")]
    fn as_bincode_bidi<InT, OutT>(
        &self,
        _external_port_id: ExternalPortId,
    ) -> impl Future<Output = super::deploy_provider::DynSourceSink<OutT, InT, Error>> + 'a
    where
        InT: Serialize + 'static,
        OutT: DeserializeOwned + 'static,
    {
        async { panic!("EmbeddedDeploy does not support external ports") }
    }

    #[expect(clippy::manual_async_fn, reason = "false positive, involves lifetimes")]
    fn as_bincode_sink<T>(
        &self,
        _external_port_id: ExternalPortId,
    ) -> impl Future<Output = Pin<Box<dyn Sink<T, Error = Error>>>> + 'a
    where
        T: Serialize + 'static,
    {
        async { panic!("EmbeddedDeploy does not support external ports") }
    }

    #[expect(clippy::manual_async_fn, reason = "false positive, involves lifetimes")]
    fn as_bincode_source<T>(
        &self,
        _external_port_id: ExternalPortId,
    ) -> impl Future<Output = Pin<Box<dyn Stream<Item = T>>>> + 'a
    where
        T: DeserializeOwned + 'static,
    {
        async { panic!("EmbeddedDeploy does not support external ports") }
    }
}

impl<S: Into<String>> ProcessSpec<'_, EmbeddedDeploy> for S {
    fn build(self, location_key: LocationKey, _name_hint: &str) -> EmbeddedNode {
        EmbeddedNode {
            fn_name: self.into(),
            location_key,
        }
    }
}

impl<S: Into<String>> ClusterSpec<'_, EmbeddedDeploy> for S {
    fn build(self, location_key: LocationKey, _name_hint: &str) -> EmbeddedNode {
        EmbeddedNode {
            fn_name: self.into(),
            location_key,
        }
    }
}

impl<S: Into<String>> ExternalSpec<'_, EmbeddedDeploy> for S {
    fn build(self, location_key: LocationKey, _name_hint: &str) -> EmbeddedNode {
        EmbeddedNode {
            fn_name: self.into(),
            location_key,
        }
    }
}

/// One end of a named network channel at a location.
#[derive(Clone)]
struct EmbeddedNetworkPort {
    name: String,
    /// Whether each element is paired with a member ID of the peer cluster.
    /// The ID is the destination when sending and the sender when receiving.
    is_tagged: bool,
    /// The raw payload type of an unserialized `EMBEDDED` channel; `None` for bincode.
    external_type: Option<syn::Type>,
    /// The location at the other end.
    peer: LocationKey,
    /// The channel config's transport and serialization types, and the config written out.
    transport: syn::Type,
    serialization: syn::Type,
    config: String,
}

impl EmbeddedNetworkPort {
    fn new(
        name: &str,
        is_tagged: bool,
        external_type: Option<&syn::Type>,
        peer: LocationKey,
        networking_info: &crate::networking::NetworkingInfo,
    ) -> Self {
        let (transport, serialization, config) =
            channel_config_types(networking_info, external_type.is_some());
        EmbeddedNetworkPort {
            name: name.to_owned(),
            is_tagged,
            external_type: external_type.cloned(),
            peer,
            transport,
            serialization,
            config,
        }
    }
}

/// The `Tr` and `S` types of the network config that `networking_info` describes, as the host's
/// `ChannelConfiguration` names them, and that config written out.
fn channel_config_types(
    networking_info: &crate::networking::NetworkingInfo,
    external: bool,
) -> (syn::Type, syn::Type, String) {
    use crate::compile::ir::{StreamOrder, StreamRetry};
    use crate::networking::{EmbeddedFault, NetworkingInfo, TcpFault, UdpFault};
    let root = crate::staging_util::get_this_crate();
    let fault = |name: &str| -> syn::Type {
        let ident = syn::Ident::new(name, Span::call_site());
        syn::parse_quote!(#root::networking::#ident)
    };
    let transport: syn::Type = match networking_info {
        NetworkingInfo::Tcp { fault: f } => {
            let f = fault(match f {
                TcpFault::FailStop => "FailStop",
                TcpFault::Lossy => "Lossy",
                TcpFault::LossyDelayedForever => "LossyDelayedForever",
            });
            syn::parse_quote!(#root::networking::Tcp<#f>)
        }
        NetworkingInfo::Udp { fault: f } => {
            let f = fault(match f {
                UdpFault::Lossy => "Lossy",
                UdpFault::LossyDelayedForever => "LossyDelayedForever",
            });
            syn::parse_quote!(#root::networking::Udp<#f>)
        }
        NetworkingInfo::Embedded {
            retries,
            ordering,
            fault: f,
        } => {
            let retries: syn::Type = match retries {
                StreamRetry::ExactlyOnce => {
                    syn::parse_quote!(#root::live_collections::stream::ExactlyOnce)
                }
                StreamRetry::AtLeastOnce => {
                    syn::parse_quote!(#root::live_collections::stream::AtLeastOnce)
                }
            };
            let ordering: syn::Type = match ordering {
                StreamOrder::TotalOrder => {
                    syn::parse_quote!(#root::live_collections::stream::TotalOrder)
                }
                StreamOrder::NoOrder => syn::parse_quote!(#root::live_collections::stream::NoOrder),
            };
            let f = fault(match f {
                EmbeddedFault::FailStop => "FailStop",
                EmbeddedFault::Lossy => "Lossy",
                EmbeddedFault::LossyDelayedForever => "LossyDelayedForever",
            });
            syn::parse_quote!(#root::networking::EmbeddedTransport<#retries, #ordering, #f>)
        }
    };
    let serialization: syn::Type = if external {
        syn::parse_quote!(#root::networking::Embedded)
    } else {
        syn::parse_quote!(#root::networking::Bincode)
    };
    (
        transport,
        serialization,
        config_doc(networking_info, external),
    )
}

/// The network config that `networking_info` describes, written out for the docs.
fn config_doc(networking_info: &crate::networking::NetworkingInfo, external: bool) -> String {
    use crate::compile::ir::{StreamOrder, StreamRetry};
    use crate::networking::{EmbeddedFault, NetworkingInfo, TcpFault, UdpFault};
    let serialization = if external { "" } else { ".bincode()" };
    match networking_info {
        NetworkingInfo::Tcp { fault } => {
            let fault = match fault {
                TcpFault::FailStop => ".fail_stop()",
                TcpFault::Lossy => ".lossy(nondet)",
                TcpFault::LossyDelayedForever => ".lossy_delayed_forever()",
            };
            format!("TCP{fault}{serialization}")
        }
        NetworkingInfo::Udp { fault } => {
            let fault = match fault {
                UdpFault::Lossy => ".lossy(nondet)",
                UdpFault::LossyDelayedForever => ".lossy_delayed_forever()",
            };
            format!("UDP{fault}{serialization}")
        }
        NetworkingInfo::Embedded {
            retries,
            ordering,
            fault,
        } => {
            // `EMBEDDED` with a `never_*` or `may_*` declaration for each anomaly.
            let reorder = match ordering {
                StreamOrder::TotalOrder => ".never_reorders()",
                StreamOrder::NoOrder => ".may_reorder()",
            };
            let duplicate = match retries {
                StreamRetry::ExactlyOnce => ".never_duplicates()",
                StreamRetry::AtLeastOnce => ".may_duplicate()",
            };
            let loss = match fault {
                EmbeddedFault::FailStop => ".never_drops()",
                EmbeddedFault::Lossy => ".may_drop(nondet)",
                EmbeddedFault::LossyDelayedForever => ".may_delay_forever()",
            };
            format!("EMBEDDED{reorder}{duplicate}{loss}")
        }
    }
}

/// A stream input or output, by its field name and element type.
#[derive(Clone)]
struct EmbeddedStreamPort {
    ident: syn::Ident,
    element_type: syn::Type,
}

/// Collected embedded input/output registrations, keyed by location.
///
/// During `compile_network`, each `HydroSource::Embedded` and `HydroRoot::EmbeddedOutput`
/// IR node registers its ident, element type, and location key here.
/// `generate_embedded` then uses this to add the appropriate parameters
/// to each generated function.
#[derive(Default)]
pub struct EmbeddedInstantiateEnv {
    inputs: SparseSecondaryMap<LocationKey, Vec<EmbeddedStreamPort>>,
    singleton_inputs: SparseSecondaryMap<LocationKey, Vec<(syn::Ident, syn::Type)>>,
    outputs: SparseSecondaryMap<LocationKey, Vec<EmbeddedStreamPort>>,
    /// Sending ends of network channels.
    network_outputs: SparseSecondaryMap<LocationKey, Vec<EmbeddedNetworkPort>>,
    /// Receiving ends of network channels.
    network_inputs: SparseSecondaryMap<LocationKey, Vec<EmbeddedNetworkPort>>,
    /// The clusters whose membership each location needs.
    membership_streams: SparseSecondaryMap<LocationKey, Vec<LocationKey>>,
    boundary: BoundaryGuarantees,
    /// The generated function name of each location, which names its fields in the I/O structs
    /// of the locations it is connected to (e.g. `membership_<cluster>`).
    fn_names: SparseSecondaryMap<LocationKey, String>,
}

impl EmbeddedInstantiateEnv {
    /// Registers both ends of the network channel `name`, from the `(location, is_tagged)` at
    /// `from` to the one at `to`, and returns how the generated DFIR reaches them: the sender
    /// pushes onto its `net_out_<name>` field and the receiver drains its `net_in_<name>` field
    /// every tick.
    ///
    /// With bincode serialization both fields hold `Bytes`, so the host can move a channel's
    /// messages from one end to the other directly (e.g. with `std::mem::swap`). The bincode
    /// deserializer expects each received item to be a transport `Result`, which an in-memory
    /// field never fails, so the drained items are wrapped in an infallible `Ok`.
    fn register_channel(
        &mut self,
        name: &str,
        (from, from_tagged): (LocationKey, bool),
        (to, to_tagged): (LocationKey, bool),
        networking_info: &crate::networking::NetworkingInfo,
        external_types: Option<(&syn::Type, &syn::Type)>,
    ) -> (NetworkSink, syn::Expr) {
        self.network_outputs
            .entry(from)
            .unwrap()
            .or_default()
            .push(EmbeddedNetworkPort::new(
                name,
                from_tagged,
                external_types.map(|(i, _)| i),
                to,
                networking_info,
            ));
        self.network_inputs
            .entry(to)
            .unwrap()
            .or_default()
            .push(EmbeddedNetworkPort::new(
                name,
                to_tagged,
                external_types.map(|(_, o)| o),
                from,
                networking_info,
            ));

        let out_field = network_out_field(name);
        let in_field = network_in_field(name);
        let source = if external_types.is_some() {
            syn::parse_quote!(#in_field.drain(..))
        } else {
            syn::parse_quote!(#in_field.drain(..).map(::std::result::Result::<_, ::std::convert::Infallible>::Ok))
        };
        (
            NetworkSink::ForEach(Box::new(syn::parse_quote!(|item| #out_field.push(item)))),
            source,
        )
    }
}

/// The field of a location's I/O struct for its stream input `name`.
pub(crate) fn input_field(name: &syn::Ident) -> syn::Ident {
    quote::format_ident!("in_{}", name)
}

/// The field of a location's I/O struct for its output `name`.
pub(crate) fn output_field(name: &syn::Ident) -> syn::Ident {
    quote::format_ident!("out_{}", name)
}

/// The field of a location's I/O struct for the receiving end of its network channel `name`.
fn network_in_field(name: &str) -> syn::Ident {
    quote::format_ident!("net_in_{}", name)
}

/// The field of a location's I/O struct for the sending end of its network channel `name`.
fn network_out_field(name: &str) -> syn::Ident {
    quote::format_ident!("net_out_{}", name)
}

/// The field of a location's I/O struct for the membership events of the cluster whose
/// generated function is `cluster_fn_name`.
fn membership_field(cluster_fn_name: &str) -> syn::Ident {
    quote::format_ident!("membership_{}", cluster_fn_name)
}

/// The ordering and retries of a stream crossing the boundary.
#[derive(Clone, Debug)]
struct EmbeddedStreamGuarantees {
    order: crate::compile::ir::StreamOrder,
    retry: crate::compile::ir::StreamRetry,
}

impl EmbeddedStreamGuarantees {
    fn of(metadata: &crate::compile::ir::HydroIrMetadata, what: &str) -> Self {
        use crate::compile::ir::CollectionKind;
        match &metadata.collection_kind {
            CollectionKind::Stream { order, retry, .. }
            | CollectionKind::KeyedStream {
                value_order: order,
                value_retry: retry,
                ..
            } => EmbeddedStreamGuarantees {
                order: order.clone(),
                retry: retry.clone(),
            },
            kind => panic!("{what} must be a stream or keyed stream, not {kind:?}"),
        }
    }
}

/// The guarantees of the stream sent on a network channel and of the stream it delivers.
#[derive(Clone, Debug)]
struct EmbeddedNetworkGuarantees {
    sent: EmbeddedStreamGuarantees,
    received: EmbeddedStreamGuarantees,
}

/// The guarantees of every stream crossing the boundary, read from the IR before compiling: only
/// the embedded backend needs them, so they do not go through [`Deploy`].
#[derive(Default)]
struct BoundaryGuarantees {
    inputs: std::collections::HashMap<(LocationKey, String), EmbeddedStreamGuarantees>,
    outputs: std::collections::HashMap<(LocationKey, String), EmbeddedStreamGuarantees>,
    networks: std::collections::HashMap<String, EmbeddedNetworkGuarantees>,
}

impl BoundaryGuarantees {
    fn collect(ir: &mut [crate::compile::ir::HydroRoot]) -> Self {
        use crate::compile::ir::{HydroNode, HydroRoot, HydroSource};
        let location_key = |id: &LocationId, what: &str| match id.root() {
            LocationId::Process(key) | LocationId::Cluster(key) => *key,
            _ => panic!("{what} must be on a process or cluster"),
        };
        let mut boundary = BoundaryGuarantees::default();
        let cell = std::cell::RefCell::new(&mut boundary);
        crate::compile::ir::transform_bottom_up(
            ir,
            &mut |root| {
                if let HydroRoot::EmbeddedOutput { ident, input, .. } = root {
                    let what = "an embedded output";
                    cell.borrow_mut().outputs.insert(
                        (
                            location_key(&input.metadata().location_id, what),
                            ident.to_string(),
                        ),
                        EmbeddedStreamGuarantees::of(input.metadata(), what),
                    );
                }
            },
            &mut |node| match node {
                HydroNode::Source {
                    source: HydroSource::Embedded(ident),
                    metadata,
                } => {
                    let what = "an embedded input";
                    cell.borrow_mut().inputs.insert(
                        (location_key(&metadata.location_id, what), ident.to_string()),
                        EmbeddedStreamGuarantees::of(metadata, what),
                    );
                }
                HydroNode::Network {
                    name: Some(name),
                    input,
                    metadata,
                    ..
                } => {
                    let what = "a network channel's stream";
                    cell.borrow_mut().networks.insert(
                        name.clone(),
                        EmbeddedNetworkGuarantees {
                            sent: EmbeddedStreamGuarantees::of(input.metadata(), what),
                            received: EmbeddedStreamGuarantees::of(metadata, what),
                        },
                    );
                }
                _ => {}
            },
            false,
        );
        boundary
    }

    fn input(&self, location_key: LocationKey, ident: &syn::Ident) -> EmbeddedStreamGuarantees {
        self.inputs[&(location_key, ident.to_string())].clone()
    }

    fn output(&self, location_key: LocationKey, ident: &syn::Ident) -> EmbeddedStreamGuarantees {
        self.outputs[&(location_key, ident.to_string())].clone()
    }

    fn network(&self, name: &str) -> EmbeddedNetworkGuarantees {
        self.networks[name].clone()
    }
}

/// The host of an embedded program identifies each cluster's members with whatever type it
/// chooses.
impl<Id> super::deploy_provider::SupportsMemberId<Id> for EmbeddedDeploy {}

impl<'a> Deploy<'a> for EmbeddedDeploy {
    type Meta = ();
    type InstantiateEnv = EmbeddedInstantiateEnv;

    type Process = EmbeddedNode;
    type Cluster = EmbeddedNode;
    type External = EmbeddedNode;

    const SUPPORTS_EXTERNAL_SERIALIZATION: bool = true;

    /// Both ends of every embedded channel are fields of the dataflow's I/O struct (see
    /// [`DeployFlow::generate_embedded`](super::deploy::DeployFlow::generate_embedded)), read and
    /// written inside the tick closure, so sources are per-tick expressions.
    const PER_TICK_SOURCES: bool = true;

    fn o2o_sink_source(
        env: &mut Self::InstantiateEnv,
        p1: &Self::Process,
        _p1_port: &(),
        p2: &Self::Process,
        _p2_port: &(),
        name: Option<&str>,
        networking_info: &crate::networking::NetworkingInfo,
        external_types: Option<(&syn::Type, &syn::Type)>,
    ) -> (NetworkSink, syn::Expr) {
        let name = name.expect(
            "EmbeddedDeploy o2o networking requires a channel name. Use `TCP.name(\"my_channel\")` to provide one.",
        );
        env.register_channel(
            name,
            (p1.location_key, false),
            (p2.location_key, false),
            networking_info,
            external_types,
        )
    }

    fn o2o_connect(
        _p1: &Self::Process,
        _p1_port: &(),
        _p2: &Self::Process,
        _p2_port: &(),
    ) -> Box<dyn FnOnce()> {
        Box::new(|| {})
    }

    fn o2m_sink_source(
        env: &mut Self::InstantiateEnv,
        p1: &Self::Process,
        _p1_port: &(),
        c2: &Self::Cluster,
        _c2_port: &(),
        name: Option<&str>,
        networking_info: &crate::networking::NetworkingInfo,
        external_types: Option<(&syn::Type, &syn::Type)>,
    ) -> (NetworkSink, syn::Expr) {
        let name = name.expect("EmbeddedDeploy o2m networking requires a channel name.");
        env.register_channel(
            name,
            (p1.location_key, true),
            (c2.location_key, false),
            networking_info,
            external_types,
        )
    }

    fn o2m_connect(
        _p1: &Self::Process,
        _p1_port: &(),
        _c2: &Self::Cluster,
        _c2_port: &(),
    ) -> Box<dyn FnOnce()> {
        Box::new(|| {})
    }

    fn m2o_sink_source(
        env: &mut Self::InstantiateEnv,
        c1: &Self::Cluster,
        _c1_port: &(),
        p2: &Self::Process,
        _p2_port: &(),
        name: Option<&str>,
        networking_info: &crate::networking::NetworkingInfo,
        external_types: Option<(&syn::Type, &syn::Type)>,
    ) -> (NetworkSink, syn::Expr) {
        let name = name.expect("EmbeddedDeploy m2o networking requires a channel name.");
        env.register_channel(
            name,
            (c1.location_key, false),
            (p2.location_key, true),
            networking_info,
            external_types,
        )
    }

    fn m2o_connect(
        _c1: &Self::Cluster,
        _c1_port: &(),
        _p2: &Self::Process,
        _p2_port: &(),
    ) -> Box<dyn FnOnce()> {
        Box::new(|| {})
    }

    fn m2m_sink_source(
        env: &mut Self::InstantiateEnv,
        c1: &Self::Cluster,
        _c1_port: &(),
        c2: &Self::Cluster,
        _c2_port: &(),
        name: Option<&str>,
        networking_info: &crate::networking::NetworkingInfo,
        external_types: Option<(&syn::Type, &syn::Type)>,
    ) -> (NetworkSink, syn::Expr) {
        let name = name.expect("EmbeddedDeploy m2m networking requires a channel name.");
        env.register_channel(
            name,
            (c1.location_key, true),
            (c2.location_key, true),
            networking_info,
            external_types,
        )
    }

    fn m2m_connect(
        _c1: &Self::Cluster,
        _c1_port: &(),
        _c2: &Self::Cluster,
        _c2_port: &(),
    ) -> Box<dyn FnOnce()> {
        Box::new(|| {})
    }

    fn e2o_many_source(
        _extra_stmts: &mut Vec<syn::Stmt>,
        _p2: &Self::Process,
        _p2_port: &(),
        _codec_type: &syn::Type,
        _encode_type: &syn::Type,
        _shared_handle: String,
    ) -> syn::Expr {
        panic!("EmbeddedDeploy does not support networking (e2o)")
    }

    fn e2o_many_sink(_shared_handle: String) -> syn::Expr {
        panic!("EmbeddedDeploy does not support networking (e2o)")
    }

    fn e2o_source(
        _extra_stmts: &mut Vec<syn::Stmt>,
        _p1: &Self::External,
        _p1_port: &(),
        _p2: &Self::Process,
        _p2_port: &(),
        _codec_type: &syn::Type,
        _encode_type: &syn::Type,
        _shared_handle: String,
    ) -> syn::Expr {
        panic!("EmbeddedDeploy does not support networking (e2o)")
    }

    fn e2o_connect(
        _p1: &Self::External,
        _p1_port: &(),
        _p2: &Self::Process,
        _p2_port: &(),
        _many: bool,
        _server_hint: NetworkHint,
    ) -> Box<dyn FnOnce()> {
        panic!("EmbeddedDeploy does not support networking (e2o)")
    }

    fn o2e_sink(
        _p1: &Self::Process,
        _p1_port: &(),
        _p2: &Self::External,
        _p2_port: &(),
        _shared_handle: String,
    ) -> syn::Expr {
        panic!("EmbeddedDeploy does not support networking (o2e)")
    }

    fn cluster_ids(_of_cluster: LocationKey) -> syn::Expr {
        panic!("EmbeddedDeploy does not support cluster IDs");
    }

    fn cluster_self_id() -> syn::Expr {
        syn::parse_quote!(__cluster_self_id)
    }

    fn cluster_membership_stream(
        env: &mut Self::InstantiateEnv,
        at_location: &LocationId,
        location_id: &LocationId,
    ) -> syn::Expr {
        let at_key = match at_location {
            LocationId::Process(key) | LocationId::Cluster(key) => *key,
            _ => panic!("cluster_membership_stream must be called from a process or cluster"),
        };
        let cluster_key = match location_id {
            LocationId::Cluster(key) => *key,
            _ => panic!("cluster_membership_stream target must be a cluster"),
        };
        let vec = env.membership_streams.entry(at_key).unwrap().or_default();
        if !vec.contains(&cluster_key) {
            vec.push(cluster_key);
        }

        // The cluster's field of the I/O struct, drained every tick.
        let field = membership_field(&env.fn_names[cluster_key]);
        syn::parse_quote!(#field.drain(..))
    }

    fn register_embedded_stream_input(
        env: &mut Self::InstantiateEnv,
        location_key: LocationKey,
        ident: &syn::Ident,
        element_type: &syn::Type,
    ) {
        env.inputs
            .entry(location_key)
            .unwrap()
            .or_default()
            .push(EmbeddedStreamPort {
                ident: ident.clone(),
                element_type: element_type.clone(),
            });
    }

    fn register_embedded_singleton_input(
        env: &mut Self::InstantiateEnv,
        location_key: LocationKey,
        ident: &syn::Ident,
        element_type: &syn::Type,
    ) {
        env.singleton_inputs
            .entry(location_key)
            .unwrap()
            .or_default()
            .push((ident.clone(), element_type.clone()));
    }

    fn register_embedded_output(
        env: &mut Self::InstantiateEnv,
        location_key: LocationKey,
        ident: &syn::Ident,
        element_type: &syn::Type,
    ) {
        env.outputs
            .entry(location_key)
            .unwrap()
            .or_default()
            .push(EmbeddedStreamPort {
                ident: ident.clone(),
                element_type: element_type.clone(),
            });
    }
}

/// The generated pieces for one direction of a location's network channels: their fields of the
/// I/O struct and their module of marker types. Both directions are generated the same way, one
/// field per port.
struct NetworkPortTokens {
    /// Each port's field of the I/O struct (`net_in_<name>` / `net_out_<name>`).
    fields: Vec<syn::Ident>,
    field_docs: Vec<String>,
    /// Each field's type: `EmbeddedNetworkInputChannel<Marker, Vec<Item>>` (receiving) or
    /// `EmbeddedNetworkOutputChannel<Marker, Vec<Item>>` (sending), for the port's marker type
    /// (which carries its stream's guarantees and the channel's configuration).
    field_types: Vec<proc_macro2::TokenStream>,
    marker_defs: Vec<proc_macro2::TokenStream>,
}

impl NetworkPortTokens {
    fn new(
        ports: &[EmbeddedNetworkPort],
        boundary: &BoundaryGuarantees,
        fn_names: &SparseSecondaryMap<LocationKey, &str>,
        sending: bool,
        item: impl Fn(&EmbeddedNetworkPort) -> proc_macro2::TokenStream,
    ) -> Self {
        let root = crate::staging_util::get_this_crate();
        let module = syn::Ident::new(
            if sending { "outgoing" } else { "incoming" },
            Span::call_site(),
        );
        // The host acknowledges the channel's configuration at both ends. At the sending end it
        // acknowledges the stream sent, as for an output; at the receiving end it promises the
        // stream delivered, as for an input.
        let wrapper = if sending {
            quote! { #root::compile::embedded_runtime::EmbeddedNetworkOutputChannel }
        } else {
            quote! { #root::compile::embedded_runtime::EmbeddedNetworkInputChannel }
        };
        let mut tokens = NetworkPortTokens {
            fields: Vec::with_capacity(ports.len()),
            field_docs: Vec::with_capacity(ports.len()),
            field_types: Vec::with_capacity(ports.len()),
            marker_defs: Vec::with_capacity(ports.len()),
        };
        for port in ports {
            let name = &port.name;
            // Each port's marker type is named after its channel.
            let marker = syn::Ident::new(name, Span::call_site());
            let peer = fn_names[port.peer];
            let channel = boundary.network(name);
            let guarantees = if sending {
                &channel.sent
            } else {
                &channel.received
            };
            let doc = format!(
                "The `{name}` channel's end at this location; its other end is at `{peer}`.\n\n{}",
                network_end_doc(port, guarantees, sending)
            );
            let marker_def = marker_def(&root, &marker, &doc, guarantees);
            let (transport, serialization) = (&port.transport, &port.serialization);
            tokens.marker_defs.push(quote! {
                #marker_def

                impl #root::compile::embedded_runtime::EmbeddedNetworkChannel for #marker {
                    type Transport = #transport;
                    type Serialization = #serialization;
                }
            });
            tokens.field_docs.push(if sending {
                format!(
                    "Messages sent on `{name}` to `{peer}` (marker type: [`outgoing::{marker}`]). \
                     The dataflow appends to it every tick; deliver and drain it between ticks."
                )
            } else {
                format!(
                    "Messages received on `{name}` from `{peer}` (marker type: \
                     [`incoming::{marker}`]). The dataflow drains it every tick."
                )
            });
            let item = item(port);
            tokens
                .field_types
                .push(quote! { #wrapper<#module::#marker, ::std::vec::Vec<#item>> });
            tokens.fields.push(if sending {
                network_out_field(name)
            } else {
                network_in_field(name)
            });
        }
        tokens
    }
}

/// The marker type of a field crossing the boundary, implementing `EmbeddedChannel` with its
/// `guarantees`. Channels are named by strings, so each field gets a type, named after it, for
/// the type checker to check the host's side against.
fn marker_def(
    root: &proc_macro2::TokenStream,
    marker: &syn::Ident,
    doc: &str,
    guarantees: &EmbeddedStreamGuarantees,
) -> proc_macro2::TokenStream {
    let ordering = guarantees.order.type_tokens();
    let retries = guarantees.retry.type_tokens();
    quote! {
        #[doc = #doc]
        #[allow(non_camel_case_types, reason = "named after its field")]
        pub struct #marker;

        impl #root::compile::embedded_runtime::EmbeddedChannel for #marker {
            type Ordering = #ordering;
            type Retries = #retries;
        }
    }
}

/// How a host promises `guarantees` for a stream flowing into the dataflow, in words.
fn promise_doc(guarantees: &EmbeddedStreamGuarantees, wrapper: &str) -> String {
    format!(
        "Promise its guarantees with `{wrapper}::new(.., Promises::new(){})`.",
        promises_chain(guarantees)
    )
}

/// The `Promises` builder calls that promise exactly `guarantees`.
fn promises_chain(guarantees: &EmbeddedStreamGuarantees) -> String {
    use crate::compile::ir::{StreamOrder, StreamRetry};
    [
        (guarantees.order == StreamOrder::TotalOrder).then_some(".total_order(proof)"),
        (guarantees.retry == StreamRetry::ExactlyOnce).then_some(".exactly_once(proof)"),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// How a host acknowledges what an output with `guarantees` may do, in words.
fn acknowledge_doc(guarantees: &EmbeddedStreamGuarantees) -> String {
    format!(
        "Acknowledge what it may do with \
         `EmbeddedOutputChannel::new(.., Acknowledgements::new(){})`.",
        acknowledgements_chain(guarantees)
    )
}

/// The `Acknowledgements` calls for what a stream with `guarantees` may do.
fn acknowledgements_chain(guarantees: &EmbeddedStreamGuarantees) -> String {
    use crate::compile::ir::{StreamOrder, StreamRetry};
    [
        (guarantees.order == StreamOrder::NoOrder).then_some(".no_order()"),
        (guarantees.retry == StreamRetry::AtLeastOnce).then_some(".at_least_once()"),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// How the host builds the channel end `port`, for its marker's docs.
fn network_end_doc(
    port: &EmbeddedNetworkPort,
    guarantees: &EmbeddedStreamGuarantees,
    sending: bool,
) -> String {
    let config = &port.config;
    if sending {
        format!(
            "Acknowledge the channel's configuration and what the stream sent on it may do with \
             `EmbeddedNetworkOutputChannel::new(.., ChannelConfiguration::new({config}), \
             Acknowledgements::new(){})`.",
            acknowledgements_chain(guarantees)
        )
    } else {
        format!(
            "Acknowledge the channel's configuration and promise the guarantees of the stream it \
             delivers with `EmbeddedNetworkInputChannel::new(.., ChannelConfiguration::new({config}), \
             Promises::new(){})`.",
            promises_chain(guarantees)
        )
    }
}

/// Options controlling the Rust source emitted by
/// [`DeployFlow::generate_embedded_with_options`](super::deploy::DeployFlow::generate_embedded_with_options).
///
/// This is deliberately *not* the full set of DFIR codegen knobs ([`AsCodeOptions`]). Most of
/// those are decided by Hydro on the user's behalf: type guards are excluded because Hydro has
/// already type-checked the dataflow and injects its own type hints, the serialized meta graph is
/// excluded because nothing consumes it in embedded mode, and runtime metrics tracking is driven by
/// [sidecars](crate::telemetry::Sidecar) rather than a raw flag. Only the choices that genuinely
/// belong to the embedding developer are exposed here, which also keeps the embedded API stable
/// as the underlying DFIR options evolve.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct EmbeddedCodegenOptions {
    /// Emit a named wrapper function around every DFIR operator so that each operator gets its own
    /// stack frame in profiles/flamegraphs.
    ///
    /// Off by default: the wrappers are purely for profiler attribution (Hydro already type-checks
    /// the dataflow), and they make the generated code several times more verbose. Enable this
    /// when profiling an embedded Hydro program.
    pub require_flame_attribution: bool,
}

impl EmbeddedCodegenOptions {
    /// Returns options with [`Self::require_flame_attribution`] set.
    pub fn with_flame_attribution() -> Self {
        Self {
            require_flame_attribution: true,
        }
    }
}

impl super::deploy::DeployFlow<'_, EmbeddedDeploy> {
    /// Generates a `syn::File` containing one function per location in the flow.
    ///
    /// Each generated function has the signature:
    /// ```ignore
    /// pub fn <fn_name>(
    ///     /* `__cluster_self_id: Id`, if the cluster reads its own ID, */
    ///     /* `__singletons: <fn_name>::EmbeddedSingletons`, if it has singleton inputs, */
    ///     __io: <fn_name>::EmbeddedIo,
    /// ) -> Dfir<impl TickClosureBoth<Metrics = .., Io = <fn_name>::EmbeddedIo>>
    /// ```
    /// where `fn_name` is the `String` passed to `with_process` / `with_cluster`, and the module
    /// `<fn_name>` holds the location's `EmbeddedIo` struct and marker types (see the
    /// [module docs](self)).
    ///
    /// The returned `Dfir` owns the I/O struct and can be manually executed by the caller: fill
    /// its inputs via `Dfir::io_mut`, run a tick, and drain its outputs.
    ///
    /// Uses the default [`EmbeddedCodegenOptions`]; see
    /// [`Self::generate_embedded_with_options`] to customize them.
    ///
    /// # Arguments
    ///
    /// * `crate_name` — the name of the crate containing the Hydro program (used for stageleft
    ///   re-exports). Hyphens will be replaced with underscores.
    ///
    /// # Usage
    ///
    /// Typically called from a `build.rs` in a wrapper crate:
    /// ```ignore
    /// // build.rs
    /// let deploy = flow.with_process(&process, "my_fn".to_string());
    /// let code = deploy.generate_embedded("my_hydro_crate");
    /// let out_dir = std::env::var("OUT_DIR").unwrap();
    /// std::fs::write(format!("{out_dir}/embedded.rs"), prettyplease::unparse(&code)).unwrap();
    /// ```
    ///
    /// Then in `lib.rs`:
    /// ```ignore
    /// include!(concat!(env!("OUT_DIR"), "/embedded.rs"));
    /// ```
    pub fn generate_embedded(self, crate_name: &str) -> syn::File {
        self.generate_embedded_with_options(crate_name, &EmbeddedCodegenOptions::default())
    }

    /// Like [`Self::generate_embedded`], but with explicit [`EmbeddedCodegenOptions`].
    pub fn generate_embedded_with_options(
        mut self,
        crate_name: &str,
        codegen_options: &EmbeddedCodegenOptions,
    ) -> syn::File {
        // Every location's function name, which also names fields of the I/O structs of the
        // locations connected to it (see `membership_field`).
        #[expect(
            clippy::disallowed_methods,
            reason = "collected into a map, so the iteration order does not matter"
        )]
        let all_fn_names: SparseSecondaryMap<LocationKey, String> = self
            .processes
            .iter()
            .chain(self.clusters.iter())
            .chain(self.externals.iter())
            .map(|(k, node)| (k, node.fn_name.clone()))
            .collect();
        let mut env = EmbeddedInstantiateEnv {
            boundary: BoundaryGuarantees::collect(&mut self.ir),
            fn_names: all_fn_names,
            ..Default::default()
        };
        let compiled = self.compile_internal(&mut env);

        let root = crate::staging_util::get_this_crate();
        let orig_crate_name = quote::format_ident!("{}", crate_name.replace('-', "_"));

        let mut items: Vec<syn::Item> = Vec::new();

        // Sort location keys for deterministic output.
        let mut location_keys: Vec<_> = compiled.all_dfir().keys().collect();
        location_keys.sort();

        // Build a map from location key to fn_name for lookups.
        let fn_names: SparseSecondaryMap<LocationKey, &str> = location_keys
            .iter()
            .map(|&k| (k, env.fn_names[k].as_str()))
            .collect();

        for location_key in location_keys {
            let graph = compiled.all_dfir()[location_key]
                .as_ref()
                .unwrap_or_else(|err| {
                    panic!(
                        "Failed to partition DFIR graph for location {location_key}: {}",
                        err.diagnostic
                    )
                });

            // Get the user-provided function name from the node.
            let fn_name = fn_names[location_key];
            let fn_ident = syn::Ident::new(fn_name, Span::call_site());

            // Get inputs for this location, sorted by name.
            let mut loc_inputs = env.inputs.get(location_key).cloned().unwrap_or_default();
            loc_inputs.sort_by(|a, b| a.ident.cmp(&b.ident));

            // Get outputs for this location, sorted by name.
            let mut loc_outputs = env.outputs.get(location_key).cloned().unwrap_or_default();
            loc_outputs.sort_by(|a, b| a.ident.cmp(&b.ident));

            let mut loc_singleton_inputs = env
                .singleton_inputs
                .get(location_key)
                .cloned()
                .unwrap_or_default();
            loc_singleton_inputs.sort_by(|a, b| a.0.cmp(&b.0));

            // --- Build module items (marker types, I/O struct) and the function's parameters ---
            let mut mod_items: Vec<proc_macro2::TokenStream> = Vec::new();
            let mut params: Vec<proc_macro2::TokenStream> = Vec::new();
            let mut extra_destructure: Vec<proc_macro2::TokenStream> = Vec::new();

            // The fields of the location's I/O struct, in order: each field's name, docs and type.
            let mut io_fields: Vec<syn::Ident> = Vec::new();
            let mut io_field_docs: Vec<String> = Vec::new();
            let mut io_field_types: Vec<proc_macro2::TokenStream> = Vec::new();

            // For cluster locations whose code reads their own member ID, add a self_id parameter.
            if self.clusters.contains_key(location_key)
                && self.clusters_reading_self_id.contains(&location_key)
            {
                let id_type = &self.cluster_id_types[location_key];
                params.push(quote! {
                    __cluster_self_id: #id_type
                });
                // Alias to the name the generated DFIR code expects.
                let self_id_ident = syn::Ident::new(
                    &format!("__hydro_lang_cluster_self_id_{}", location_key),
                    Span::call_site(),
                );
                extra_destructure.push(quote! {
                    let #self_id_ident = __cluster_self_id;
                });
            }

            // Singleton inputs: plain values, passed once when the dataflow is built (they are
            // read in its prologue, not every tick), in one struct with a field per singleton.
            if !loc_singleton_inputs.is_empty() {
                let fields = loc_singleton_inputs.iter().map(|(ident, element_type)| {
                    let doc = format!("The value of the `{ident}` singleton input.");
                    quote! {
                        #[doc = #doc]
                        pub #ident: #element_type
                    }
                });
                mod_items.push(quote! {
                    /// The singleton inputs, each a plain value read once when the dataflow is
                    /// built.
                    pub struct EmbeddedSingletons {
                        #(#fields),*
                    }
                });
                params.push(quote! { __singletons: #fn_ident::EmbeddedSingletons });
                for (ident, _) in &loc_singleton_inputs {
                    extra_destructure.push(quote! { let #ident = __singletons.#ident; });
                }
            }

            // Stream inputs: one `in_<name>` field each, which the dataflow drains every tick.
            // Every stream input must promise what its `embedded_input` declared, which its
            // marker's guarantees state.
            if !loc_inputs.is_empty() {
                let mut marker_defs = Vec::with_capacity(loc_inputs.len());
                for input in &loc_inputs {
                    let ident = &input.ident;
                    let element_type = &input.element_type;
                    let guarantees = env.boundary.input(location_key, ident);
                    marker_defs.push(marker_def(
                        &root,
                        ident,
                        &format!(
                            "The `{ident}` stream input.\n\n{}",
                            promise_doc(&guarantees, "EmbeddedInputChannel")
                        ),
                        &guarantees,
                    ));
                    io_fields.push(input_field(ident));
                    io_field_docs.push(format!(
                        "The `{ident}` stream input (marker type: [`inputs::{ident}`]). The \
                         dataflow drains it every tick."
                    ));
                    io_field_types.push(quote! {
                        #root::compile::embedded_runtime::EmbeddedInputChannel<inputs::#ident, ::std::vec::Vec<#element_type>>
                    });
                }
                mod_items.push(quote! {
                    /// Marker types for each stream input, describing each `in_*` field of
                    /// `EmbeddedIo`.
                    pub mod inputs {
                        use super::*;
                        #(#marker_defs)*
                    }
                });
            }

            // Outputs: one `out_<name>` field each, which the dataflow appends to every tick,
            // over a marker whose guarantees are what the output stream provides, which the
            // host's acknowledgements must cover.
            if !loc_outputs.is_empty() {
                let mut marker_defs = Vec::with_capacity(loc_outputs.len());
                for output in &loc_outputs {
                    let ident = &output.ident;
                    let element_type = &output.element_type;
                    let guarantees = env.boundary.output(location_key, ident);
                    marker_defs.push(marker_def(
                        &root,
                        ident,
                        &format!("The `{ident}` output.\n\n{}", acknowledge_doc(&guarantees)),
                        &guarantees,
                    ));
                    io_fields.push(output_field(ident));
                    io_field_docs.push(format!(
                        "The `{ident}` output (marker type: [`outputs::{ident}`]). The dataflow \
                         appends to it every tick; drain it between ticks."
                    ));
                    io_field_types.push(quote! {
                        #root::compile::embedded_runtime::EmbeddedOutputChannel<outputs::#ident, ::std::vec::Vec<#element_type>>
                    });
                }
                mod_items.push(quote! {
                    /// Marker types for each output, describing each `out_*` field of
                    /// `EmbeddedIo`.
                    pub mod outputs {
                        use super::*;
                        #(#marker_defs)*
                    }
                });
            }

            // Cluster membership: one `membership_<cluster>` field per cluster whose membership
            // this location reads, which the dataflow drains every tick.
            if let Some(loc_memberships) = env.membership_streams.get(location_key) {
                let mut loc_memberships = loc_memberships.clone();
                loc_memberships.sort_by_key(|k| fn_names[*k]);
                // Each member's events, in the order they happened, each once.
                let mem_guarantees = EmbeddedStreamGuarantees {
                    order: crate::compile::ir::StreamOrder::TotalOrder,
                    retry: crate::compile::ir::StreamRetry::ExactlyOnce,
                };
                let mut marker_defs = Vec::with_capacity(loc_memberships.len());
                for cluster_key in &loc_memberships {
                    let cluster_fn_name = fn_names[*cluster_key];
                    let marker = syn::Ident::new(cluster_fn_name, Span::call_site());
                    let id_type = &self.cluster_id_types[*cluster_key];
                    marker_defs.push(marker_def(
                        &root,
                        &marker,
                        &format!(
                            "The membership stream of the `{marker}` cluster.\n\n{}",
                            promise_doc(&mem_guarantees, "EmbeddedInputChannel")
                        ),
                        &mem_guarantees,
                    ));
                    io_fields.push(membership_field(cluster_fn_name));
                    io_field_docs.push(format!(
                        "Each `{marker}` member's `Joined` / `Left` events (marker type: \
                         [`membership::{marker}`]). The dataflow drains it every tick."
                    ));
                    io_field_types.push(quote! {
                        #root::compile::embedded_runtime::EmbeddedInputChannel<
                            membership::#marker,
                            ::std::vec::Vec<(#id_type, #root::location::MembershipEvent)>,
                        >
                    });
                }
                mod_items.push(quote! {
                    /// Marker types for each membership stream, describing each
                    /// `membership_*` field of `EmbeddedIo`.
                    pub mod membership {
                        use super::*;
                        #(#marker_defs)*
                    }
                });
            }

            // Network inputs: one `net_in_<name>` field per incoming channel, plus a marker type
            // per channel describing it.
            if let Some(mut ports) = env.network_inputs.remove(location_key) {
                ports.sort_by(|a, b| a.name.cmp(&b.name));
                let channels =
                    NetworkPortTokens::new(&ports, &env.boundary, &fn_names, false, |port| {
                        // Bincode channels carry the serialized `Bytes` (as sent, so the host
                        // can move them from one end to the other directly); embedded
                        // (external) serialization delivers the raw payload.
                        let payload = port.external_type.as_ref().map_or_else(
                            || quote! { #root::runtime_support::dfir_rs::bytes::Bytes },
                            |ty| quote! { #ty },
                        );
                        if port.is_tagged {
                            let id_type = &self.cluster_id_types[port.peer];
                            quote! { (#id_type, #payload) }
                        } else {
                            payload
                        }
                    });
                let marker_defs = &channels.marker_defs;
                io_fields.extend(channels.fields);
                io_field_docs.extend(channels.field_docs);
                io_field_types.extend(channels.field_types);
                mod_items.push(quote! {
                    /// Marker types for the receiving end of each of this location's incoming
                    /// channels, describing each `net_in_*` field of `EmbeddedIo`.
                    pub mod incoming {
                        use super::*;
                        #(#marker_defs)*
                    }
                });
            }

            // Network outputs: one `net_out_<name>` field per outgoing channel, plus a marker
            // type per channel describing it.
            if let Some(mut ports) = env.network_outputs.remove(location_key) {
                ports.sort_by(|a, b| a.name.cmp(&b.name));
                let channels =
                    NetworkPortTokens::new(&ports, &env.boundary, &fn_names, true, |port| {
                        let payload = port.external_type.as_ref().map_or_else(
                            || quote! { #root::runtime_support::dfir_rs::bytes::Bytes },
                            |ty| quote! { #ty },
                        );
                        if port.is_tagged {
                            let id_type = &self.cluster_id_types[port.peer];
                            quote! { (#id_type, #payload) }
                        } else {
                            payload
                        }
                    });
                let marker_defs = &channels.marker_defs;
                io_fields.extend(channels.fields);
                io_field_docs.extend(channels.field_docs);
                io_field_types.extend(channels.field_types);
                mod_items.push(quote! {
                    /// Marker types for the sending end of each of this location's outgoing
                    /// channels, describing each `net_out_*` field of `EmbeddedIo`.
                    pub mod outgoing {
                        use super::*;
                        #(#marker_defs)*
                    }
                });
            }

            // The I/O struct, owned by the dataflow's `Context` and read / written inside the
            // tick closure. The host reaches it between ticks via `Dfir::io` / `Dfir::io_mut`.
            mod_items.push(quote! {
                /// Every stream crossing this location's boundary, as a field: the dataflow
                /// drains the `in_*`, `net_in_*` and `membership_*` fields and appends to the
                /// `out_*` and `net_out_*` fields on every tick. The returned `Dfir` owns it;
                /// reach it between ticks with `Dfir::io` / `Dfir::io_mut`. Filling it does not
                /// schedule a tick: run one with `Dfir::run_tick_sync` (or the other runners).
                pub struct EmbeddedIo {
                    #(#[doc = #io_field_docs] pub #io_fields: #io_field_types),*
                }
            });
            params.push(quote! { __io: #fn_ident::EmbeddedIo });

            let mut diagnostics = Diagnostics::new();
            // `as_code_options` is sparse: it only has entries for locations where a sidecar
            // edited the options. Locations without sidecars fall back to the defaults.
            let mut as_code_options = compiled
                .as_code_options
                .get(location_key)
                .cloned()
                .unwrap_or_default();
            // Hydro has already type-checked the dataflow and injects its own type hints into
            // the DFIR it emits, so the DFIR type guards are redundant here. Excluding them keeps
            // the generated (and user-visible) embedded code compact and reviewable. The
            // per-operator wrappers can still be requested for flamegraph attribution.
            as_code_options.exclude_type_guards = true;
            as_code_options.require_flame_attribution = codegen_options.require_flame_attribution;
            // The serialized meta graph + diagnostics JSON blobs are only used for runtime
            // introspection / debugging of hand-written DFIR; embedded Hydro programs have no use
            // for them, and they are large opaque string literals.
            as_code_options.exclude_meta = true;
            // The dataflow's `Context` owns the I/O struct; each tick binds its fields as
            // `&mut` locals, which the operators emitted for the boundary read and write.
            as_code_options.tick_io = Some(dfir_lang::graph::TickIo {
                path: syn::parse_quote!(#fn_ident::EmbeddedIo),
                fields: io_fields,
                init: syn::parse_quote!(__io),
            });
            let dfir_tokens = graph
                .as_code_with_options(
                    &quote! { __root_dfir_rs },
                    &as_code_options,
                    quote!(),
                    &mut diagnostics,
                )
                .expect("DFIR inline code generation failed with diagnostics.");

            // Emit the location's module: its I/O struct and marker types.
            let output_mod: syn::Item = syn::parse_quote! {
                pub mod #fn_ident {
                    use super::*;

                    #(#mod_items)*
                }
            };
            items.push(output_mod);

            // Build the function.
            let dfir_metrics_ty = crate::compile::dfir_metrics_state_type(&as_code_options, &root);
            let ret_type: syn::Type = syn::parse_quote! {
                #root::runtime_support::dfir_rs::scheduled::context::Dfir<
                    impl #root::runtime_support::dfir_rs::scheduled::context::TickClosureBoth<
                        Metrics = #dfir_metrics_ty,
                        Io = #fn_ident::EmbeddedIo,
                    >
                >
            };

            let func = syn::parse_quote! {
                #[allow(unused, non_snake_case, clippy::suspicious_else_formatting, clippy::clone_on_copy)]
                pub fn #fn_ident(#(#params),*) -> #ret_type {
                    #(#extra_destructure)*
                    #dfir_tokens
                }
            };

            items.push(func);
        }

        syn::parse_quote! {
            use #orig_crate_name::__staged::__deps::*;
            use #root::prelude::*;
            use #root::runtime_support::dfir_rs as __root_dfir_rs;
            pub use #orig_crate_name::__staged;

            #( #items )*
        }
    }
}
