use std::io::Error;
use std::pin::Pin;

use bytes::{Bytes, BytesMut};
use dfir_lang::graph::{AsCodeOptions, DfirGraph};
use futures::{Sink, Stream};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::compile::builder::ExternalPortId;
use crate::compile::ir::NetworkSink;
use crate::location::dynamic::LocationId;
use crate::location::{LocationKey, NetworkHint};

pub trait Deploy<'a> {
    type Meta: Default;
    type InstantiateEnv;

    type Process: Node<Meta = Self::Meta, InstantiateEnv = Self::InstantiateEnv> + Clone;
    type Cluster: Node<Meta = Self::Meta, InstantiateEnv = Self::InstantiateEnv> + Clone;
    type External: Node<Meta = Self::Meta, InstantiateEnv = Self::InstantiateEnv>
        + RegisterPort<'a, Self>;

    /// Whether this deployment backend supports network channels that leave serialization to code
    /// outside of Hydro (see [`crate::networking::Embedded`]). When `false`, attempting to use such
    /// a channel will panic during instantiation.
    const SUPPORTS_EXTERNAL_SERIALIZATION: bool = false;

    /// How the generated DFIR reads the source expressions this backend returns (the receiving
    /// end from the `*_sink_source` methods, and [`Self::cluster_membership_stream`]).
    ///
    /// When `false` (the default), each is a `Stream` built once when the dataflow is constructed
    /// and polled every tick (via `source_stream`). When `true`, each is an `IntoIterator`
    /// evaluated inside the tick closure on every tick (via `source_per_tick`), yielding the items
    /// received since the previous tick, so it may borrow per-tick state such as a field of the
    /// embedded dataflow's I/O struct.
    const PER_TICK_SOURCES: bool = false;

    /// Generates the source and sink expressions when connecting a [`Self::Process`] to another
    /// [`Self::Process`].
    ///
    /// The [`Self::InstantiateEnv`] can be used to record metadata about the created channel. The
    /// provided `name` is the user-configured channel name from the network IR node.
    ///
    /// When `external_types` is [`Some`], the channel leaves serialization to code outside
    /// of Hydro and the provided type is the raw element type that flows across the channel
    /// unserialized.
    ///
    /// The returned [`NetworkSink`] says how the generated DFIR drives the sending end: a
    /// [`NetworkSink::Sink`] is a [`futures::Sink`] driven asynchronously via `dest_sink`, while a
    /// [`NetworkSink::ForEach`] is an `FnMut(Item)` expression called synchronously via
    /// `for_each`. How the returned source expression is read is set by
    /// [`Self::PER_TICK_SOURCES`].
    #[expect(clippy::too_many_arguments, reason = "networking codegen")]
    fn o2o_sink_source(
        env: &mut Self::InstantiateEnv,
        p1: &Self::Process,
        p1_port: &<Self::Process as Node>::Port,
        p2: &Self::Process,
        p2_port: &<Self::Process as Node>::Port,
        name: Option<&str>,
        networking_info: &crate::networking::NetworkingInfo,
        external_types: Option<(&syn::Type, &syn::Type)>,
    ) -> (NetworkSink, syn::Expr);

    /// Performs any runtime wiring needed after code generation for a
    /// [`Self::Process`]-to-[`Self::Process`] channel.
    ///
    /// The returned closure is executed once all locations have been instantiated.
    fn o2o_connect(
        p1: &Self::Process,
        p1_port: &<Self::Process as Node>::Port,
        p2: &Self::Process,
        p2_port: &<Self::Process as Node>::Port,
    ) -> Box<dyn FnOnce()>;

    /// Generates the source and sink expressions when connecting a [`Self::Process`] to a
    /// [`Self::Cluster`] (one-to-many).
    ///
    /// The sink expression is used on the sending process and the source expression on each
    /// receiving cluster member. The [`Self::InstantiateEnv`] can be used to record metadata
    /// about the created channel. The provided `name` is the user-configured channel name
    /// from the network IR node.
    ///
    /// When `external_types` is [`Some`], the channel leaves serialization to code outside
    /// of Hydro and the provided type is the raw element type that flows across the channel
    /// unserialized.
    #[expect(clippy::too_many_arguments, reason = "networking codegen")]
    fn o2m_sink_source(
        env: &mut Self::InstantiateEnv,
        p1: &Self::Process,
        p1_port: &<Self::Process as Node>::Port,
        c2: &Self::Cluster,
        c2_port: &<Self::Cluster as Node>::Port,
        name: Option<&str>,
        networking_info: &crate::networking::NetworkingInfo,
        external_types: Option<(&syn::Type, &syn::Type)>,
    ) -> (NetworkSink, syn::Expr);

    /// Performs any runtime wiring needed after code generation for a
    /// [`Self::Process`]-to-[`Self::Cluster`] channel.
    ///
    /// The returned closure is executed once all locations have been instantiated.
    fn o2m_connect(
        p1: &Self::Process,
        p1_port: &<Self::Process as Node>::Port,
        c2: &Self::Cluster,
        c2_port: &<Self::Cluster as Node>::Port,
    ) -> Box<dyn FnOnce()>;

    /// Generates the source and sink expressions when connecting a [`Self::Cluster`] to a
    /// [`Self::Process`] (many-to-one).
    ///
    /// The sink expression is used on each sending cluster member and the source expression
    /// on the receiving process. The [`Self::InstantiateEnv`] can be used to record metadata
    /// about the created channel. The provided `name` is the user-configured channel name
    /// from the network IR node.
    ///
    /// When `external_types` is [`Some`], the channel leaves serialization to code outside
    /// of Hydro and the provided type is the raw element type that flows across the channel
    /// unserialized.
    #[expect(clippy::too_many_arguments, reason = "networking codegen")]
    fn m2o_sink_source(
        env: &mut Self::InstantiateEnv,
        c1: &Self::Cluster,
        c1_port: &<Self::Cluster as Node>::Port,
        p2: &Self::Process,
        p2_port: &<Self::Process as Node>::Port,
        name: Option<&str>,
        networking_info: &crate::networking::NetworkingInfo,
        external_types: Option<(&syn::Type, &syn::Type)>,
    ) -> (NetworkSink, syn::Expr);

    /// Performs any runtime wiring needed after code generation for a
    /// [`Self::Cluster`]-to-[`Self::Process`] channel.
    ///
    /// The returned closure is executed once all locations have been instantiated.
    fn m2o_connect(
        c1: &Self::Cluster,
        c1_port: &<Self::Cluster as Node>::Port,
        p2: &Self::Process,
        p2_port: &<Self::Process as Node>::Port,
    ) -> Box<dyn FnOnce()>;

    /// Generates the source and sink expressions when connecting a [`Self::Cluster`] to another
    /// [`Self::Cluster`] (many-to-many).
    ///
    /// The sink expression is used on each sending cluster member and the source expression
    /// on each receiving cluster member. The [`Self::InstantiateEnv`] can be used to record
    /// metadata about the created channel. The provided `name` is the user-configured channel
    /// name from the network IR node.
    ///
    /// When `external_types` is [`Some`], the channel leaves serialization to code outside
    /// of Hydro and the provided type is the raw element type that flows across the channel
    /// unserialized.
    #[expect(clippy::too_many_arguments, reason = "networking codegen")]
    fn m2m_sink_source(
        env: &mut Self::InstantiateEnv,
        c1: &Self::Cluster,
        c1_port: &<Self::Cluster as Node>::Port,
        c2: &Self::Cluster,
        c2_port: &<Self::Cluster as Node>::Port,
        name: Option<&str>,
        networking_info: &crate::networking::NetworkingInfo,
        external_types: Option<(&syn::Type, &syn::Type)>,
    ) -> (NetworkSink, syn::Expr);

    /// Performs any runtime wiring needed after code generation for a
    /// [`Self::Cluster`]-to-[`Self::Cluster`] channel.
    ///
    /// The returned closure is executed once all locations have been instantiated.
    fn m2m_connect(
        c1: &Self::Cluster,
        c1_port: &<Self::Cluster as Node>::Port,
        c2: &Self::Cluster,
        c2_port: &<Self::Cluster as Node>::Port,
    ) -> Box<dyn FnOnce()>;

    fn e2o_many_source(
        extra_stmts: &mut Vec<syn::Stmt>,
        p2: &Self::Process,
        p2_port: &<Self::Process as Node>::Port,
        codec_type: &syn::Type,
        encode_type: &syn::Type,
        shared_handle: String,
    ) -> syn::Expr;
    fn e2o_many_sink(shared_handle: String) -> syn::Expr;

    #[expect(clippy::too_many_arguments, reason = "networking codegen")]
    fn e2o_source(
        extra_stmts: &mut Vec<syn::Stmt>,
        p1: &Self::External,
        p1_port: &<Self::External as Node>::Port,
        p2: &Self::Process,
        p2_port: &<Self::Process as Node>::Port,
        codec_type: &syn::Type,
        encode_type: &syn::Type,
        shared_handle: String,
    ) -> syn::Expr;
    fn e2o_connect(
        p1: &Self::External,
        p1_port: &<Self::External as Node>::Port,
        p2: &Self::Process,
        p2_port: &<Self::Process as Node>::Port,
        many: bool,
        server_hint: NetworkHint,
    ) -> Box<dyn FnOnce()>;

    fn o2e_sink(
        p1: &Self::Process,
        p1_port: &<Self::Process as Node>::Port,
        p2: &Self::External,
        p2_port: &<Self::External as Node>::Port,
        shared_handle: String,
    ) -> syn::Expr;

    #[expect(clippy::too_many_arguments, reason = "networking codegen")]
    fn e2m_source(
        extra_stmts: &mut Vec<syn::Stmt>,
        p1: &Self::External,
        p1_port: &<Self::External as Node>::Port,
        c2: &Self::Cluster,
        c2_port: &<Self::Cluster as Node>::Port,
        codec_type: &syn::Type,
        encode_type: &syn::Type,
        shared_handle: String,
    ) -> syn::Expr {
        let _ = (
            extra_stmts,
            p1,
            p1_port,
            c2,
            c2_port,
            codec_type,
            encode_type,
            shared_handle,
        );
        todo!("e2m_source is not yet supported for this deploy backend")
    }

    fn e2m_connect(
        p1: &Self::External,
        p1_port: &<Self::External as Node>::Port,
        c2: &Self::Cluster,
        c2_port: &<Self::Cluster as Node>::Port,
        server_hint: NetworkHint,
    ) -> Box<dyn FnOnce()> {
        let _ = (p1, p1_port, c2, c2_port, server_hint);
        todo!("e2m_connect is not yet supported for this deploy backend")
    }

    fn m2e_sink(
        c1: &Self::Cluster,
        c1_port: &<Self::Cluster as Node>::Port,
        p2: &Self::External,
        p2_port: &<Self::External as Node>::Port,
        shared_handle: String,
    ) -> syn::Expr {
        let _ = (c1, c1_port, p2, p2_port, shared_handle);
        todo!("m2e_sink is not yet supported for this deploy backend")
    }

    /// The IDs of `of_cluster`'s members, as an expression of type `&[Id]`.
    /// `Id` is this backend's member ID type (see [`SupportsMemberId`]).
    fn cluster_ids(of_cluster: LocationKey) -> syn::Expr;

    /// This member's own ID, as an expression of type `Id`.
    fn cluster_self_id() -> syn::Expr;

    /// The membership events of `location_id`, as seen from `at_location`.
    /// The expression has type `Box<dyn Stream<Item = (Id, MembershipEvent)> + Unpin>`.
    fn cluster_membership_stream(
        env: &mut Self::InstantiateEnv,
        at_location: &LocationId,
        location_id: &LocationId,
    ) -> syn::Expr;

    /// Registers an embedded stream input for the given ident and element type.
    ///
    /// Only meaningful for the embedded deployment backend. The default
    /// implementation panics.
    fn register_embedded_stream_input(
        _env: &mut Self::InstantiateEnv,
        _location_key: LocationKey,
        _ident: &syn::Ident,
        _element_type: &syn::Type,
    ) {
        panic!("register_embedded_stream_input is only supported by EmbeddedDeploy");
    }

    /// Registers an embedded singleton input for the given ident and element type.
    ///
    /// Only meaningful for the embedded deployment backend. The default
    /// implementation panics.
    fn register_embedded_singleton_input(
        _env: &mut Self::InstantiateEnv,
        _location_key: LocationKey,
        _ident: &syn::Ident,
        _element_type: &syn::Type,
    ) {
        panic!("register_embedded_singleton_input is only supported by EmbeddedDeploy");
    }

    /// Registers an embedded output for the given ident and element type.
    ///
    /// Only meaningful for the embedded deployment backend. The default
    /// implementation panics.
    fn register_embedded_output(
        _env: &mut Self::InstantiateEnv,
        _location_key: LocationKey,
        _ident: &syn::Ident,
        _element_type: &syn::Type,
    ) {
        panic!("register_embedded_output is only supported by EmbeddedDeploy");
    }
}

