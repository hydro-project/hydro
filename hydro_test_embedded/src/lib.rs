#[cfg(feature = "test_embedded")]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "generated code"
)]
#[allow(unused_imports, unused_qualifications, missing_docs, non_snake_case)]
pub mod embedded {
    include!(concat!(env!("OUT_DIR"), "/embedded.rs"));
}

/// Same program as [`embedded`], generated with
/// [`EmbeddedCodegenOptions::with_flame_attribution`](hydro_lang::compile::embedded::EmbeddedCodegenOptions::with_flame_attribution).
#[cfg(feature = "test_embedded")]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "generated code"
)]
#[allow(unused_imports, unused_qualifications, missing_docs, non_snake_case)]
pub mod embedded_flame_attribution {
    include!(concat!(env!("OUT_DIR"), "/embedded_flame_attribution.rs"));
}

#[cfg(feature = "test_embedded")]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "generated code"
)]
#[allow(unused_imports, unused_qualifications, missing_docs, non_snake_case)]
pub mod unordered_output {
    include!(concat!(env!("OUT_DIR"), "/unordered_output.rs"));
}

#[cfg(feature = "test_embedded")]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "generated code"
)]
#[allow(unused_imports, unused_qualifications, missing_docs, non_snake_case)]
pub mod at_least_once_input {
    include!(concat!(env!("OUT_DIR"), "/at_least_once_input.rs"));
}

#[cfg(feature = "test_embedded")]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "generated code"
)]
#[allow(unused_imports, unused_qualifications, missing_docs, non_snake_case)]
pub mod weak_stream_channel {
    include!(concat!(env!("OUT_DIR"), "/weak_stream_channel.rs"));
}

#[cfg(feature = "test_embedded")]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "generated code"
)]
#[allow(unused_imports, unused_qualifications, missing_docs, non_snake_case)]
pub mod weak_channel {
    include!(concat!(env!("OUT_DIR"), "/weak_channel.rs"));
}

#[cfg(feature = "test_embedded")]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "generated code"
)]
#[allow(unused_imports, unused_qualifications, missing_docs, non_snake_case)]
pub mod singleton_input {
    include!(concat!(env!("OUT_DIR"), "/singleton_input.rs"));
}

/// [`hydro_test::embedded::stream_client`], a host-driven state machine measured by
/// `benches/stream_client.rs`. Generated code is not clippy-clean
/// (<https://github.com/hydro-project/hydro/issues/3234>), so clippy is allowed on it as an
/// embedding application would have to.
#[cfg(feature = "test_embedded")]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "generated code"
)]
#[allow(
    unused_imports,
    unused_qualifications,
    missing_docs,
    non_snake_case,
    clippy::all,
    clippy::pedantic
)]
pub mod stream_client_embedded {
    include!(concat!(env!("OUT_DIR"), "/stream_client.rs"));
}

#[cfg(feature = "test_embedded")]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "generated code"
)]
#[allow(unused_imports, unused_qualifications, missing_docs, non_snake_case)]
pub mod singleton_only {
    include!(concat!(env!("OUT_DIR"), "/singleton_only.rs"));
}

#[cfg(feature = "test_embedded")]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "generated code"
)]
#[allow(unused_imports, unused_qualifications, missing_docs, non_snake_case)]
pub mod echo_network {
    include!(concat!(env!("OUT_DIR"), "/echo_network.rs"));
}

#[cfg(feature = "test_embedded")]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "generated code"
)]
#[allow(unused_imports, unused_qualifications, missing_docs, non_snake_case)]
pub mod echo_network_embedded {
    include!(concat!(env!("OUT_DIR"), "/echo_network_embedded.rs"));
}

#[cfg(feature = "test_embedded")]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "generated code"
)]
#[allow(unused_imports, unused_qualifications, missing_docs, non_snake_case)]
pub mod named_members {
    include!(concat!(env!("OUT_DIR"), "/named_members.rs"));
}

#[cfg(feature = "test_embedded")]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "generated code"
)]
#[allow(unused_imports, unused_qualifications, missing_docs, non_snake_case)]
pub mod o2m_broadcast {
    include!(concat!(env!("OUT_DIR"), "/o2m_broadcast.rs"));
}

#[cfg(feature = "test_embedded")]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "generated code"
)]
#[allow(unused_imports, unused_qualifications, missing_docs, non_snake_case)]
pub mod o2m_demux_embedded {
    include!(concat!(env!("OUT_DIR"), "/o2m_demux_embedded.rs"));
}

#[cfg(feature = "test_embedded")]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "generated code"
)]
#[allow(unused_imports, unused_qualifications, missing_docs, non_snake_case)]
pub mod self_id {
    include!(concat!(env!("OUT_DIR"), "/self_id.rs"));
}

#[cfg(feature = "test_embedded")]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "generated code"
)]
#[allow(unused_imports, unused_qualifications, missing_docs, non_snake_case)]
pub mod capitalize_sidecar {
    include!(concat!(env!("OUT_DIR"), "/capitalize_sidecar.rs"));
}

