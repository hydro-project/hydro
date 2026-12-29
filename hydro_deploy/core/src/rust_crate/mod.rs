use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use nameof::name_of;
use tracing_options::TracingOptions;

use super::Host;
use crate::rust_crate::build::BuildParams;
use crate::{HostTargetType, ServiceBuilder};

pub mod build;
pub mod ports;

pub mod service;
pub use service::*;

#[cfg(feature = "profile-folding")]
pub(crate) mod flamegraph;
pub mod tracing_options;

#[derive(PartialEq, Clone)]
pub enum CrateTarget {
    Default,
    Bin(String),
    Example(String),
}

/// Specifies a crate that uses `hydro_deploy_integration` to be
/// deployed as a service.
///
/// A [crate](https://doc.rust-lang.org/cargo/appendix/glossary.html#crate) is a particular
/// [target](https://doc.rust-lang.org/cargo/appendix/glossary.html#target) within a
/// [package](https://doc.rust-lang.org/cargo/appendix/glossary.html#package).
#[derive(Clone)]
pub struct RustCrate {
    src: PathBuf,
    workspace_root: PathBuf,
    cargo_config_dir: Option<PathBuf>,
    target: CrateTarget,
    profile: Option<String>,
    rustflags: Option<String>,
    target_dir: Option<PathBuf>,
    build_env: Vec<(String, String)>,
    /// If set, the crate is a generated trybuild `dylib-examples` crate whose examples link
    /// dynamically against the trybuild dylib with this cargo package name.
    dylib_package: Option<String>,
    no_default_features: bool,
    features: Option<Vec<String>>,
    config: Vec<String>,
    tracing: Option<TracingOptions>,
    args: Vec<String>,
    display_name: Option<String>,
    env: HashMap<String, String>,
    pin_to_core: Option<usize>,
}

impl RustCrate {
    /// Creates a new `RustCrate`.
    ///
    /// The `src` argument is the path to the package's directory.
    /// The `crate_root` argument is a path to the package's workspace root, which may
    /// be a parent of `src` in a multi-crate workspace.
    pub fn new(src: impl Into<PathBuf>, workspace_root: impl Into<PathBuf>) -> Self {
        Self {
            src: src.into(),
            workspace_root: workspace_root.into(),
            cargo_config_dir: None,
            target: CrateTarget::Default,
            profile: None,
            rustflags: None,
            target_dir: None,
            build_env: vec![],
            dylib_package: None,
            no_default_features: false,
            features: None,
            config: vec![],
            tracing: None,
            args: vec![],
            display_name: None,
            env: HashMap::new(),
            pin_to_core: None,
        }
    }

    /// Sets the target to be a binary with the given name,
    /// equivalent to `cargo run --bin <name>`.
    pub fn bin(mut self, bin: impl Into<String>) -> Self {
        assert!(
            self.target == CrateTarget::Default,
            "{} already set",
            name_of!(target in Self)
        );

        self.target = CrateTarget::Bin(bin.into());
        self
    }

    /// Sets the target to be an example with the given name,
    /// equivalent to `cargo run --example <name>`.
    pub fn example(mut self, example: impl Into<String>) -> Self {
        assert!(
            self.target == CrateTarget::Default,
            "{} already set",
            name_of!(target in Self)
        );

        self.target = CrateTarget::Example(example.into());
        self
    }

    /// Runs `cargo` from `dir` rather than from the package's directory. Cargo reads its
    /// configuration (`.cargo/config.toml`) from its working directory and that directory's
    /// parents, so this builds the package with `dir`'s configuration: for a package generated
    /// from another crate, that crate's workspace root.
    pub fn cargo_config_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        assert!(
            self.cargo_config_dir.is_none(),
            "{} already set",
            name_of!(cargo_config_dir in Self)
        );