pub trait ProcessSpec<'a, D>
where
    D: Deploy<'a> + ?Sized,
{
    fn build(self, location_key: LocationKey, name_hint: &str) -> D::Process;
}

pub trait IntoProcessSpec<'a, D>
where
    D: Deploy<'a> + ?Sized,
{
    type ProcessSpec: ProcessSpec<'a, D>;
    fn into_process_spec(self) -> Self::ProcessSpec;
}

impl<'a, D, T> IntoProcessSpec<'a, D> for T
where
    D: Deploy<'a> + ?Sized,
    T: ProcessSpec<'a, D>,
{
    type ProcessSpec = T;
    fn into_process_spec(self) -> Self::ProcessSpec {
        self
    }
}

pub trait ClusterSpec<'a, D>
where
    D: Deploy<'a> + ?Sized,
{
    fn build(self, location_key: LocationKey, name_hint: &str) -> D::Cluster;
}

pub trait ExternalSpec<'a, D>
where
    D: Deploy<'a> + ?Sized,
{
    fn build(self, location_key: LocationKey, name_hint: &str) -> D::External;
}

pub trait Node {
    /// A logical communication endpoint for this node.
    ///
    /// Implementors are free to choose the concrete representation (for example,
    /// a handle or identifier), but it must be `Clone` so that a single logical
    /// port can be duplicated and passed to multiple consumers. New ports are
    /// allocated via [`Self::next_port`].
    type Port: Clone;
    type Meta: Default;
    type InstantiateEnv;