#[cfg(feature = "test_embedded")]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "generated code"
)]
#[allow(unused_imports, unused_qualifications, missing_docs, non_snake_case)]
pub mod m2o_send {
    include!(concat!(env!("OUT_DIR"), "/m2o_send.rs"));
}

#[cfg(feature = "test_embedded")]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "generated code"
)]
#[allow(unused_imports, unused_qualifications, missing_docs, non_snake_case)]
pub mod m2m_broadcast {
    include!(concat!(env!("OUT_DIR"), "/m2m_broadcast.rs"));
}

#[cfg(all(test, feature = "test_embedded"))]
mod tests {
    use dfir_rs::bytes::{Bytes, BytesMut};
    use dfir_rs::futures::stream;
    use hydro_lang::compile::embedded_runtime::{
        AcknowledgedBy, Acknowledgements, ChannelConfiguration, ConfiguredAs, EmbeddedInputChannel,
        EmbeddedNetworkInputChannel, EmbeddedNetworkOutputChannel, EmbeddedOutputChannel, Promises,
        SatisfiedBy,
    };
    use hydro_lang::live_collections::stream::{ExactlyOnce, TotalOrder};
    use hydro_lang::location::MembershipEvent;
    use hydro_lang::networking::{EMBEDDED, NetworkingConfig, TCP};
    use hydro_lang::prelude::manual_proof;

    /// Every stream input and channel in these tests is an in-memory list or queue, which keeps
    /// its order and delivers each element once, so it serves any `C` needing at most that.
    fn in_memory<C, S>(inner: S) -> EmbeddedInputChannel<C, S>
    where
        C: SatisfiedBy<TotalOrder, ExactlyOnce>,
    {
        EmbeddedInputChannel::new(
            inner,
            Promises::new()
                .total_order(manual_proof!(
                    /// An in-memory list or queue keeps the order of its elements.
                ))
                .exactly_once(manual_proof!(
                    /// An in-memory list or queue holds each element once.
                )),
        )
    }

    /// Every transport in these tests delivers from an in-memory queue, which keeps each
    /// sender's order and delivers each message once, so it serves the receiving end of any
    /// channel `C` with the network config `config` needing at most that.
    fn in_memory_receive<C, S, Tr, Ser, Name>(
        config: NetworkingConfig<Tr, Ser, Name>,
        inner: S,
    ) -> EmbeddedNetworkInputChannel<C, S>
    where
        C: ConfiguredAs<Tr, Ser> + SatisfiedBy<TotalOrder, ExactlyOnce>,
    {
        EmbeddedNetworkInputChannel::new(
            inner,
            ChannelConfiguration::new(config),
            Promises::new()
                .total_order(manual_proof!(
                    /// An in-memory queue keeps the order messages are sent in.
                ))
                .exactly_once(manual_proof!(
                    /// An in-memory queue never resends a message.
                )),
        )
    }

    /// Every transport in these tests forwards each message to an in-memory queue, and the
    /// dataflows send ordered, exactly-once streams, so this serves the sending end of any
    /// channel `C` with the network config `config` whose sent stream is ordered and exactly-once.
    fn in_memory_send<C, F, Tr, Ser, Name>(
        config: NetworkingConfig<Tr, Ser, Name>,
        inner: F,
    ) -> EmbeddedNetworkOutputChannel<C, F>
    where
        C: ConfiguredAs<Tr, Ser> + AcknowledgedBy<TotalOrder, ExactlyOnce>,
    {
        EmbeddedNetworkOutputChannel::new(
            inner,
            ChannelConfiguration::new(config),
            Acknowledgements::new(),
        )
    }

    /// Runs the generated `capitalize` dataflow from the given generated module and checks its
    /// output. The same Hydro program is generated into several modules with different codegen
    /// options (see `build.rs`), so this body is shared between them.
    macro_rules! check_capitalize {
        ($module:ident) => {{
            let input = stream::iter(vec![
                "hello".to_owned(),
                "world".to_owned(),
                "hydro".to_owned(),
            ]);
            let mut collected = vec![];
            let outputs = crate::$module::capitalize::EmbeddedOutputs {
                output: EmbeddedOutputChannel::new(
                    |s: String| collected.push(s),
                    Acknowledgements::new(),
                ),
            };
            let mut flow = crate::$module::capitalize(
                crate::$module::capitalize::EmbeddedInputs {
                    input: in_memory(input),
                },
                outputs,
            );
            flow.run_tick().await;
            drop(flow);
            assert_eq!(collected, vec!["HELLO", "WORLD", "HYDRO"]);
        }};
    }

    // --- capitalize (no networking) ---
    // Order: (inputs, outputs)
    #[tokio::test]
    async fn test_embedded_capitalize() {
        check_capitalize!(embedded);
    }

    // --- capitalize, generated with flame attribution wrappers ---
    // Same program as above, but exercises the per-operator wrapper codegen path
    // (`require_flame_attribution`), which the default `embedded` module does not emit.
    #[tokio::test]
    async fn test_embedded_capitalize_flame_attribution() {
        check_capitalize!(embedded_flame_attribution);
    }

