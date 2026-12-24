fn main() {
    hydro_build_utils::emit_nightly_configuration!();

    #[cfg(feature = "test_embedded")]
    generate_embedded();
}

#[cfg(feature = "test_embedded")]
fn generate_embedded() {
    use hydro_lang::location::Location;

    println!("cargo::rerun-if-changed=build.rs");

    let out_dir = std::env::var("OUT_DIR").unwrap();

    // --- capitalize (local, no networking) ---
    // Uses `generate_embedded`, i.e. the default `EmbeddedCodegenOptions` (no per-operator
    // flame attribution wrappers), which is what most users will call.
    {
        let mut flow = hydro_lang::compile::builder::FlowBuilder::new();
        let process = flow.process::<()>();
        hydro_test::local::capitalize::capitalize(process.embedded_input("input"));

        let code = flow
            .with_process(&process, "capitalize")
            .generate_embedded("hydro_test");

        std::fs::write(
            format!("{out_dir}/embedded.rs"),
            prettyplease::unparse(&code),
        )
        .unwrap();
    }

    // --- capitalize, with flame attribution wrappers ---
    // Same program, but with `EmbeddedCodegenOptions::with_flame_attribution()`, so that the
    // per-operator wrapper codegen path is also compiled and run.
    {
        use hydro_lang::compile::embedded::EmbeddedCodegenOptions;

        let mut flow = hydro_lang::compile::builder::FlowBuilder::new();
        let process = flow.process::<()>();
        hydro_test::local::capitalize::capitalize(process.embedded_input("input"));

        let code = flow
            .with_process(&process, "capitalize")
            .generate_embedded_with_options(
                "hydro_test",
                &EmbeddedCodegenOptions::with_flame_attribution(),
            );

        std::fs::write(
            format!("{out_dir}/embedded_flame_attribution.rs"),
            prettyplease::unparse(&code),
        )
        .unwrap();
    }

    // --- capitalize_unordered (local, an unordered output) ---
    {
        let mut flow = hydro_lang::compile::builder::FlowBuilder::new();
        let process = flow.process::<()>();
        hydro_test::local::capitalize::capitalize_unordered(process.embedded_input("input"));

        let code = flow
            .with_process(&process, "capitalize_unordered")
            .generate_embedded("hydro_test");

        std::fs::write(
            format!("{out_dir}/unordered_output.rs"),
            prettyplease::unparse(&code),
        )
        .unwrap();
    }

    // --- unique_names (local, a `NoOrder`, `AtLeastOnce` input) ---
    {
        let mut flow = hydro_lang::compile::builder::FlowBuilder::new();
        let process = flow.process::<()>();
        hydro_test::local::unique_names::unique_names(process.embedded_input("input"));

        let code = flow
            .with_process(&process, "unique_names")
            .generate_embedded("hydro_test");

        std::fs::write(
            format!("{out_dir}/at_least_once_input.rs"),
            prettyplease::unparse(&code),
        )
        .unwrap();
    }

    // --- weak_stream_channel (o2o; the stream sent is unordered and may repeat messages, so the
    // channel has no order to keep and may duplicate them) ---
    {
        use hydro_lang::live_collections::stream::{AtLeastOnce, NoOrder};
        use hydro_lang::networking::EMBEDDED;

        let mut flow = hydro_lang::compile::builder::FlowBuilder::new();
        let sender = flow.process::<()>();
        let receiver = flow.process::<()>();
        sender
            .embedded_input::<String, NoOrder, AtLeastOnce>("input")
            .send(
                &receiver,
                EMBEDDED
                    .never_reorders()
                    .never_duplicates()
                    .never_drops()
                    .name("messages"),
            )
            .embedded_output("output");

        let code = flow
            .with_process(&sender, "weak_stream_sender")
            .with_process(&receiver, "weak_stream_receiver")
            .generate_embedded("hydro_test");

        std::fs::write(
            format!("{out_dir}/weak_stream_channel.rs"),
            prettyplease::unparse(&code),
        )
        .unwrap();
    }

    // --- weak_channel (o2o; the channel is declared to reorder and duplicate an ordered,
    // exactly-once stream) ---
    {
        use hydro_lang::live_collections::stream::{ExactlyOnce, TotalOrder};
        use hydro_lang::networking::EMBEDDED;

        let mut flow = hydro_lang::compile::builder::FlowBuilder::new();
        let sender = flow.process::<()>();
        let receiver = flow.process::<()>();
        sender
            .embedded_input::<String, TotalOrder, ExactlyOnce>("input")
            .send(
                &receiver,
                EMBEDDED
                    .may_reorder()
                    .may_duplicate()
                    .never_drops()
                    .name("messages"),
            )
            .embedded_output("output");

        let code = flow
            .with_process(&sender, "weak_channel_sender")
            .with_process(&receiver, "weak_channel_receiver")
            .generate_embedded("hydro_test");

        std::fs::write(
            format!("{out_dir}/weak_channel.rs"),
            prettyplease::unparse(&code),
        )
        .unwrap();
    }

    // --- singleton_input (local, singleton + stream) ---
    {
        let mut flow = hydro_lang::compile::builder::FlowBuilder::new();
        let process = flow.process::<()>();
        hydro_test::local::singleton_input::prefix_names(
            process.embedded_input("names"),
            process.embedded_singleton_input("prefix"),
        );

        let code = flow
            .with_process(&process, "prefix_names")
            .generate_embedded("hydro_test");

        std::fs::write(
            format!("{out_dir}/singleton_input.rs"),
            prettyplease::unparse(&code),
        )
        .unwrap();
    }

    // --- singleton_only (local, a singleton input and nothing else) ---
    {
        let mut flow = hydro_lang::compile::builder::FlowBuilder::new();
        let process = flow.process::<()>();
        hydro_test::local::singleton_only::consume_greeting(
            process.embedded_singleton_input("greeting"),
        );

        let code = flow
            .with_process(&process, "consume_greeting")
            .generate_embedded("hydro_test");

        std::fs::write(
            format!("{out_dir}/singleton_only.rs"),
            prettyplease::unparse(&code),
        )
        .unwrap();
    }

    // --- echo_network (o2o networking) ---
    {
        let mut flow = hydro_lang::compile::builder::FlowBuilder::new();
        let sender = flow.process::<hydro_test::embedded::echo_network::Sender>();
        let receiver = flow.process::<hydro_test::embedded::echo_network::Receiver>();
        hydro_test::embedded::echo_network::echo_network(&receiver, sender.embedded_input("input"))
            .embedded_output("output");

        let code = flow
            .with_process(&sender, "echo_sender")
            .with_process(&receiver, "echo_receiver")
            .generate_embedded("hydro_test");

        std::fs::write(
            format!("{out_dir}/echo_network.rs"),
            prettyplease::unparse(&code),
        )
        .unwrap();
    }

    // --- echo_network_embedded (o2o networking, an `EMBEDDED` channel) ---
    {
        let mut flow = hydro_lang::compile::builder::FlowBuilder::new();
        let sender = flow.process::<hydro_test::embedded::echo_network_embedded::Sender>();
        let receiver = flow.process::<hydro_test::embedded::echo_network_embedded::Receiver>();
        hydro_test::embedded::echo_network_embedded::echo_network_embedded(
            &receiver,
            sender.embedded_input("input"),
        )
        .embedded_output("output");

        let code = flow
            .with_process(&sender, "echo_sender")
            .with_process(&receiver, "echo_receiver")
            .generate_embedded("hydro_test");

        std::fs::write(
            format!("{out_dir}/echo_network_embedded.rs"),
            prettyplease::unparse(&code),
        )
        .unwrap();
    }

    // --- o2m_broadcast (process -> cluster) ---
    {
        let mut flow = hydro_lang::compile::builder::FlowBuilder::new();
        let process = flow.process::<hydro_test::embedded::o2m_broadcast::Src>();
        let cluster = flow.cluster::<hydro_test::embedded::o2m_broadcast::Dst, u32>();
        hydro_test::embedded::o2m_broadcast::o2m_broadcast(
            &cluster,
            process.embedded_input("input"),
        )
        .embedded_output("output");

        let code = flow
            .with_process(&process, "o2m_sender")
            .with_cluster(&cluster, "o2m_receiver")
            .generate_embedded("hydro_test");

        std::fs::write(
            format!("{out_dir}/o2m_broadcast.rs"),
            prettyplease::unparse(&code),
        )
        .unwrap();
    }

    // --- named_members (process -> cluster broadcast; the host names members with strings) ---
    {
        use hydro_test::embedded::named_members::{Dst, Src, broadcast_to_members};

        let mut flow = hydro_lang::compile::builder::FlowBuilder::new();
        let process = flow.process::<Src>();
        let cluster = flow.cluster::<Dst, String>();
        broadcast_to_members(&cluster, process.embedded_input("input")).embedded_output("output");

        let code = flow
            .with_process(&process, "named_sender")
            .with_cluster(&cluster, "named_receiver")
            .generate_embedded("hydro_test");

        std::fs::write(
            format!("{out_dir}/named_members.rs"),
            prettyplease::unparse(&code),
        )
        .unwrap();
    }

    // --- o2m_demux_embedded (process -> cluster demux, an `EMBEDDED` channel) ---
    // The payload type has no serde derives; constructing this flow in a build script
    // (a non-test context) is the regression scenario for hydro-project/hydro#3158.
    {
        let mut flow = hydro_lang::compile::builder::FlowBuilder::new();
        let process = flow.process::<hydro_test::embedded::o2m_demux_embedded::Src>();
        let cluster = flow.cluster::<hydro_test::embedded::o2m_demux_embedded::Dst, u32>();
        hydro_test::embedded::o2m_demux_embedded::o2m_demux_embedded(
            &cluster,
            process.embedded_input("input"),
        )
        .embedded_output("output");

        let code = flow
            .with_process(&process, "o2m_demux_sender")
            .with_cluster(&cluster, "o2m_demux_receiver")
            .generate_embedded("hydro_test");

        std::fs::write(
            format!("{out_dir}/o2m_demux_embedded.rs"),
            prettyplease::unparse(&code),
        )
        .unwrap();
    }

    // --- self_id (local cluster; reads its own member ID) ---
    {
        let mut flow = hydro_lang::compile::builder::FlowBuilder::new();
        let cluster = flow.cluster::<hydro_test::embedded::self_id::Members, u32>();
        hydro_test::embedded::self_id::tag_with_self_id(cluster.embedded_input("input"))
            .embedded_output("output");

        let code = flow
            .with_cluster(&cluster, "self_id_member")
            .generate_embedded("hydro_test");

        std::fs::write(
            format!("{out_dir}/self_id.rs"),
            prettyplease::unparse(&code),
        )
        .unwrap();
    }

    // --- m2o_send (cluster -> process) ---
    {
        let mut flow = hydro_lang::compile::builder::FlowBuilder::new();
        let cluster = flow.cluster::<hydro_test::embedded::m2o_send::Src, u32>();
        let process = flow.process::<hydro_test::embedded::m2o_send::Dst>();
        hydro_test::embedded::m2o_send::m2o_send(&process, cluster.embedded_input("input"))
            .embedded_output("output");

        let code = flow
            .with_cluster(&cluster, "m2o_sender")
            .with_process(&process, "m2o_receiver")
            .generate_embedded("hydro_test");

        std::fs::write(
            format!("{out_dir}/m2o_send.rs"),
            prettyplease::unparse(&code),
        )
        .unwrap();
    }

    // --- m2m_broadcast (cluster -> cluster) ---
    {
        let mut flow = hydro_lang::compile::builder::FlowBuilder::new();
        let src = flow.cluster::<hydro_test::embedded::m2m_broadcast::Src, u32>();
        let dst = flow.cluster::<hydro_test::embedded::m2m_broadcast::Dst, u32>();
        hydro_test::embedded::m2m_broadcast::m2m_broadcast(&dst, src.embedded_input("input"))
            .embedded_output("output");

        let code = flow
            .with_cluster(&src, "m2m_sender")
            .with_cluster(&dst, "m2m_receiver")
            .generate_embedded("hydro_test");

        std::fs::write(
            format!("{out_dir}/m2m_broadcast.rs"),
            prettyplease::unparse(&code),
        )
        .unwrap();
    }

    // --- stream_client (cluster <-> cluster; a host-driven state machine with three inputs
    // sliced per tick, `state_null` + `by_mut` state, and `EMBEDDED` channels both ways) ---
    // The dataflow `benches/stream_client.rs` measures.
    {
        let mut flow = hydro_lang::compile::builder::FlowBuilder::new();
        let (client, server) = hydro_test::embedded::stream_client::stream_client(&mut flow);

        let code = flow
            .with_cluster(&client, "stream_client")
            .with_cluster(&server, "stream_server")
            .generate_embedded("hydro_test");

        std::fs::write(
            format!("{out_dir}/stream_client.rs"),
            prettyplease::unparse(&code),
        )
        .unwrap();
    }

    // --- capitalize_sidecar (the generated function has to set the sidecar up itself) ---
    {
        let mut flow = hydro_lang::compile::builder::FlowBuilder::new();
        let process = flow.process::<()>();
        hydro_test::local::capitalize::capitalize_sidecar(
            &process,
            process.embedded_input("input"),
        );

        let code = flow
            .with_process(&process, "capitalize")
            .generate_embedded("hydro_test");

        std::fs::write(
            format!("{out_dir}/capitalize_sidecar.rs"),
            prettyplease::unparse(&code),
        )
        .unwrap();
    }
}