    /// Allocates and returns a new port.
    fn next_port(&self) -> Self::Port;

    fn update_meta(&self, meta: &Self::Meta);

    fn instantiate(
        &self,
        env: &mut Self::InstantiateEnv,
        meta: &mut Self::Meta,
        graph: DfirGraph,
        extra_stmts: &[syn::Stmt],
        sidecars: &[syn::Expr],
        as_code_options: &AsCodeOptions,
    );
}

pub type DynSourceSink<Out, In, InErr> = (
    Pin<Box<dyn Stream<Item = Out>>>,
    Pin<Box<dyn Sink<In, Error = InErr>>>,
);

pub trait RegisterPort<'a, D>: Node + Clone
where
    D: Deploy<'a> + ?Sized,
{
    fn register(&self, external_port_id: ExternalPortId, port: Self::Port);

    fn as_bytes_bidi(
        &self,
        external_port_id: ExternalPortId,
    ) -> impl Future<Output = DynSourceSink<Result<BytesMut, Error>, Bytes, Error>> + 'a;

    fn as_bincode_bidi<InT, OutT>(
        &self,
        external_port_id: ExternalPortId,
    ) -> impl Future<Output = DynSourceSink<OutT, InT, Error>> + 'a
    where
        InT: Serialize + 'static,
        OutT: DeserializeOwned + 'static;

    fn as_bincode_sink<T>(
        &self,
        external_port_id: ExternalPortId,
    ) -> impl Future<Output = Pin<Box<dyn Sink<T, Error = Error>>>> + 'a
    where
        T: Serialize + 'static;

    fn as_bincode_source<T>(
        &self,
        external_port_id: ExternalPortId,
    ) -> impl Future<Output = Pin<Box<dyn Stream<Item = T>>>> + 'a
    where
        T: DeserializeOwned + 'static;
}

/// A deployment backend that can run clusters whose member IDs have type `Id`.
/// Each backend's generated code works with particular ID types.
/// Hydro Deploy and the simulator use `u32`, Docker, ECS, and Maelstrom use `String`, and the
/// embedded backend accepts any type.
/// `with_cluster` requires this trait, so a mismatch is a compile error.
#[diagnostic::on_unimplemented(
    message = "this deployment backend does not identify cluster members with `{Id}`",
    note = "create the cluster with an identifier type the backend supports, for example `flow.cluster::<Tag, u32>()` for `u32`"
)]
pub trait SupportsMemberId<Id> {}