    // --- capitalize_sidecar (the input goes out to a `sidecar_bidi` and comes back) ---
    #[tokio::test]
    async fn test_embedded_capitalize_sidecar() {
        let input = stream::iter(vec!["hello".to_owned(), "world".to_owned()]);
        let mut collected = vec![];
        let outputs = crate::capitalize_sidecar::capitalize::EmbeddedOutputs {
            output: EmbeddedOutputChannel::new(
                |s: String| collected.push(s),
                Acknowledgements::new(),
            ),
        };
        let mut flow = crate::capitalize_sidecar::capitalize(
            crate::capitalize_sidecar::capitalize::EmbeddedInputs {
                input: in_memory(input),
            },
            outputs,
        );
        flow.run_available_sync();
        drop(flow);
        assert_eq!(collected, vec!["HELLO", "WORLD"]);
    }

    // --- capitalize_unordered (an unordered output, no networking) ---
    // Order: (inputs, outputs)
    #[tokio::test]
    async fn test_embedded_unordered_output() {
        let input = stream::iter(vec![
            "hello".to_owned(),
            "world".to_owned(),
            "hydro".to_owned(),
        ]);
        let mut collected = vec![];
        let outputs = crate::unordered_output::capitalize_unordered::EmbeddedOutputs {
            output: EmbeddedOutputChannel::new(
                |s: String| collected.push(s),
                Acknowledgements::new().no_order().at_least_once(),
            ),
        };
        let mut flow = crate::unordered_output::capitalize_unordered(
            crate::unordered_output::capitalize_unordered::EmbeddedInputs {
                input: in_memory(input),
            },
            outputs,
        );
        flow.run_tick().await;
        drop(flow);
        // The output is unordered, so compare contents only.
        collected.sort();
        assert_eq!(collected, vec!["HELLO", "HYDRO", "WORLD"]);
    }

    // --- unique_names (a `NoOrder`, `AtLeastOnce` input, no networking) ---
    // Order: (inputs, outputs)
    #[tokio::test]
    async fn test_embedded_at_least_once_input() {
        // The host's transport delivered "hello" twice, and out of order, which a `NoOrder`,
        // `AtLeastOnce` input allows.
        let input = stream::iter(vec![
            "world".to_owned(),
            "hello".to_owned(),
            "hello".to_owned(),
        ]);
        let mut collected = vec![];
        let outputs = crate::at_least_once_input::unique_names::EmbeddedOutputs {
            output: EmbeddedOutputChannel::new(
                |s: String| collected.push(s),
                Acknowledgements::new().no_order(),
            ),
        };
        let mut flow = crate::at_least_once_input::unique_names(
            crate::at_least_once_input::unique_names::EmbeddedInputs {
                // The dataflow relies on nothing about this input, so no promises are needed.
                input: EmbeddedInputChannel::new(input, Promises::new()),
            },
            outputs,
        );
        flow.run_tick().await;
        drop(flow);
        // The output is unordered, so compare contents only.
        collected.sort();
        assert_eq!(collected, vec!["hello", "world"]);
    }

    // The tests below construct valid combinations of host code and channels, and check that
    // they compile.

    // The dataflow sends an unordered, at-least-once stream on `messages`, so its sending end
    // acknowledges that, and its receiving end needs no order or retries promises, even though
    // the channel is declared with no anomalies; a channel that does not drop messages loses
    // nothing, so it promises that.
    #[test]
    fn test_weak_stream_needs_no_channel_promises() {
        use crate::weak_stream_channel::{weak_stream_receiver, weak_stream_sender};

        let _net_out = weak_stream_sender::EmbeddedNetworkOut {
            messages: EmbeddedNetworkOutputChannel::new(
                |_: String| {},
                ChannelConfiguration::new(
                    EMBEDDED.never_reorders().never_duplicates().never_drops(),
                ),
                Acknowledgements::new().no_order().at_least_once(),
            ),
        };
        let _net_in = weak_stream_receiver::EmbeddedNetworkIn {
            messages: EmbeddedNetworkInputChannel::new(
                stream::empty::<String>(),
                ChannelConfiguration::new(
                    EMBEDDED.never_reorders().never_duplicates().never_drops(),
                ),
                Promises::new(),
            ),
        };
    }

    // `messages` is declared `may_duplicate().may_reorder()`, so its receiving end needs no order or
    // retries promises, even though the dataflow sends an ordered, exactly-once stream, which its
    // sending end acknowledges.
    #[test]
    fn test_weak_channel_needs_no_promises() {
        use crate::weak_channel::{weak_channel_receiver, weak_channel_sender};

        let _net_in = weak_channel_receiver::EmbeddedNetworkIn {
            messages: EmbeddedNetworkInputChannel::new(
                stream::empty::<String>(),
                ChannelConfiguration::new(EMBEDDED.may_reorder().may_duplicate().never_drops()),
                Promises::new(),
            ),
        };
        let _net_out = weak_channel_sender::EmbeddedNetworkOut {
            messages: EmbeddedNetworkOutputChannel::new(
                |_: String| {},
                ChannelConfiguration::new(EMBEDDED.may_reorder().may_duplicate().never_drops()),
                Acknowledgements::new(),
            ),
        };
    }