        self.cargo_config_dir = Some(dir.into());
        self
    }

    /// Sets the profile to be used when building the crate.
    /// Equivalent to `cargo run --profile <profile>`.
    pub fn profile(mut self, profile: impl Into<String>) -> Self {
        assert!(
            self.profile.is_none(),
            "{} already set",
            name_of!(profile in Self)
        );

        self.profile = Some(profile.into());
        self
    }

    pub fn rustflags(mut self, rustflags: impl Into<String>) -> Self {
        assert!(
            self.rustflags.is_none(),
            "{} already set",
            name_of!(rustflags in Self)
        );

        self.rustflags = Some(rustflags.into());
        self
    }

    pub fn target_dir(mut self, target_dir: impl Into<PathBuf>) -> Self {
        assert!(
            self.target_dir.is_none(),
            "{} already set",
            name_of!(target_dir in Self)
        );

        self.target_dir = Some(target_dir.into());
        self
    }

    pub fn build_env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.build_env.push((key.into(), value.into()));
        self
    }

    /// Marks this crate as a generated trybuild `dylib-examples` crate whose examples link
    /// dynamically against the trybuild dylib with cargo package name `dylib_package`.
    #[must_use = "consumes `self` and returns the updated builder; dropping it discards the setting"]
    pub fn dylib_package(mut self, dylib_package: impl Into<String>) -> Self {
        self.dylib_package = Some(dylib_package.into());
        self
    }

    #[must_use = "consumes `self` and returns the updated builder; dropping it discards the setting"]
    pub fn no_default_features(mut self) -> Self {
        self.no_default_features = true;
        self
    }

    pub fn features(mut self, features: impl IntoIterator<Item = impl Into<String>>) -> Self {
        if self.features.is_none() {
            self.features = Some(vec![]);
        }

        self.features
            .as_mut()
            .unwrap()
            .extend(features.into_iter().map(|s| s.into()));

        self
    }

    pub fn config(mut self, config: impl Into<String>) -> Self {
        self.config.push(config.into());
        self
    }

    pub fn tracing(mut self, perf: impl Into<TracingOptions>) -> Self {
        assert!(
            self.tracing.is_none(),
            "{} already set",
            name_of!(tracing in Self)
        );

        self.tracing = Some(perf.into());
        self
    }

    /// Sets the arguments to be passed to the binary when it is launched.
    pub fn args(mut self, args: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.args.extend(args.into_iter().map(|s| s.into()));
        self
    }

    /// Sets the display name for this service, which will be used in logging.
    pub fn display_name(mut self, display_name: impl Into<String>) -> Self {
        assert!(
            self.display_name.is_none(),
            "{} already set",
            name_of!(display_name in Self)
        );

        self.display_name = Some(display_name.into());
        self
    }

    /// Sets an environment variable to be written to a .env file on the launched instance.
    pub fn env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.insert(key.into(), value.into());
        self
    }

    #[must_use = "consumes `self` and returns the updated builder; dropping it discards the setting"]
    pub fn pin_to_core(mut self, core: usize) -> Self {
        self.pin_to_core = Some(core);
        self
    }

    pub fn get_build_params(&self, target: HostTargetType) -> BuildParams {
        let (bin, example) = match &self.target {
            CrateTarget::Default => (None, None),
            CrateTarget::Bin(bin) => (Some(bin.clone()), None),
            CrateTarget::Example(example) => (None, Some(example.clone())),
        };

        BuildParams::new(
            self.src.clone(),
            self.workspace_root.clone(),
            self.cargo_config_dir.clone(),
            bin,
            example,
            self.profile.clone(),
            self.rustflags.clone(),
            self.target_dir.clone(),
            self.build_env.clone(),
            self.no_default_features,
            target,
            self.dylib_package.clone(),
            self.features.clone(),
            self.config.clone(),
        )
    }
}

impl ServiceBuilder for RustCrate {
    type Service = RustCrateService;
    fn build(self, id: usize, on: Arc<dyn Host>) -> Self::Service {
        let build_params = self.get_build_params(on.target_type());

        RustCrateService::new(
            id,
            on,
            build_params,
            self.tracing,
            Some(self.args),
            self.display_name,
            vec![],
            self.env,
            self.pin_to_core,
        )
    }
}
