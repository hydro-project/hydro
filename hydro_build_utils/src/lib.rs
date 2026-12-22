#[cfg(feature = "insta")]
pub use insta;
pub use rustc_version;
#[cfg(feature = "trybuild")]
pub use trybuild;

#[macro_export]
macro_rules! emit_nightly_configuration {
    () => {
        println!("cargo:rerun-if-env-changed=RUSTC_BOOTSTRAP");
        println!("cargo::rustc-check-cfg=cfg(nightly)");
        if matches!(
            $crate::rustc_version::version_meta().map(|meta| meta.channel),
            Ok($crate::rustc_version::Channel::Nightly)
        ) || option_env!("RUSTC_BOOTSTRAP") == Some("1")
        {
            println!("cargo:rustc-cfg=nightly");
        }
    };
}

#[cfg(feature = "insta")]
#[macro_export]
macro_rules! nightly_wrapper {
    ($statement:stmt) => {
        $crate::insta::with_settings!({
            prepend_module_to_snapshot => option_env!("CARGO_TARGET_TMPDIR").is_some(), // Only for integration tests.
            snapshot_path => if cfg!(nightly) { "snapshots-nightly" } else { "snapshots" },
            filters => vec![
                // Stageleft quote macro names embed the source line/column of the `q!` macro
                // invocation (e.g. `__stageleft_quote_src_cluster_paxos_rs_157_21`), which churns
                // snapshots whenever unrelated code moves. Redact the position for stability.
                (r"(__stageleft_quote_\w+_rs)_\d+_\d+", "${1}_LINE_COL"),
            ],
        }, {
            $statement;
        });
    }
}

#[cfg(feature = "insta")]
#[macro_export]
macro_rules! assert_snapshot {
    ($($arg:tt)*) => {
        $crate::nightly_wrapper!($crate::insta::assert_snapshot!($($arg)*));
    };
}

#[cfg(feature = "insta")]
#[macro_export]
macro_rules! assert_debug_snapshot {
    ($($arg:tt)*) => {
        $crate::nightly_wrapper!($crate::insta::assert_debug_snapshot!($($arg)*));
    };
}

#[cfg(feature = "insta")]
/// Like [`nightly_wrapper!`], but without any [`filters`](insta::Settings::set_filters) applied.
///
/// Useful for snapshots that are sensitive to the exact code expanded into the test body (e.g.
/// backtrace tests, where the extra `filters` setup code perturbs frame symbolization).
#[macro_export]
macro_rules! nightly_wrapper_unfiltered {
    ($statement:stmt) => {
        $crate::insta::with_settings!({
            prepend_module_to_snapshot => option_env!("CARGO_TARGET_TMPDIR").is_some(), // Only for integration tests.
            snapshot_path => if cfg!(nightly) { "snapshots-nightly" } else { "snapshots" },
        }, {
            $statement;
        });
    }
}

#[cfg(feature = "insta")]
/// Like [`assert_debug_snapshot!`], but without any filters applied.
#[macro_export]
macro_rules! assert_debug_snapshot_unfiltered {
    ($($arg:tt)*) => {
        $crate::nightly_wrapper_unfiltered!($crate::insta::assert_debug_snapshot!($($arg)*));
    };
}

#[cfg(feature = "trybuild")]
#[macro_export]
macro_rules! trybuild_compile_fail {
    ($glob:expr) => {{
        let source_dir = std::path::Path::new("tests/compile-fail");
        let stderr_dir = source_dir.join(if cfg!(nightly) { "nightly" } else { "stable" });

        // Remove any existing .rs files/symlinks in the channel dir first.
        // Stale broken symlinks (e.g. from rebasing) break trybuild.
        for entry in std::fs::read_dir(&stderr_dir).unwrap().flatten() {
            if entry.path().extension().and_then(|e| e.to_str()) == Some("rs") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
        // Symlink all .rs files from the source directory into the channel-specific
        // stderr directory so trybuild can find them next to the .stderr files.
        for entry in std::fs::read_dir(source_dir).unwrap().flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                let dest = stderr_dir.join(entry.file_name());
                let original = std::path::Path::new("..").join(entry.file_name());
                #[cfg(unix)]
                std::os::unix::fs::symlink(&original, &dest).unwrap();
                #[cfg(windows)]
                std::os::windows::fs::symlink_file(&original, &dest).unwrap();
            }
        }

        // `q!` names its hidden macro after the source file path relative to
        // `STAGELEFT_FINAL_CRATE_MANIFEST_DIR` (falling back to `CARGO_MANIFEST_DIR`), and that
        // name appears in the expected stderr. trybuild compiles each test file as part of a
        // generated crate under `target/`, whose `CARGO_MANIFEST_DIR` is not an ancestor of the
        // test file, so the name would embed the machine's absolute path. Pointing the variable at
        // this crate keeps the name relative (`tests/compile-fail/...`) and the snapshots portable.
        // SAFETY: every caller is the only test in its binary, so no other thread reads the
        // environment concurrently.
        unsafe {
            std::env::set_var(
                "STAGELEFT_FINAL_CRATE_MANIFEST_DIR",
                env!("CARGO_MANIFEST_DIR"),
            );
        }

        let pattern = stderr_dir.join($glob);
        let t = $crate::trybuild::TestCases::new();
        t.compile_fail(pattern.to_str().unwrap());
    }};
}