    // --- singleton_input (singleton + stream, no networking) ---
    // Order: (singleton_inputs, inputs, outputs)
    #[tokio::test]
    async fn test_embedded_singleton_input() {
        let names = stream::iter(vec!["Alice".to_owned(), "Bob".to_owned()]);
        let mut collected = vec![];
        let outputs = crate::singleton_input::prefix_names::EmbeddedOutputs {
            output: EmbeddedOutputChannel::new(
                |s: String| collected.push(s),
                Acknowledgements::new(),
            ),
        };
        let mut flow = crate::singleton_input::prefix_names(
            crate::singleton_input::prefix_names::EmbeddedInputs {
                names: in_memory(names),
                prefix: "Hello".to_owned(),
            },
            outputs,
        );
        flow.run_tick().await;
        drop(flow);
        assert_eq!(collected, vec!["Hello Alice", "Hello Bob"]);
    }

    // A function whose only input is a singleton has no generic parameters.
    #[tokio::test]
    async fn test_embedded_singleton_only() {
        let mut flow = crate::singleton_only::consume_greeting(
            crate::singleton_only::consume_greeting::EmbeddedInputs {
                greeting: "hello".to_owned(),
            },
        );
        flow.run_tick().await;
    }

    // --- echo_network (o2o) ---
    // sender order: (inputs, network_out)
    // receiver order: (outputs, network_in)
    #[tokio::test]
    async fn test_echo_network() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Bytes>();

        // Sender: (input, net_out)
        let input = stream::iter(vec!["hello".to_owned(), "world".to_owned()]);
        let net_out = crate::echo_network::echo_sender::EmbeddedNetworkOut {
            messages: in_memory_send(TCP.fail_stop().bincode(), move |bytes: Bytes| {
                tx.send(bytes).unwrap();
            }),
        };
        let mut flow_sender = crate::echo_network::echo_sender(
            crate::echo_network::echo_sender::EmbeddedInputs {
                input: in_memory(input),
            },
            net_out,
        );
        flow_sender.run_tick().await;
        drop(flow_sender);

        let mut bytes_vec = vec![];
        while let Ok(b) = rx.try_recv() {
            bytes_vec.push(Ok(BytesMut::from(b.as_ref())));
        }
        assert_eq!(bytes_vec.len(), 2);

