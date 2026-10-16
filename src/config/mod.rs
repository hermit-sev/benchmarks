//! Benchmark matrix description, loaded from `hyperbench.yaml`, `benchmarks/*/bench.yaml`
//! and `machine.yaml`.
//!
//! Nested groups in the files are flattened into the IDs of the naming scheme:
//! platforms are `<hypervisor>.<key>`, flavors are `<guest>.<key>`.
//! Artifact references (`download.firecracker`, `linux-kernel.sev.bzimage`, ...) are kept
//! as strings, but are guaranteed to resolve after [`Config::load`].

pub mod paths;

use std::collections::HashSet;
use std::fmt;
use std::fs;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};
use clap::ValueEnum;
use indexmap::IndexMap;
use serde::de::DeserializeOwned;
use serde::Deserialize;

use crate::benchmarks::BenchmarkKind;

const GLOBAL_FILE: &str = "hyperbench.yaml";
const MACHINE_FILE: &str = "machine.yaml";
const MACHINE_EXAMPLE_FILE: &str = "machine.example.yaml";
const BENCH_DIR: &str = "benchmarks";
const BENCH_FILE: &str = "bench.yaml";
pub const IMAGE_PLACEHOLDER: &str = "{image}";

#[derive(Debug)]
pub struct Config {
    pub root: PathBuf,
    pub downloads: IndexMap<String, Download>,
    pub toolchains: IndexMap<String, Toolchain>,
    pub crates: IndexMap<String, Crate>,
    pub linux_kernels: IndexMap<String, LinuxKernel>,
    pub libhermit: IndexMap<String, Libhermit>,
    pub firmwares: IndexMap<String, Firmware>,
    pub firecrackers: IndexMap<String, Firecracker>,
    pub custom: IndexMap<String, Custom>,
    /// Keyed by flavor ID (`hermit.uhyve`).
    pub flavors: IndexMap<String, Flavor>,
    pub hypervisors: IndexMap<String, Hypervisor>,
    /// Keyed by platform ID (`firecracker.linux-minimal`).
    pub platforms: IndexMap<String, Platform>,
    pub apps: IndexMap<String, App>,
    pub benchmarks: IndexMap<String, Benchmark>,
    pub machine: Machine,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Download {
    pub url: String,
    #[serde(default)]
    pub exec: bool,
    #[serde(default)]
    pub extract: bool,
    /// Applied with `patch -p1` after extracting.
    #[serde(default)]
    pub patches: Vec<PathBuf>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum Toolchain {
    Archive(ArchiveToolchain),
    Rustup(RustupToolchain),
}

/// Downloaded tarball, installed by running `install` inside the extracted directory.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct ArchiveToolchain {
    pub url: String,
    pub install: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct RustupToolchain {
    pub rustup_target: String,
    pub toolchain: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Crate {
    pub path: PathBuf,
    pub bin: String,
    /// Host target if unset.
    pub target: Option<String>,
    #[serde(default)]
    pub features: Vec<String>,
    #[serde(default)]
    pub requires: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct LinuxKernel {
    pub configs: Vec<PathBuf>,
    pub outputs: Vec<KernelOutput>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum KernelOutput {
    Bzimage,
    Vmlinux,
}

impl KernelOutput {
    pub fn as_str(self) -> &'static str {
        match self {
            KernelOutput::Bzimage => "bzimage",
            KernelOutput::Vmlinux => "vmlinux",
        }
    }

    /// Location in the kernel's build directory.
    pub fn built_path(self) -> &'static str {
        match self {
            KernelOutput::Bzimage => "arch/x86/boot/bzImage",
            KernelOutput::Vmlinux => "vmlinux",
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Libhermit {
    pub features: Vec<String>,
}

/// rust-hypervisor-firmware checkout, built with `cargo b` into `sev-fw.bin`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Firmware {
    pub path: PathBuf,
}

/// Firecracker checkout, built in its dev container with `tools/devtool build --release`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Firecracker {
    pub path: PathBuf,
}

/// Artifact with a hand-written recipe. `command` may use `{output}` (the artifact's
/// path) and `{<reference>}`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Custom {
    /// Paths (containing `/`) or artifact references.
    pub inputs: Vec<String>,
    pub command: String,
}

#[derive(Debug)]
pub struct Flavor {
    /// Host target if unset.
    pub target: Option<String>,
    pub requires: Vec<String>,
    pub features: Vec<String>,
    /// Passed to `cargo rustc --`; empty means plain `cargo build`.
    pub rustc_args: Vec<String>,
    /// `None` if container apps can't be built for this flavor.
    pub container: Option<ContainerBuild>,
}

#[derive(Debug)]
pub struct ContainerBuild {
    /// Key into [`App::containers`].
    pub mode: String,
    /// Key into [`Config::libhermit`]; passed to the build as `LIBHERMIT`.
    pub libhermit: Option<String>,
}

#[derive(Debug)]
pub struct Hypervisor {
    /// Passed as `--hypervisor-bin`.
    pub bin: Option<String>,
    pub post_run: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Platform {
    #[serde(skip)]
    pub hypervisor: String,
    pub harness_platform: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub image: Image,
    /// Harness flag (without `--`) to artifact.
    #[serde(default)]
    pub artifacts: IndexMap<String, ArtifactArg>,
    #[serde(default)]
    pub provides: Vec<PlatformCapability>,
    #[serde(default)]
    pub requires: Vec<MachineCapability>,
    /// Run the guest with AMD SEV-SNP.
    #[serde(default)]
    pub sev: bool,
    #[serde(default)]
    pub min_memory_mib: u32,
    /// Only selected when named explicitly.
    #[serde(default = "default_true")]
    pub default: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Image {
    pub kind: ImageKind,
    pub flavor: String,
    /// Harness flag (without `--`) the image is passed as.
    pub arg: String,
    /// Systemd unit file in the app's directory. Required for ubuntu images.
    pub service: Option<String>,
    /// Required for minimal-initrd images.
    pub init_shim: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ImageKind {
    Elf,
    UbuntuQcow2,
    UbuntuRaw,
    MinimalInitrd,
    /// Container apps are packaged with their tree, rust apps run as plain elf.
    HermitImage,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum ArtifactArg {
    Ref(String),
    Hash(HashOf),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct HashOf {
    pub hash: HashTool,
    /// Artifact reference, or `{image}` for the platform's own image.
    pub of: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HashTool {
    KernelHasher,
    /// sha256 digest as raw bytes.
    Sha256Raw,
}
impl HashTool {
    pub fn as_str(self) -> &'static str {
        match self {
            HashTool::KernelHasher => "kernel-hasher",
            HashTool::Sha256Raw => "sha256-raw",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlatformCapability {
    AppFolder,
}

impl fmt::Display for PlatformCapability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            PlatformCapability::AppFolder => "app-folder",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MachineCapability {
    SevSnp,
    Tdx,
}

impl fmt::Display for MachineCapability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            MachineCapability::SevSnp => "sev-snp",
            MachineCapability::Tdx => "tdx",
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct App {
    pub name: String,
    pub kind: AppKind,
    /// Build directory, resolved against the `bench.yaml` location.
    #[serde(default)]
    pub dir: PathBuf,
    /// Directory of the `bench.yaml`, relative to the repo root. Holds the systemd units.
    #[serde(skip)]
    pub bench_dir: PathBuf,
    /// Flavor ID to features appended to the flavor's.
    #[serde(default)]
    pub extra_features: IndexMap<String, Vec<String>>,
    /// Container apps: entry ELF inside the built tree.
    pub binary: Option<String>,
    /// Container apps: directory the tree is extracted from in the container image, and
    /// mounted at in Linux guests.
    pub guest_mount: Option<String>,
    #[serde(default)]
    pub needs: Vec<PlatformCapability>,
    /// Files in `dir` copied into the built tree.
    #[serde(default)]
    pub extra_files: Vec<String>,
    /// Name to binary inside its built tree. Built from `<name>.dockerfile`.
    #[serde(default)]
    pub host_tools: IndexMap<String, String>,
}

impl App {
    /// Dockerfile of a flavor's container mode or a host tool, in `dir`, the build
    /// context. A container app supports exactly the modes it has a dockerfile for.
    pub fn dockerfile(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}.dockerfile"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AppKind {
    Rust,
    Container,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Benchmark {
    pub name: String,
    #[serde(skip)]
    pub app: String,
    pub iterations: usize,
    /// Seconds.
    pub timeout: u64,
    /// Criterion measurement time in seconds; only used by `network-latency`.
    #[serde(default)]
    pub measurement_time: Option<u64>,
    /// Guest memory; a list runs each size.
    #[serde(deserialize_with = "one_or_many")]
    pub memory_mib: Vec<u32>,
    /// Guest vCPUs; a list runs each count.
    #[serde(deserialize_with = "one_or_many")]
    pub cpus: Vec<usize>,
    #[serde(default)]
    pub network: bool,
    #[serde(default)]
    pub run_prefix: Vec<String>,
    #[serde(default)]
    pub params: Params,
    #[serde(default)]
    pub exclude: Vec<Exclude>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Params {
    pub concurrency: Option<Vec<usize>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Exclude {
    /// Keywords, all of which must match.
    pub filter: Vec<String>,
    pub reason: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Machine {
    pub container_runtime: String,
    #[serde(default)]
    pub sudo: bool,
    pub numa: Numa,
    pub network: Network,
    /// Overrides for auto-detection.
    #[serde(default, deserialize_with = "null_as_default")]
    pub capabilities: IndexMap<MachineCapability, bool>,
    pub timeout_multiplier: f64,
    pub kernel_jobs: KernelJobs,
    pub kernel_build_attempts: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Numa {
    pub cpus: Vec<usize>,
    pub node: usize,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Network {
    pub device: String,
    pub host_ip: Ipv4Addr,
    pub guest_ip: Ipv4Addr,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum KernelJobs {
    Auto(Auto),
    Count(usize),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Auto {
    Auto,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct GlobalFile {
    downloads: IndexMap<String, Download>,
    toolchains: IndexMap<String, Toolchain>,
    crates: IndexMap<String, Crate>,
    linux_kernels: IndexMap<String, LinuxKernel>,
    libhermit: IndexMap<String, Libhermit>,
    firmwares: IndexMap<String, Firmware>,
    firecrackers: IndexMap<String, Firecracker>,
    custom: IndexMap<String, Custom>,
    flavors: IndexMap<String, FlavorGroup>,
    hypervisors: IndexMap<String, HypervisorEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct FlavorGroup {
    target: Option<String>,
    #[serde(default)]
    requires: Vec<String>,
    flavors: IndexMap<String, FlavorEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct FlavorEntry {
    target: Option<String>,
    requires: Option<Vec<String>>,
    #[serde(default)]
    features: Vec<String>,
    #[serde(default)]
    rustc_args: Vec<String>,
    container: Option<String>,
    libhermit: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct HypervisorEntry {
    bin: Option<String>,
    #[serde(default)]
    post_run: Vec<String>,
    platforms: IndexMap<String, Platform>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct BenchFile {
    app: App,
    benchmarks: Vec<Benchmark>,
}

fn default_true() -> bool {
    true
}

fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// Accepts a single value or a list.
fn one_or_many<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany<T> {
        One(T),
        Many(Vec<T>),
    }
    Ok(match OneOrMany::deserialize(deserializer)? {
        OneOrMany::One(value) => vec![value],
        OneOrMany::Many(values) => values,
    })
}

/// Inserts `value`, failing if `key` is already present. `what` names the entity in the error.
fn insert_unique<T>(
    map: &mut IndexMap<String, T>,
    key: String,
    value: T,
    what: &str,
) -> Result<()> {
    ensure!(!map.contains_key(&key), "duplicate {what} `{key}`");
    map.insert(key, value);
    Ok(())
}

fn read_yaml<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let text = fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    serde_yaml_ng::from_str(&text).with_context(|| format!("parse {}", path.display()))
}

impl Config {
    /// Loads and validates all configuration files below `root`.
    ///
    /// Uses `machine.example.yaml` (with a warning) if there is no `machine.yaml`.
    pub fn load(root: &Path) -> Result<Self> {
        let global: GlobalFile = read_yaml(&root.join(GLOBAL_FILE))?;

        let mut flavors = IndexMap::new();
        for (guest, group) in global.flavors {
            for (key, entry) in group.flavors {
                let container = entry.container.map(|mode| ContainerBuild {
                    mode,
                    libhermit: entry.libhermit,
                });
                let flavor = Flavor {
                    target: entry.target.or_else(|| group.target.clone()),
                    requires: entry.requires.unwrap_or_else(|| group.requires.clone()),
                    features: entry.features,
                    rustc_args: entry.rustc_args,
                    container,
                };
                flavors.insert(format!("{guest}.{key}"), flavor);
            }
        }

        let mut hypervisors = IndexMap::new();
        let mut platforms = IndexMap::new();
        for (name, entry) in global.hypervisors {
            for (key, mut platform) in entry.platforms {
                platform.hypervisor = name.clone();
                platforms.insert(format!("{name}.{key}"), platform);
            }
            let hypervisor = Hypervisor {
                bin: entry.bin,
                post_run: entry.post_run,
            };
            hypervisors.insert(name, hypervisor);
        }

        let mut apps = IndexMap::new();
        let mut benchmarks = IndexMap::new();
        let mut bench_dirs: Vec<PathBuf> = fs::read_dir(root.join(BENCH_DIR))
            .with_context(|| format!("read {}", root.join(BENCH_DIR).display()))?
            .map(|entry| entry.map(|e| e.path()))
            .collect::<std::io::Result<_>>()?;
        bench_dirs.sort();
        for dir in bench_dirs {
            let path = dir.join(BENCH_FILE);
            if !path.is_file() {
                continue;
            }
            let mut file: BenchFile = read_yaml(&path)?;
            file.app.dir = dir.join(&file.app.dir);
            file.app.bench_dir = dir.strip_prefix(root)?.to_path_buf();
            for mut benchmark in file.benchmarks {
                benchmark.app = file.app.name.clone();
                insert_unique(
                    &mut benchmarks,
                    benchmark.name.clone(),
                    benchmark,
                    "benchmark",
                )?;
            }
            insert_unique(&mut apps, file.app.name.clone(), file.app, "app")?;
        }

        let machine_path = root.join(MACHINE_FILE);
        let machine = if machine_path.is_file() {
            read_yaml(&machine_path)?
        } else {
            eprintln!("warning: no {MACHINE_FILE}, using {MACHINE_EXAMPLE_FILE}");
            read_yaml(&root.join(MACHINE_EXAMPLE_FILE))?
        };

        let config = Config {
            root: root.to_path_buf(),
            downloads: global.downloads,
            toolchains: global.toolchains,
            crates: global.crates,
            linux_kernels: global.linux_kernels,
            libhermit: global.libhermit,
            firmwares: global.firmwares,
            firecrackers: global.firecrackers,
            custom: global.custom,
            flavors,
            hypervisors,
            platforms,
            apps,
            benchmarks,
            machine,
        };
        config.validate()?;
        Ok(config)
    }

    /// Checks consistency across files: references resolve, referenced names exist,
    /// and fields required only for some kinds are present.
    /// Errors name the offending entity, e.g. "platform `qemu.hermit`".
    fn validate(&self) -> Result<()> {
        for (name, download) in &self.downloads {
            ensure!(
                download.extract || download.patches.is_empty(),
                "download `{name}`: patches need `extract: true`"
            );
        }
        for (name, krate) in &self.crates {
            self.check_refs(&krate.requires)
                .with_context(|| format!("crate `{name}`"))?;
        }
        for (name, custom) in &self.custom {
            self.check_custom(custom)
                .with_context(|| format!("custom `{name}`"))?;
        }
        for (id, flavor) in &self.flavors {
            self.check_flavor(flavor)
                .with_context(|| format!("flavor `{id}`"))?;
        }
        for (name, hypervisor) in &self.hypervisors {
            if let Some(bin) = &hypervisor.bin {
                self.check_ref(bin)
                    .with_context(|| format!("hypervisor `{name}`"))?;
            }
        }
        for (id, platform) in &self.platforms {
            self.check_platform(platform)
                .with_context(|| format!("platform `{id}`"))?;
        }
        for (name, app) in &self.apps {
            self.check_app(app)
                .with_context(|| format!("app `{name}`"))?;
        }
        let keywords = self.keywords();
        for (name, benchmark) in &self.benchmarks {
            BenchmarkKind::from_str(name, false)
                .map_err(anyhow::Error::msg)
                .with_context(|| format!("benchmark `{name}`: no harness implementation"))?;
            for exclude in &benchmark.exclude {
                for keyword in &exclude.filter {
                    ensure!(
                        keywords.contains(keyword.as_str()),
                        "benchmark `{name}`: unknown keyword `{keyword}` in exclude"
                    );
                }
            }
        }
        Ok(())
    }

    /// All tokens a keyword filter can match, i.e. the union of [`Self::tokens`].
    pub fn keywords(&self) -> HashSet<&str> {
        self.benchmarks
            .keys()
            .flat_map(|benchmark| {
                self.platforms
                    .keys()
                    .flat_map(move |platform| self.tokens(benchmark, platform))
            })
            .collect()
    }

    /// Tokens a keyword filter is matched against for one run: benchmark name, the
    /// platform ID and its parts, and the platform's tags.
    ///
    /// Panics if `platform` is unknown.
    pub fn tokens<'a>(&'a self, benchmark: &'a str, platform: &'a str) -> Vec<&'a str> {
        let mut tokens = vec![benchmark, platform];
        tokens.extend(platform.split('.'));
        tokens.extend(self.platforms[platform].tags.iter().map(String::as_str));
        tokens
    }

    /// Inputs without `/` and `{...}` placeholders in the command (except `{output}`)
    /// must be valid references.
    fn check_custom(&self, custom: &Custom) -> Result<()> {
        for input in custom.inputs.iter().filter(|i| !i.contains('/')) {
            self.check_ref(input)?;
        }
        let mut rest = custom.command.as_str();
        while let Some(start) = rest.find('{') {
            let end = rest[start..]
                .find('}')
                .with_context(|| format!("unclosed `{{` in command `{}`", custom.command))?;
            let placeholder = &rest[start + 1..start + end];
            if placeholder != "output" {
                self.check_ref(placeholder)?;
            }
            rest = &rest[start + end + 1..];
        }
        Ok(())
    }

    /// `requires` must resolve and the libhermit variant must exist.
    fn check_flavor(&self, flavor: &Flavor) -> Result<()> {
        self.check_refs(&flavor.requires)?;
        if let Some(libhermit) = flavor.container.as_ref().and_then(|c| c.libhermit.as_ref()) {
            ensure!(
                self.libhermit.contains_key(libhermit),
                "unknown libhermit `{libhermit}`"
            );
        }
        Ok(())
    }

    /// The image's flavor must exist, kind-specific image fields must be set, and all
    /// artifacts must resolve (hashes may refer to `{image}`).
    fn check_platform(&self, platform: &Platform) -> Result<()> {
        let image = &platform.image;
        ensure!(
            self.flavors.contains_key(&image.flavor),
            "unknown flavor `{}`",
            image.flavor
        );
        match image.kind {
            ImageKind::UbuntuQcow2 | ImageKind::UbuntuRaw => {
                ensure!(image.service.is_some(), "ubuntu images need a `service`")
            }
            ImageKind::MinimalInitrd => {
                let shim = image
                    .init_shim
                    .as_ref()
                    .context("minimal-initrd images need an `init-shim`")?;
                self.check_ref(shim)?;
            }
            ImageKind::Elf | ImageKind::HermitImage => {}
        }
        for artifact in platform.artifacts.values() {
            match artifact {
                ArtifactArg::Ref(reference) => self.check_ref(reference)?,
                ArtifactArg::Hash(hash) if hash.of == IMAGE_PLACEHOLDER => {}
                ArtifactArg::Hash(hash) => self.check_ref(&hash.of)?,
            }
        }
        Ok(())
    }

    /// The directory must exist, container apps need `binary` and `guest-mount`,
    /// host tools need a dockerfile and `extra-features` must name existing flavors.
    fn check_app(&self, app: &App) -> Result<()> {
        ensure!(
            app.dir.is_dir(),
            "directory {} not found",
            app.dir.display()
        );
        if app.kind == AppKind::Container {
            ensure!(app.binary.is_some(), "container apps need a `binary`");
            ensure!(
                app.guest_mount.is_some(),
                "container apps need a `guest-mount`"
            );
        }
        for tool in app.host_tools.keys() {
            let dockerfile = app.dockerfile(tool);
            ensure!(dockerfile.is_file(), "{} not found", dockerfile.display());
        }
        for flavor in app.extra_features.keys() {
            ensure!(
                self.flavors.contains_key(flavor),
                "unknown flavor `{flavor}` in extra-features"
            );
        }
        Ok(())
    }

    /// [`Self::check_ref`] for each reference.
    fn check_refs<'a>(&self, references: impl IntoIterator<Item = &'a String>) -> Result<()> {
        references.into_iter().try_for_each(|r| self.check_ref(r))
    }

    /// Checks that an artifact reference (`<section>.<name>[.<output>]`) resolves.
    fn check_ref(&self, reference: &str) -> Result<()> {
        let Some((section, name)) = reference.split_once('.') else {
            bail!("invalid reference `{reference}`, expected `<section>.<name>`");
        };
        let found = match section {
            "download" => self.downloads.contains_key(name),
            "toolchain" => self.toolchains.contains_key(name),
            "crate" => self.crates.contains_key(name),
            "custom" => self.custom.contains_key(name),
            "libhermit" => self.libhermit.contains_key(name),
            "firmware" => self.firmwares.contains_key(name),
            "firecracker" => self.firecrackers.contains_key(name),
            "linux-kernel" => name.split_once('.').is_some_and(|(kernel, output)| {
                self.linux_kernels
                    .get(kernel)
                    .is_some_and(|k| k.outputs.iter().any(|o| o.as_str() == output))
            }),
            _ => bail!("unknown section `{section}` in reference `{reference}`"),
        };
        ensure!(found, "unknown reference `{reference}`");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_config_loads() {
        let config = Config::load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        assert!(config
            .platforms
            .contains_key("firecracker.linux-minimal.sev-bzimage"));
        assert!(config.flavors.contains_key("hermit.uhyve"));
        assert_eq!(config.benchmarks["scaling"].app, "hello");
    }
}
