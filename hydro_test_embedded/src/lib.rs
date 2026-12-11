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
    use dfir_rs::bytes::Bytes;
    use hydro_lang::compile::embedded_runtime::{
        AcknowledgedBy, Acknowledgements, ChannelConfiguration, ConfiguredAs, EmbeddedInputChannel,
        EmbeddedNetworkInputChannel, EmbeddedNetworkOutputChannel, EmbeddedOutputChannel, Promises,
        SatisfiedBy,
    };
    use hydro_lang::live_collections::stream::{ExactlyOnce, TotalOrder};
    use hydro_lang::location::MembershipEvent;
    use hydro_lang::networking::{EMBEDDED, NetworkingConfig, TCP};
    use hydro_lang::prelude::manual_proof;

    /// Every stream input in these tests is an in-memory list, which keeps its order and holds
    /// each element once, so it serves any `C` needing at most that.
    fn in_memory<C, T>(items: Vec<T>) -> EmbeddedInputChannel<C, Vec<T>>
    where
        C: SatisfiedBy<TotalOrder, ExactlyOnce>,
    {
        EmbeddedInputChannel::new(
            items,
            Promises::new()
                .total_order(manual_proof!(
                    /// An in-memory list keeps the order of its elements.
                ))
                .exactly_once(manual_proof!(
                    /// An in-memory list holds each element once.
                )),
        )
    }

    /// Every transport in these tests moves messages between in-memory lists, which keeps each
    /// sender's order and delivers each message once, so it serves the receiving end of any
    /// channel `C` with the network config `config` needing at most that.
    fn in_memory_receive<C, T, Tr, Ser, Name>(
        config: NetworkingConfig<Tr, Ser, Name>,
    ) -> EmbeddedNetworkInputChannel<C, Vec<T>>
    where
        C: ConfiguredAs<Tr, Ser> + SatisfiedBy<TotalOrder, ExactlyOnce>,
    {
        EmbeddedNetworkInputChannel::new(
            Vec::new(),
            ChannelConfiguration::new(config),
            Promises::new()
                .total_order(manual_proof!(
                    /// An in-memory list keeps the order messages are sent in.
                ))
                .exactly_once(manual_proof!(
                    /// Messages are moved out of the sender's list, so none is delivered twice.
                )),
        )
    }

    /// The sending end of a channel `C` with the network config `config` whose sent stream is
    /// ordered and exactly-once, as every dataflow in these tests sends.
    fn in_memory_send<C, T, Tr, Ser, Name>(
        config: NetworkingConfig<Tr, Ser, Name>,
    ) -> EmbeddedNetworkOutputChannel<C, Vec<T>>
    where
        C: ConfiguredAs<Tr, Ser> + AcknowledgedBy<TotalOrder, ExactlyOnce>,
    {
        EmbeddedNetworkOutputChannel::new(
            Vec::new(),
            ChannelConfiguration::new(config),
            Acknowledgements::new(),
        )
    }

    /// An empty output buffer for an output `C` that is ordered and exactly-once.
    fn collect<C, T>() -> EmbeddedOutputChannel<C, Vec<T>>
    where
        C: AcknowledgedBy<TotalOrder, ExactlyOnce>,
    {
        EmbeddedOutputChannel::new(Vec::new(), Acknowledgements::new())
    }

    /// Runs the generated `capitalize` dataflow from the given generated module and checks its
    /// output. The same Hydro program is generated into several modules with different codegen
    /// options (see `build.rs`), so this body is shared between them.
    macro_rules! check_capitalize {
        ($module:ident) => {{
            use crate::$module::capitalize;

            let mut flow = capitalize(capitalize::EmbeddedIo {
                in_input: in_memory(vec![
                    "hello".to_owned(),
                    "world".to_owned(),
                    "hydro".to_owned(),
                ]),
                out_output: collect(),
            });
            flow.run_tick_sync();
            assert!(flow.io().in_input.is_empty(), "the tick drains its input");
            assert_eq!(*flow.io().out_output, ["HELLO", "WORLD", "HYDRO"]);

            // The dataflow keeps running on the same I/O struct: the host fills its inputs and
            // drains its outputs between ticks.
            flow.io_mut().out_output.clear();
            flow.io_mut().in_input.push("again".to_owned());
            flow.run_tick_sync();
            assert_eq!(*flow.io().out_output, ["AGAIN"]);

            // A tick with no new input outputs nothing.
            flow.io_mut().out_output.clear();
            flow.run_tick_sync();
            assert!(flow.io().out_output.is_empty());
        }};
    }

    // --- capitalize (no networking) ---
    #[test]
    fn test_embedded_capitalize() {
        check_capitalize!(embedded);
    }

    // --- capitalize, generated with flame attribution wrappers ---
    // Same program as above, but exercises the per-operator wrapper codegen path
    // (`require_flame_attribution`), which the default `embedded` module does not emit.
    #[test]
    fn test_embedded_capitalize_flame_attribution() {
        check_capitalize!(embedded_flame_attribution);
    }

    // The async runners drive the same dataflow (its tick is synchronous underneath).
    #[tokio::test]
    async fn test_embedded_capitalize_async_runner() {
        use crate::embedded::capitalize;

        let mut flow = capitalize(capitalize::EmbeddedIo {
            in_input: in_memory(vec!["hello".to_owned()]),
            out_output: collect(),
        });
        flow.run_tick().await;
        assert_eq!(*flow.io().out_output, ["HELLO"]);
    }

    // --- capitalize_unordered (an unordered output, no networking) ---
    #[test]
    fn test_embedded_unordered_output() {
        use crate::unordered_output::capitalize_unordered;

        let mut flow = capitalize_unordered(capitalize_unordered::EmbeddedIo {
            in_input: in_memory(vec![
                "hello".to_owned(),
                "world".to_owned(),
                "hydro".to_owned(),
            ]),
            out_output: EmbeddedOutputChannel::new(
                Vec::new(),
                Acknowledgements::new().no_order().at_least_once(),
            ),
        });
        flow.run_tick_sync();
        // The output is unordered, so compare contents only.
        let mut collected = std::mem::take(&mut *flow.io_mut().out_output);
        collected.sort();
        assert_eq!(collected, ["HELLO", "HYDRO", "WORLD"]);
    }

    // --- unique_names (a `NoOrder`, `AtLeastOnce` input, no networking) ---
    #[test]
    fn test_embedded_at_least_once_input() {
        use crate::at_least_once_input::unique_names;

        let mut flow = unique_names(unique_names::EmbeddedIo {
            // The host's transport delivered "hello" twice, and out of order, which a `NoOrder`,
            // `AtLeastOnce` input allows. The dataflow relies on nothing about this input, so no
            // promises are needed.
            in_input: EmbeddedInputChannel::new(
                vec!["world".to_owned(), "hello".to_owned(), "hello".to_owned()],
                Promises::new(),
            ),
            out_output: EmbeddedOutputChannel::new(Vec::new(), Acknowledgements::new().no_order()),
        });
        flow.run_tick_sync();
        // The output is unordered, so compare contents only.
        let mut collected = std::mem::take(&mut *flow.io_mut().out_output);
        collected.sort();
        assert_eq!(collected, ["hello", "world"]);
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

        let _sender = weak_stream_sender(weak_stream_sender::EmbeddedIo {
            in_input: EmbeddedInputChannel::new(Vec::new(), Promises::new()),
            net_out_messages: EmbeddedNetworkOutputChannel::new(
                Vec::new(),
                ChannelConfiguration::new(
                    EMBEDDED.never_reorders().never_duplicates().never_drops(),
                ),
                Acknowledgements::new().no_order().at_least_once(),
            ),
        });
        let _receiver = weak_stream_receiver(weak_stream_receiver::EmbeddedIo {
            net_in_messages: EmbeddedNetworkInputChannel::new(
                Vec::new(),
                ChannelConfiguration::new(
                    EMBEDDED.never_reorders().never_duplicates().never_drops(),
                ),
                Promises::new(),
            ),
            out_output: EmbeddedOutputChannel::new(
                Vec::new(),
                Acknowledgements::new().no_order().at_least_once(),
            ),
        });
    }

    // `messages` is declared `may_duplicate().may_reorder()`, so its receiving end needs no order or
    // retries promises, even though the dataflow sends an ordered, exactly-once stream, which its
    // sending end acknowledges.
    #[test]
    fn test_weak_channel_needs_no_promises() {
        use crate::weak_channel::{weak_channel_receiver, weak_channel_sender};

        let _receiver = weak_channel_receiver(weak_channel_receiver::EmbeddedIo {
            net_in_messages: EmbeddedNetworkInputChannel::new(
                Vec::new(),
                ChannelConfiguration::new(EMBEDDED.may_reorder().may_duplicate().never_drops()),
                Promises::new(),
            ),
            out_output: EmbeddedOutputChannel::new(
                Vec::new(),
                Acknowledgements::new().no_order().at_least_once(),
            ),
        });
        let _sender = weak_channel_sender(weak_channel_sender::EmbeddedIo {
            in_input: in_memory(Vec::new()),
            net_out_messages: EmbeddedNetworkOutputChannel::new(
                Vec::new(),
                ChannelConfiguration::new(EMBEDDED.may_reorder().may_duplicate().never_drops()),
                Acknowledgements::new(),
            ),
        });
    }

    // --- singleton_input (singleton + stream, no networking) ---
    #[test]
    fn test_embedded_singleton_input() {
        use crate::singleton_input::prefix_names;

        let mut flow = prefix_names(
            prefix_names::EmbeddedSingletons {
                prefix: "Hello".to_owned(),
            },
            prefix_names::EmbeddedIo {
                in_names: in_memory(vec!["Alice".to_owned(), "Bob".to_owned()]),
                out_output: collect(),
            },
        );
        flow.run_tick_sync();
        assert_eq!(*flow.io().out_output, ["Hello Alice", "Hello Bob"]);
    }

    // A location whose only input is a singleton has an empty I/O struct.
    #[test]
    fn test_embedded_singleton_only() {
        use crate::singleton_only::consume_greeting;

        let mut flow = consume_greeting(
            consume_greeting::EmbeddedSingletons {
                greeting: "hello".to_owned(),
            },
            consume_greeting::EmbeddedIo {},
        );
        flow.run_tick_sync();
    }

    // --- echo_network (o2o) ---
    #[test]
    fn test_echo_network() {
        use crate::echo_network::{echo_receiver, echo_sender};

        let mut sender = echo_sender(echo_sender::EmbeddedIo {
            in_input: in_memory(vec!["hello".to_owned(), "world".to_owned()]),
            net_out_messages: in_memory_send(TCP.fail_stop().bincode()),
        });
        let mut receiver = echo_receiver(echo_receiver::EmbeddedIo {
            net_in_messages: in_memory_receive(TCP.fail_stop().bincode()),
            out_output: collect(),
        });

        sender.run_tick_sync();
        let sent: &Vec<Bytes> = &sender.io().net_out_messages;
        assert_eq!(sent.len(), 2);

        // Both ends of a bincode channel are `Vec<Bytes>`, so the host delivers the messages by
        // swapping the sender's buffer with the receiver's (empty) one.
        std::mem::swap(
            &mut *sender.io_mut().net_out_messages,
            &mut *receiver.io_mut().net_in_messages,
        );
        receiver.run_tick_sync();
        assert!(receiver.io().net_in_messages.is_empty());
        assert_eq!(*receiver.io().out_output, ["HELLO", "WORLD"]);
    }

    // --- echo_network_embedded (o2o, an `EMBEDDED` channel) ---
    // Unlike `echo_network`, the network channel exposes the raw `String` payload (not `Bytes`),
    // so serialization is performed by the surrounding (test) code.
    #[test]
    fn test_echo_network_embedded() {
        use crate::echo_network_embedded::{echo_receiver, echo_sender};

        let config = || EMBEDDED.never_reorders().never_duplicates().never_drops();
        let mut sender = echo_sender(echo_sender::EmbeddedIo {
            in_input: in_memory(vec!["hello".to_owned(), "world".to_owned()]),
            net_out_messages: in_memory_send(config()),
        });
        let mut receiver = echo_receiver(echo_receiver::EmbeddedIo {
            net_in_messages: in_memory_receive(config()),
            out_output: collect(),
        });

        sender.run_tick_sync();
        // Both ends carry the raw `String`s.
        let sent: Vec<String> = sender.io_mut().net_out_messages.drain(..).collect();
        assert_eq!(sent, ["hello", "world"]);
        receiver.io_mut().net_in_messages.extend(sent);
        receiver.run_tick_sync();
        assert_eq!(*receiver.io().out_output, ["HELLO", "WORLD"]);
    }

    // --- o2m_broadcast (process -> cluster) ---
    #[test]
    fn test_o2m_broadcast() {
        use crate::o2m_broadcast::{o2m_receiver, o2m_sender};

        let member_id = 0u32;
        let mut sender = o2m_sender(o2m_sender::EmbeddedIo {
            membership_o2m_receiver: in_memory(vec![(member_id, MembershipEvent::Joined)]),
            in_input: in_memory(vec!["hello".to_owned(), "world".to_owned()]),
            net_out_o2m_data: in_memory_send(TCP.fail_stop().bincode()),
        });
        let mut receiver = o2m_receiver(o2m_receiver::EmbeddedIo {
            net_in_o2m_data: in_memory_receive(TCP.fail_stop().bincode()),
            out_output: collect(),
        });

        sender.run_tick_sync();
        // The sending end tags each message with its destination; route them to that member.
        let to_member: Vec<Bytes> = sender
            .io_mut()
            .net_out_o2m_data
            .drain(..)
            .map(|(id, bytes)| {
                assert_eq!(id, member_id);
                bytes
            })
            .collect();
        assert_eq!(to_member.len(), 2);
        receiver.io_mut().net_in_o2m_data.extend(to_member);
        receiver.run_tick_sync();
        assert_eq!(*receiver.io().out_output, ["HELLO", "WORLD"]);
    }

    // --- named_members (process -> cluster broadcast; the host names members with strings) ---
    // The generated functions take the host's own identifier type, `String`, for the self ID,
    // the membership stream, and the destination tag on the sending end.
    #[test]
    fn test_named_members_use_the_hosts_ids() {
        use crate::named_members::{named_receiver, named_sender};

        let config = || EMBEDDED.never_reorders().never_duplicates().never_drops();
        let members = ["alpha".to_owned(), "beta".to_owned()];

        let mut sender = named_sender(named_sender::EmbeddedIo {
            membership_named_receiver: in_memory(
                members
                    .iter()
                    .map(|member| (member.clone(), MembershipEvent::Joined))
                    .collect(),
            ),
            in_input: in_memory(vec!["hi".to_owned()]),
            net_out_to_members: in_memory_send(config()),
        });
        sender.run_tick_sync();
        let mut sent = std::mem::take(&mut *sender.io_mut().net_out_to_members);
        sent.sort();
        assert_eq!(sent, members.map(|member| (member, "hi".to_owned())));

        for (member, payload) in sent {
            let mut receiver = named_receiver(
                member.clone(),
                named_receiver::EmbeddedIo {
                    net_in_to_members: in_memory_receive(config()),
                    out_output: collect(),
                },
            );
            receiver.io_mut().net_in_to_members.push(payload);
            receiver.run_tick_sync();
            let tag = std::any::type_name::<hydro_test::embedded::named_members::Dst>();
            assert_eq!(
                *receiver.io().out_output,
                [format!("MemberId::<{tag}>({member:?}) got hi")]
            );
        }
    }

    // --- o2m_demux_embedded (process -> cluster demux, an `EMBEDDED` channel) ---
    // The payload type has no serde derives; the embedded channel moves it in-process
    // (regression test for hydro-project/hydro#3158).
    #[test]
    fn test_o2m_demux_embedded() {
        use crate::o2m_demux_embedded::{o2m_demux_receiver, o2m_demux_sender};

        let config = || EMBEDDED.never_reorders().never_duplicates().never_drops();
        let member_id = 0u32;
        let mut sender = o2m_demux_sender(o2m_demux_sender::EmbeddedIo {
            in_input: in_memory(vec!["hello".to_owned(), "world".to_owned()]),
            net_out_demux_data: in_memory_send(config()),
        });
        let mut receiver = o2m_demux_receiver(o2m_demux_receiver::EmbeddedIo {
            net_in_demux_data: in_memory_receive(config()),
            out_output: collect(),
        });

        sender.run_tick_sync();
        // Raw payloads, no (de)serialization.
        let payloads: Vec<_> = sender
            .io_mut()
            .net_out_demux_data
            .drain(..)
            .map(|(id, payload)| {
                assert_eq!(id, member_id);
                payload
            })
            .collect();
        assert_eq!(payloads.len(), 2);
        receiver.io_mut().net_in_demux_data.extend(payloads);
        receiver.run_tick_sync();
        assert_eq!(*receiver.io().out_output, ["HELLO", "WORLD"]);
    }

    // --- self_id (a cluster that reads its own member ID) ---
    #[test]
    fn test_self_id() {
        use crate::self_id::self_id_member;

        let mut flow = self_id_member(
            7u32,
            self_id_member::EmbeddedIo {
                in_input: in_memory(vec!["hello".to_owned()]),
                out_output: collect(),
            },
        );
        flow.run_tick_sync();
        let received = &flow.io().out_output;
        assert_eq!(received.len(), 1);
        assert_eq!(received[0].0.get_raw_id(), 7);
        assert_eq!(received[0].1, "hello");
    }

    // --- m2o_send (cluster -> process) ---
    #[test]
    fn test_m2o_send() {
        use crate::m2o_send::{m2o_receiver, m2o_sender};

        let member_id = 42u32;
        let mut sender = m2o_sender(m2o_sender::EmbeddedIo {
            in_input: in_memory(vec!["foo".to_owned(), "bar".to_owned()]),
            net_out_m2o_data: in_memory_send(TCP.fail_stop().bincode()),
        });
        let mut receiver = m2o_receiver(m2o_receiver::EmbeddedIo {
            net_in_m2o_data: in_memory_receive(TCP.fail_stop().bincode()),
            out_output: EmbeddedOutputChannel::new(Vec::new(), Acknowledgements::new().no_order()),
        });

        sender.run_tick_sync();
        // The receiving end tags each message with its sender (as a transport would).
        let from_member: Vec<(u32, Bytes)> = sender
            .io_mut()
            .net_out_m2o_data
            .drain(..)
            .map(|bytes| (member_id, bytes))
            .collect();
        assert_eq!(from_member.len(), 2);
        receiver.io_mut().net_in_m2o_data.extend(from_member);
        receiver.run_tick_sync();
        let received = &receiver.io().out_output;
        assert_eq!(received.len(), 2);
        // Values are uppercased, and tagged with the sender's ID.
        assert_eq!(received[0].0.get_raw_id(), member_id);
        assert_eq!(received[0].1, "FOO");
        assert_eq!(received[1].1, "BAR");
    }

    // --- m2m_broadcast (cluster -> cluster) ---
    #[test]
    fn test_m2m_broadcast() {
        use crate::m2m_broadcast::{m2m_receiver, m2m_sender};

        let src_id = 0u32;
        let dst_id = 0u32;
        let mut sender = m2m_sender(m2m_sender::EmbeddedIo {
            membership_m2m_receiver: in_memory(vec![(dst_id, MembershipEvent::Joined)]),
            in_input: in_memory(vec!["ping".to_owned()]),
            net_out_m2m_data: in_memory_send(TCP.fail_stop().bincode()),
        });
        let mut receiver = m2m_receiver(m2m_receiver::EmbeddedIo {
            net_in_m2m_data: in_memory_receive(TCP.fail_stop().bincode()),
            out_output: EmbeddedOutputChannel::new(Vec::new(), Acknowledgements::new().no_order()),
        });

        sender.run_tick_sync();
        // Each message is tagged with its destination when sent, and with its sender when
        // received.
        let delivered: Vec<(u32, Bytes)> = sender
            .io_mut()
            .net_out_m2m_data
            .drain(..)
            .map(|(dst, bytes)| {
                assert_eq!(dst, dst_id);
                (src_id, bytes)
            })
            .collect();
        assert_eq!(delivered.len(), 1);
        receiver.io_mut().net_in_m2m_data.extend(delivered);
        receiver.run_tick_sync();
        let received = &receiver.io().out_output;
        assert_eq!(received.len(), 1);
        assert_eq!(received[0].1, "PING");
    }

    // --- issue #3232: a long-lived graph owned by a struct, with a nameable type ---
    // The embedder keeps the generated graph in a struct, creates it lazily, and drives it from
    // a method. No `unsafe`, no `'static` casts, no shared callbacks: the graph owns its I/O,
    // and `Dfir::into_erased_sync()` yields the nameable `DfirErasedSync<M, Io>`.
    #[test]
    fn test_long_lived_graph_in_struct_issue_3232() {
        use dfir_rs::scheduled::context::DfirErasedSync;

        use crate::self_id::self_id_member;

        struct Node {
            /// Created lazily; the metrics typestate is `()` since no sidecar is configured.
            graph: Option<DfirErasedSync<(), self_id_member::EmbeddedIo>>,
        }

        impl Node {
            fn poll(
                &mut self,
                input: &str,
            ) -> Vec<(
                hydro_lang::location::MemberId<hydro_test::embedded::self_id::Members, u32>,
                String,
            )> {
                let graph = self.graph.get_or_insert_with(|| {
                    self_id_member(
                        7u32,
                        self_id_member::EmbeddedIo {
                            in_input: in_memory(Vec::new()),
                            out_output: collect(),
                        },
                    )
                    .into_erased_sync()
                });
                graph.io_mut().in_input.push(input.to_owned());
                graph.run_available_sync();
                std::mem::take(&mut *graph.io_mut().out_output)
            }
        }

        // The graph outlives the stack frame that created it.
        let mut node = Node { graph: None };
        assert_eq!(node.poll("hello").len(), 1);
        let node = Box::new(node);
        let node: Box<dyn std::any::Any> = node; // `'static` required here.
        let mut node = node.downcast::<Node>().unwrap();
        let received = node.poll("again");
        assert_eq!(received.len(), 1);
        assert_eq!(received[0].0.get_raw_id(), 7);
        assert_eq!(received[0].1, "again");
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