        // Receiver: (outputs, network_in)
        let net_in = crate::echo_network::echo_receiver::EmbeddedNetworkIn {
            messages: in_memory_receive(TCP.fail_stop().bincode(), stream::iter(bytes_vec)),
        };
        let mut received = vec![];
        let outputs = crate::echo_network::echo_receiver::EmbeddedOutputs {
            output: EmbeddedOutputChannel::new(
                |s: String| received.push(s),
                Acknowledgements::new(),
            ),
        };
        let mut flow_receiver = crate::echo_network::echo_receiver(outputs, net_in);
        flow_receiver.run_tick().await;
        drop(flow_receiver);
        assert_eq!(received, vec!["HELLO", "WORLD"]);
    }

    // --- echo_network_embedded (o2o, an `EMBEDDED` channel) ---
    // Unlike `echo_network`, the network channel exposes the raw `String` payload (not `Bytes`),
    // so serialization is performed by the surrounding (test) code.
    #[tokio::test]
    async fn test_echo_network_embedded() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();

        // Sender: `messages` is now `FnMut(String)` (the raw payload, not `Bytes`).
        let input = stream::iter(vec!["hello".to_owned(), "world".to_owned()]);
        let net_out = crate::echo_network_embedded::echo_sender::EmbeddedNetworkOut {
            messages: in_memory_send(
                EMBEDDED.never_reorders().never_duplicates().never_drops(),
                move |s: String| {
                    tx.send(s).unwrap();
                },
            ),
        };
        let mut flow_sender = crate::echo_network_embedded::echo_sender(
            crate::echo_network_embedded::echo_sender::EmbeddedInputs {
                input: in_memory(input),
            },
            net_out,
        );
        flow_sender.run_tick().await;
        drop(flow_sender);

        // The transport delivers raw `String`s (an `EMBEDDED` channel has no transport `Result`).
        let mut msgs: Vec<String> = vec![];
        while let Ok(s) = rx.try_recv() {
            msgs.push(s);
        }
        assert_eq!(msgs.len(), 2);

        // Receiver: `messages` is now `Stream<Item = String>` (the raw payload).
        let net_in = crate::echo_network_embedded::echo_receiver::EmbeddedNetworkIn {
            messages: in_memory_receive(
                EMBEDDED.never_reorders().never_duplicates().never_drops(),
                stream::iter(msgs),
            ),
        };
        let mut received = vec![];
        let outputs = crate::echo_network_embedded::echo_receiver::EmbeddedOutputs {
            output: EmbeddedOutputChannel::new(
                |s: String| received.push(s),
                Acknowledgements::new(),
            ),
        };
        let mut flow_receiver = crate::echo_network_embedded::echo_receiver(outputs, net_in);
        flow_receiver.run_tick().await;
        drop(flow_receiver);
        assert_eq!(received, vec!["HELLO", "WORLD"]);
    }

    // --- o2m_broadcast (process -> cluster) ---
    // sender (process): (membership, inputs, network_out)
    // receiver (cluster): (outputs, network_in)
    #[tokio::test]
    async fn test_o2m_broadcast() {
        let member_id = 0u32;
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(u32, Bytes)>();

        // Sender (process): (membership, input, net_out)
        let input = stream::iter(vec!["hello".to_owned(), "world".to_owned()]);
        let membership = crate::o2m_broadcast::o2m_sender::EmbeddedMembershipStreams {
            o2m_receiver: in_memory(stream::iter(vec![(member_id, MembershipEvent::Joined)])),
        };
        let net_out = crate::o2m_broadcast::o2m_sender::EmbeddedNetworkOut {
            o2m_data: in_memory_send(TCP.fail_stop().bincode(), move |item: (u32, Bytes)| {
                tx.send(item).unwrap();
            }),
        };
        let mut flow_sender = crate::o2m_broadcast::o2m_sender(
            membership,
            crate::o2m_broadcast::o2m_sender::EmbeddedInputs {
                input: in_memory(input),
            },
            net_out,
        );
        flow_sender.run_tick().await;
        drop(flow_sender);

        let mut tagged_bytes = vec![];
        while let Ok((id, b)) = rx.try_recv() {
            assert_eq!(id, member_id);
            tagged_bytes.push(Ok(BytesMut::from(b.as_ref())));
        }
        assert_eq!(tagged_bytes.len(), 2);

        // Receiver (cluster): (outputs, network_in)
        let net_in = crate::o2m_broadcast::o2m_receiver::EmbeddedNetworkIn {
            o2m_data: in_memory_receive(TCP.fail_stop().bincode(), stream::iter(tagged_bytes)),
        };
        let mut received = vec![];
        let outputs = crate::o2m_broadcast::o2m_receiver::EmbeddedOutputs {
            output: EmbeddedOutputChannel::new(
                |s: String| received.push(s),
                Acknowledgements::new(),
            ),
        };
        let mut flow_receiver = crate::o2m_broadcast::o2m_receiver(outputs, net_in);
        flow_receiver.run_tick().await;
        drop(flow_receiver);
        assert_eq!(received, vec!["HELLO", "WORLD"]);
    }

    // --- named_members (process -> cluster broadcast; the host names members with strings) ---
    // The generated functions take the host's own identifier type, `String`, for the self ID,
    // the membership stream, and the destination tag on the sending end.
    #[tokio::test]
    async fn test_named_members_use_the_hosts_ids() {
        let members = ["alpha".to_owned(), "beta".to_owned()];
        let mut sent: Vec<(String, String)> = vec![];

        let membership = crate::named_members::named_sender::EmbeddedMembershipStreams {
            named_receiver: in_memory(stream::iter(
                members
                    .clone()
                    .map(|member| (member, MembershipEvent::Joined)),
            )),
        };
        let net_out = crate::named_members::named_sender::EmbeddedNetworkOut {
            to_members: in_memory_send(
                EMBEDDED.never_reorders().never_duplicates().never_drops(),
                |item: (String, String)| sent.push(item),
            ),
        };
        let mut flow_sender = crate::named_members::named_sender(
            membership,
            crate::named_members::named_sender::EmbeddedInputs {
                input: in_memory(stream::iter(vec!["hi".to_owned()])),
            },
            net_out,
        );
        flow_sender.run_tick().await;
        drop(flow_sender);
        sent.sort();
        assert_eq!(
            sent,
            members.clone().map(|member| (member, "hi".to_owned()))
        );

        for member in &members {
            let net_in = crate::named_members::named_receiver::EmbeddedNetworkIn {
                to_members: in_memory_receive(
                    EMBEDDED.never_reorders().never_duplicates().never_drops(),
                    stream::iter(vec!["hi".to_owned()]),
                ),
            };
            let mut received = vec![];
            let outputs = crate::named_members::named_receiver::EmbeddedOutputs {
                output: EmbeddedOutputChannel::new(
                    |s: String| received.push(s),
                    Acknowledgements::new(),
                ),
            };
            let mut flow_receiver =
                crate::named_members::named_receiver(member.clone(), outputs, net_in);
            flow_receiver.run_tick().await;
            drop(flow_receiver);
            let tag = std::any::type_name::<hydro_test::embedded::named_members::Dst>();
            assert_eq!(
                received,
                vec![format!("MemberId::<{tag}>({member:?}) got hi")]
            );
        }
    }

    // --- o2m_demux_embedded (process -> cluster demux, an `EMBEDDED` channel) ---
    // The payload type has no serde derives; the embedded channel moves it in-process
    // (regression test for hydro-project/hydro#3158).
    // sender (process): (inputs, network_out)
    // receiver (cluster): (outputs, network_in)
    #[tokio::test]
    async fn test_o2m_demux_embedded() {
        use hydro_test::embedded::o2m_demux_embedded::OpaquePayload;

        let member_id = 0u32;
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(u32, OpaquePayload)>();

        // Sender (process): (input, net_out); the channel carries the raw payload (not `Bytes`).
        let input = stream::iter(vec!["hello".to_owned(), "world".to_owned()]);
        let net_out = crate::o2m_demux_embedded::o2m_demux_sender::EmbeddedNetworkOut {
            demux_data: in_memory_send(
                EMBEDDED.never_reorders().never_duplicates().never_drops(),
                move |item: (u32, OpaquePayload)| {
                    tx.send(item).unwrap();
                },
            ),
        };
        let mut flow_sender = crate::o2m_demux_embedded::o2m_demux_sender(
            crate::o2m_demux_embedded::o2m_demux_sender::EmbeddedInputs {
                input: in_memory(input),
            },
            net_out,
        );
        flow_sender.run_tick().await;
        drop(flow_sender);

        let mut payloads = vec![];
        while let Ok((id, payload)) = rx.try_recv() {
            assert_eq!(id, member_id);
            payloads.push(payload);
        }
        assert_eq!(payloads.len(), 2);

        // Receiver (cluster): (outputs, network_in); raw payloads, no deserialization.
        let net_in = crate::o2m_demux_embedded::o2m_demux_receiver::EmbeddedNetworkIn {
            demux_data: in_memory_receive(
                EMBEDDED.never_reorders().never_duplicates().never_drops(),
                stream::iter(payloads),
            ),
        };
        let mut received = vec![];
        let outputs = crate::o2m_demux_embedded::o2m_demux_receiver::EmbeddedOutputs {
            output: EmbeddedOutputChannel::new(
                |s: String| received.push(s),
                Acknowledgements::new(),
            ),
        };
        let mut flow_receiver = crate::o2m_demux_embedded::o2m_demux_receiver(outputs, net_in);
        flow_receiver.run_tick().await;
        drop(flow_receiver);
        assert_eq!(received, vec!["HELLO", "WORLD"]);
    }

    // --- self_id (a cluster that reads its own member ID) ---
    // Order: (self_id, inputs, outputs)
    #[tokio::test]
    async fn test_self_id() {
        let member_id: u32 = 7;
        let mut received = vec![];
        let outputs = crate::self_id::self_id_member::EmbeddedOutputs {
            output: EmbeddedOutputChannel::new(
                |tagged| received.push(tagged),
                Acknowledgements::new(),
            ),
        };
        let mut flow = crate::self_id::self_id_member(
            member_id,
            crate::self_id::self_id_member::EmbeddedInputs {
                input: in_memory(stream::iter(vec!["hello".to_owned()])),
            },
            outputs,
        );
        flow.run_tick().await;
        drop(flow);
        assert_eq!(received.len(), 1);
        assert_eq!(received[0].0.get_raw_id(), 7);
        assert_eq!(received[0].1, "hello");
    }

    // --- m2o_send (cluster -> process) ---
    // sender (cluster): (inputs, network_out)
    // receiver (process): (outputs, network_in)
    #[tokio::test]
    async fn test_m2o_send() {
        let member_id = 42u32;
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Bytes>();

        // Sender (cluster): (input, net_out)
        let input = stream::iter(vec!["foo".to_owned(), "bar".to_owned()]);
        let net_out = crate::m2o_send::m2o_sender::EmbeddedNetworkOut {
            m2o_data: in_memory_send(TCP.fail_stop().bincode(), move |bytes: Bytes| {
                tx.send(bytes).unwrap();
            }),
        };
        let mut flow_sender = crate::m2o_send::m2o_sender(
            crate::m2o_send::m2o_sender::EmbeddedInputs {
                input: in_memory(input),
            },
            net_out,
        );
        flow_sender.run_tick().await;
        drop(flow_sender);

        let mut tagged_bytes = vec![];
        // Wrap as tagged (simulating transport tagging by member id)
        while let Ok(b) = rx.try_recv() {
            tagged_bytes.push(Ok((member_id, BytesMut::from(b.as_ref()))));
        }
        assert_eq!(tagged_bytes.len(), 2);

        // Receiver (process): (outputs, network_in)
        let net_in = crate::m2o_send::m2o_receiver::EmbeddedNetworkIn {
            m2o_data: in_memory_receive(TCP.fail_stop().bincode(), stream::iter(tagged_bytes)),
        };
        let mut received = vec![];
        let outputs = crate::m2o_send::m2o_receiver::EmbeddedOutputs {
            output: EmbeddedOutputChannel::new(
                |s| received.push(s),
                Acknowledgements::new().no_order(),
            ),
        };
        let mut flow_receiver = crate::m2o_send::m2o_receiver(outputs, net_in);
        flow_receiver.run_tick().await;
        drop(flow_receiver);
        assert_eq!(received.len(), 2);
        // Values are uppercased; entries() gives (MemberId, String)
        assert_eq!(received[0].1, "FOO");
        assert_eq!(received[1].1, "BAR");
    }

    // --- m2m_broadcast (cluster -> cluster) ---
    // sender (cluster): (membership, inputs, network_out)
    // receiver (cluster): (outputs, network_in)
    #[tokio::test]
    async fn test_m2m_broadcast() {
        let src_id = 0u32;
        let dst_id = 0u32;
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(u32, Bytes)>();

        // Sender (cluster): (membership, input, net_out)
        let input = stream::iter(vec!["ping".to_owned()]);
        let membership = crate::m2m_broadcast::m2m_sender::EmbeddedMembershipStreams {
            m2m_receiver: in_memory(stream::iter(vec![(dst_id, MembershipEvent::Joined)])),
        };
        let net_out = crate::m2m_broadcast::m2m_sender::EmbeddedNetworkOut {
            m2m_data: in_memory_send(TCP.fail_stop().bincode(), move |item: (u32, Bytes)| {
                tx.send(item).unwrap();
            }),
        };
        let mut flow_sender = crate::m2m_broadcast::m2m_sender(
            membership,
            crate::m2m_broadcast::m2m_sender::EmbeddedInputs {
                input: in_memory(input),
            },
            net_out,
        );
        flow_sender.run_tick().await;
        drop(flow_sender);

        let mut tagged_bytes = vec![];
        while let Ok((id, b)) = rx.try_recv() {
            assert_eq!(id, dst_id);
            tagged_bytes.push(Ok((src_id, BytesMut::from(b.as_ref()))));
        }
        assert_eq!(tagged_bytes.len(), 1);

        // Receiver (cluster): (outputs, network_in)
        let net_in = crate::m2m_broadcast::m2m_receiver::EmbeddedNetworkIn {
            m2m_data: in_memory_receive(TCP.fail_stop().bincode(), stream::iter(tagged_bytes)),
        };
        let mut received = vec![];
        let outputs = crate::m2m_broadcast::m2m_receiver::EmbeddedOutputs {
            output: EmbeddedOutputChannel::new(
                |s| received.push(s),
                Acknowledgements::new().no_order(),
            ),
        };
        let mut flow_receiver = crate::m2m_broadcast::m2m_receiver(outputs, net_in);
        flow_receiver.run_tick().await;
        drop(flow_receiver);
        assert_eq!(received.len(), 1);
        assert_eq!(received[0].1, "PING");
    }

    // --- issue #3232: a long-lived graph owned by a struct, with a nameable type ---
    // The embedder keeps the generated graph in a struct next to the callbacks it drives,
    // creates it lazily, and polls it from a method. No `unsafe`, no `'static` casts, no
    // bespoke one-method trait: `Dfir::into_erased_sync()` yields the nameable `DfirErasedSync<M>`.
    #[test]
    fn test_long_lived_graph_in_struct_issue_3232() {
        use std::cell::RefCell;
        use std::rc::Rc;

        use dfir_rs::scheduled::context::DfirErasedSync;

        struct Node {
            /// Shared with the output callback captured inside the graph.
            received: Rc<
                RefCell<
                    Vec<(
                        hydro_lang::location::MemberId<hydro_test::embedded::self_id::Members, u32>,
                        String,
                    )>,
                >,
            >,
            /// Created lazily; the metrics typestate is `()` since no sidecar is configured.
            graph: Option<DfirErasedSync<()>>,
        }

        impl Node {
            fn new() -> Self {
                Self {
                    received: Rc::default(),
                    graph: None,
                }
            }

            fn poll(&mut self) {
                let received = Rc::clone(&self.received);
                let graph = self.graph.get_or_insert_with(|| {
                    let outputs = crate::self_id::self_id_member::EmbeddedOutputs {
                        output: EmbeddedOutputChannel::new(
                            // `'static` callback: owns an `Rc`, borrows nothing from `Node`.
                            move |tagged| received.borrow_mut().push(tagged),
                            Acknowledgements::new(),
                        ),
                    };
                    crate::self_id::self_id_member(
                        7u32,
                        crate::self_id::self_id_member::EmbeddedInputs {
                            input: in_memory(stream::iter(vec!["hello".to_owned()])),
                        },
                        outputs,
                    )
                    .into_erased_sync()
                });
                graph.run_available_sync();
            }
        }

        // The graph outlives the stack frame that created it.
        let mut node = Node::new();
        node.poll();
        let node = Box::new(node);
        let node: Box<dyn std::any::Any> = node; // `'static` required here.
        let node = node.downcast::<Node>().unwrap();
        let received = node.received.borrow();
        assert_eq!(received.len(), 1);
        assert_eq!(received[0].0.get_raw_id(), 7);
        assert_eq!(received[0].1, "hello");
    }

    // --- stream_client (cluster <-> cluster; a host-driven state machine, see
    // `benches/stream_client.rs` for the host) ---
    // The host pushes one item at a time and runs the graph synchronously after each, as the
    // bench does: an `Open` on the first tick, the server's acceptance, data on the stream, then an
    // `Ack` once the host is half a window past the acceptance.
    #[test]
    fn test_stream_client() {
        use std::cell::RefCell;
        use std::rc::Rc;

        use hydro_test::embedded::stream_client::{
            ClientConfig, Control, Data, Decision, HostTick,
        };

        const SERVER: u32 = 7;
        let config = ClientConfig {
            window: 256,
            keepalive: 100,
        };

        let ticks = Rc::new(RefCell::new(std::collections::VecDeque::<HostTick>::new()));
        let control = Rc::new(RefCell::new(
            std::collections::VecDeque::<(u32, Control)>::new(),
        ));
        let data = Rc::new(RefCell::new(
            std::collections::VecDeque::<(u32, Data)>::new(),
        ));
        let accepted = Rc::new(RefCell::new(Vec::<Data>::new()));
        let decisions = Rc::new(RefCell::new(Vec::<(u32, Decision)>::new()));

        /// Pulls from a shared queue; `Pending` only ends this tick's pull.
        fn queue<T>(
            queue: Rc<RefCell<std::collections::VecDeque<T>>>,
        ) -> impl dfir_rs::futures::Stream<Item = T> + 'static
        where
            T: 'static,
        {
            stream::poll_fn(move |_| match queue.borrow_mut().pop_front() {
                Some(item) => std::task::Poll::Ready(Some(item)),
                None => std::task::Poll::Pending,
            })
        }

        let (accepted_sink, decision_sink) = (Rc::clone(&accepted), Rc::clone(&decisions));
        let mut graph = crate::stream_client_embedded::stream_client(
            crate::stream_client_embedded::stream_client::EmbeddedInputs {
                ticks: in_memory(queue(Rc::clone(&ticks))),
                config,
            },
            crate::stream_client_embedded::stream_client::EmbeddedOutputs {
                accepted: EmbeddedOutputChannel::new(
                    move |item| accepted_sink.borrow_mut().push(item),
                    Acknowledgements::new().no_order(),
                ),
            },
            crate::stream_client_embedded::stream_client::EmbeddedNetworkIn {
                control: EmbeddedNetworkInputChannel::new(
                    queue(Rc::clone(&control)),
                    ChannelConfiguration::new(
                        EMBEDDED.may_reorder().may_duplicate().may_delay_forever(),
                    ),
                    Promises::new(),
                ),
                data: EmbeddedNetworkInputChannel::new(
                    queue(Rc::clone(&data)),
                    ChannelConfiguration::new(
                        EMBEDDED.may_reorder().may_duplicate().may_delay_forever(),
                    ),
                    Promises::new(),
                ),
            },
            crate::stream_client_embedded::stream_client::EmbeddedNetworkOut {
                decisions: EmbeddedNetworkOutputChannel::new(
                    move |item| decision_sink.borrow_mut().push(item),
                    ChannelConfiguration::new(
                        EMBEDDED.may_reorder().may_duplicate().may_delay_forever(),
                    ),
                    Acknowledgements::new(),
                ),
            },
        )
        .into_erased_sync();

        let tick = |now: u64, next_seq: u64, open_to: Option<u32>| HostTick {
            now,
            next_seq,
            open_to,
        };
        let record = |first_seq: u64| Data {
            stream: 1,
            first_seq,
            count: 15,
            payload: [1, 2],
        };

        // A tick that asks for a stream opens one.
        ticks.borrow_mut().push_back(tick(0, 1_000, Some(SERVER)));
        graph.run_available_sync();
        assert_eq!(
            decisions.borrow_mut().drain(..).collect::<Vec<_>>(),
            vec![(
                SERVER,
                Decision::Open {
                    stream: 1,
                    start: 1_000
                }
            )]
        );

        // Data before the acceptance is not on an open stream, so it is dropped.
        data.borrow_mut().push_back((SERVER, record(1_000)));
        graph.run_available_sync();
        assert!(accepted.borrow().is_empty());

        // The acceptance opens the stream; data is now accepted, and a duplicate is accepted again.
        control.borrow_mut().push_back((
            SERVER,
            Control {
                stream: 1,
                start: 1_000,
                accepted: true,
            },
        ));
        graph.run_available_sync();
        data.borrow_mut().push_back((SERVER, record(1_000)));
        graph.run_available_sync();
        data.borrow_mut().push_back((SERVER, record(1_000)));
        graph.run_available_sync();
        assert_eq!(
            accepted.borrow_mut().drain(..).collect::<Vec<_>>(),
            vec![record(1_000), record(1_000)]
        );

        // No progress, no timer: nothing to send. Half a window of progress: an `Ack`.
        ticks.borrow_mut().push_back(tick(1, 1_000, None));
        graph.run_available_sync();
        assert!(decisions.borrow().is_empty());
        ticks
            .borrow_mut()
            .push_back(tick(2, 1_000 + config.window / 2, None));
        graph.run_available_sync();
        assert_eq!(
            decisions.borrow_mut().drain(..).collect::<Vec<_>>(),
            vec![(
                SERVER,
                Decision::Ack {
                    stream: 1,
                    up_to: 1_000 + config.window / 2
                }
            )]
        );
    }
}
