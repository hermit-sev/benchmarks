//! The benchmark × platform matrix: which runs exist, which of them can run on this
//! machine, and selecting runs with filters.
//!
//! A run ID is `<benchmark>@<platform>`, e.g. `hello@qemu.hermit`.

use std::collections::HashSet;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{bail, Result};
use clap::ValueEnum;

use crate::benchmarks::BenchmarkKind;
use crate::cli::RunArgs;
use crate::config::{
    paths, AppKind, ArtifactArg, Config, ImageKind, Machine, MachineCapability, PlatformCapability,
};

/// Everything needed to execute one run.
pub struct Invocation {
    pub args: RunArgs,
    /// Seconds.
    pub timeout: u64,
    /// Command the run is wrapped in, e.g. `systemd-run ... --`.
    pub run_prefix: Vec<String>,
    /// Command executed after the run.
    pub post_run: Vec<String>,
    /// Binaries the benchmark runs on the host.
    pub host_tools: Vec<PathBuf>,
}

impl Invocation {
    /// Files that have to be built before the run.
    pub fn artifacts(&self) -> Vec<&Path> {
        let args = &self.args;
        [
            &args.hermit_image,
            &args.gramine_executable,
            &args.loader,
            &args.disk,
            &args.kernel,
            &args.initramfs,
            &args.hypervisor_bin,
            &args.kernel_hash,
            &args.initrd_hash,
        ]
        .into_iter()
        .flatten()
        .chain(&self.host_tools)
        .map(PathBuf::as_path)
        .collect()
    }
}

pub struct Entry<'a> {
    pub id: String,
    pub benchmark: &'a str,
    pub platform: &'a str,
    pub status: Status<'a>,
    tokens: Vec<&'a str>,
}
impl Entry<'_> {
    /// Resolves the run into harness arguments, with paths relative to the repo root.
    ///
    /// Panics for [`Status::Unsupported`] runs.
    pub fn invocation(&self, config: &Config) -> Result<Invocation> {
        let benchmark = &config.benchmarks[self.benchmark];
        let app = &config.apps[&benchmark.app];
        let platform = &config.platforms[self.platform];
        let flavor = &config.flavors[&platform.image.flavor];
        let hypervisor = &config.hypervisors[&platform.hypervisor];

        let memory_mib = benchmark
            .memory_mib
            .iter()
            .copied()
            .filter(|&size| size >= platform.min_memory_mib)
            .collect();
        let mut args = RunArgs {
            platform: platform.harness_platform.clone(),
            benchmark: BenchmarkKind::from_str(self.benchmark, false)
                .map_err(anyhow::Error::msg)?,
            iterations: benchmark.iterations,
            measurement_time: benchmark.measurement_time.map(Duration::from_secs),
            memory_mib,
            cpus: benchmark.cpus.clone(),
            out_file: paths::result_path(&self.id),
            hermit_image: None,
            gramine_executable: None,
            loader: None,
            disk: None,
            kernel: None,
            initramfs: None,
            concurrency: benchmark.params.concurrency.clone(),
            hypervisor_bin: hypervisor
                .bin
                .as_ref()
                .map(|bin| paths::artifact_path(&config.crates, bin)),
            app_folder_host: None,
            sev: platform.sev,
            kernel_hash: None,
            initrd_hash: None,
        };

        let image = paths::image_path(app, &platform.image, flavor);
        set_path(&mut args, &platform.image.arg, image.clone())?;
        for (flag, artifact) in &platform.artifacts {
            let path = match artifact {
                ArtifactArg::Ref(reference) => paths::artifact_path(&config.crates, reference),
                ArtifactArg::Hash(hash) => paths::hash_path(&config.crates, hash, &image),
            };
            set_path(&mut args, flag, path)?;
        }
        if platform.image.kind == ImageKind::Elf
            && app.needs.contains(&PlatformCapability::AppFolder)
        {
            let container = flavor.container.as_ref();
            let container = container.expect("app-folder apps are container apps");
            args.app_folder_host = Some(paths::tree_path(&app.name, container));
        }

        let results_dir = paths::results_dir();
        let post_run = hypervisor
            .post_run
            .iter()
            .map(|arg| {
                arg.replace("{run-id}", &self.id)
                    .replace("{out-dir}", &results_dir.to_string_lossy())
            })
            .collect();

        Ok(Invocation {
            args,
            timeout: benchmark.timeout,
            run_prefix: benchmark.run_prefix.clone(),
            post_run,
            host_tools: app
                .host_tools
                .iter()
                .map(|(name, binary)| paths::host_tool_tree(&app.name, name).join(binary))
                .collect(),
        })
    }
}

/// Sets the [`RunArgs`] field of a harness flag (without `--`) that takes a path.
fn set_path(args: &mut RunArgs, flag: &str, path: PathBuf) -> Result<()> {
    let field = match flag {
        "hermit-image" => &mut args.hermit_image,
        "gramine-executable" => &mut args.gramine_executable,
        "loader" => &mut args.loader,
        "disk" => &mut args.disk,
        "kernel" => &mut args.kernel,
        "initramfs" => &mut args.initramfs,
        "kernel-hash" => &mut args.kernel_hash,
        "initrd-hash" => &mut args.initrd_hash,
        _ => bail!("unknown harness flag `{flag}`"),
    };
    *field = Some(path);
    Ok(())
}

/// Why a run is (not) runnable, most fundamental reason first.
pub enum Status<'a> {
    Runnable,
    /// The platform has `default: false`; runnable when named explicitly.
    OptIn,
    /// This machine lacks a capability the platform requires.
    Unavailable(MachineCapability),
    /// Excluded in `bench.yaml`, with the given reason.
    Excluded(&'a str),
    /// The app can't be built for or run on the platform.
    Unsupported(String),
}

/// The alternate form (`{:#}`) adds ANSI colors.
impl fmt::Display for Status<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const GREEN: &str = "\x1b[32m";
        const BLUE: &str = "\x1b[34m";
        const YELLOW: &str = "\x1b[33m";
        const RED: &str = "\x1b[31m";
        const RESET: &str = "\x1b[0m";

        let (color, text) = match self {
            Status::Runnable => (GREEN, "runnable".to_string()),
            Status::OptIn => (BLUE, "opt-in: name the platform explicitly".to_string()),
            Status::Unavailable(capability) => (RED, format!("unavailable: needs {capability}")),
            Status::Excluded(reason) => (YELLOW, format!("excluded: {reason}")),
            Status::Unsupported(reason) => (RED, format!("unsupported: {reason}")),
        };
        if f.alternate() {
            write!(f, "{color}{text}{RESET}")
        } else {
            f.write_str(&text)
        }
    }
}

/// A command-line filter. A run is selected if it matches all keywords, or any
/// selector. Keywords and selectors can't be mixed.
pub enum Filter {
    /// Matches if it equals one of the run's tokens (see [`Config::tokens`]).
    Keyword(String),
    /// Glob (`*`, `?`) matched against the run ID.
    Selector(String),
}

impl Filter {
    /// Parses filter arguments: anything containing `@`, `*` or `?` is a selector,
    /// everything else a keyword. Fails on keywords that match no run, and when
    /// keywords and selectors are mixed.
    pub fn parse_all(config: &Config, args: &[String]) -> Result<Vec<Filter>> {
        let keywords = config.keywords();
        let filters: Vec<Filter> = args
            .iter()
            .map(|arg| {
                if arg.contains(['@', '*', '?']) {
                    Ok(Filter::Selector(arg.clone()))
                } else if keywords.contains(arg.as_str())
                    || config
                        .benchmarks
                        .keys()
                        .any(|b| b.starts_with(arg.as_str()))
                {
                    Ok(Filter::Keyword(arg.clone()))
                } else {
                    bail!("unknown keyword `{arg}`")
                }
            })
            .collect::<Result<_>>()?;
        let selectors = filters
            .iter()
            .filter(|f| matches!(f, Filter::Selector(_)))
            .count();
        if selectors != 0 && selectors != filters.len() {
            bail!("keywords and run-ID selectors can't be mixed");
        }
        Ok(filters)
    }

    fn matches(&self, entry: &Entry) -> bool {
        match self {
            Filter::Keyword(keyword) => {
                entry.tokens.contains(&keyword.as_str()) || entry.benchmark.starts_with(keyword)
            }
            Filter::Selector(pattern) => glob_match(pattern, &entry.id),
        }
    }

    /// Whether this filter spells out the entry's platform, without wildcards (for
    /// opt-in platforms).
    fn names_platform(&self, entry: &Entry) -> bool {
        match self {
            Filter::Keyword(keyword) => keyword == entry.platform,
            Filter::Selector(pattern) => pattern
                .split_once('@')
                .is_some_and(|(_, platform)| platform == entry.platform),
        }
    }
}

/// Capabilities of this machine: detected from sysfs, overridden by `machine.yaml`.
pub fn machine_capabilities(machine: &Machine) -> HashSet<MachineCapability> {
    let candidates = [
        (
            MachineCapability::SevSnp,
            "/sys/module/kvm_amd/parameters/sev_snp",
        ),
        (
            MachineCapability::Tdx,
            "/sys/module/kvm_intel/parameters/tdx",
        ),
    ];
    candidates
        .into_iter()
        .filter(
            |(capability, path)| match machine.capabilities.get(capability) {
                Some(&enabled) => enabled,
                None => fs::read_to_string(path).is_ok_and(|v| matches!(v.trim(), "Y" | "1")),
            },
        )
        .map(|(capability, _)| capability)
        .collect()
}

/// All benchmark × platform combinations, in config order.
pub fn build<'a>(config: &'a Config, capabilities: &HashSet<MachineCapability>) -> Vec<Entry<'a>> {
    let mut entries = Vec::new();
    for (benchmark_name, benchmark) in &config.benchmarks {
        let app = &config.apps[&benchmark.app];
        for (platform_id, platform) in &config.platforms {
            let tokens = config.tokens(benchmark_name, platform_id);
            let flavor = &platform.image.flavor;
            let container_mode = config.flavors[flavor].container.as_ref().map(|c| &c.mode);
            let missing_capability = app.needs.iter().find(|n| !platform.provides.contains(n));
            let exclude = benchmark
                .exclude
                .iter()
                .find(|e| e.filter.iter().all(|k| tokens.contains(&k.as_str())));
            let unavailable = platform.requires.iter().find(|r| !capabilities.contains(r));

            let status = if app.kind == AppKind::Container
                && !container_mode.is_some_and(|mode| app.dockerfile(mode).is_file())
            {
                Status::Unsupported(format!("no container for flavor `{flavor}`"))
            } else if let Some(capability) = missing_capability {
                Status::Unsupported(format!("platform doesn't provide {capability}"))
            } else if let Some(exclude) = exclude {
                Status::Excluded(&exclude.reason)
            } else if let Some(&capability) = unavailable {
                Status::Unavailable(capability)
            } else if !platform.default {
                Status::OptIn
            } else {
                Status::Runnable
            };

            entries.push(Entry {
                id: format!("{benchmark_name}@{platform_id}"),
                benchmark: benchmark_name,
                platform: platform_id,
                status,
                tokens,
            });
        }
    }
    entries
}

/// Keeps the entries matching all keywords or any selector. Opt-in entries
/// become runnable if a filter names their platform explicitly.
pub fn select<'a>(entries: Vec<Entry<'a>>, filters: &[Filter]) -> Vec<Entry<'a>> {
    let has_selectors = filters.iter().any(|f| matches!(f, Filter::Selector(_)));
    entries
        .into_iter()
        .filter(|entry| {
            if has_selectors {
                filters.iter().any(|f| f.matches(entry))
            } else {
                filters.iter().all(|f| f.matches(entry))
            }
        })
        .map(|mut entry| {
            if matches!(entry.status, Status::OptIn)
                && filters.iter().any(|f| f.names_platform(&entry))
            {
                entry.status = Status::Runnable;
            }
            entry
        })
        .collect()
}

/// Matches `text` against a glob pattern supporting `*` (any sequence) and `?` (any character).
fn glob_match(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let (mut p, mut t) = (0, 0);
    // Position after the last `*` and the text position it currently matches up to.
    let mut backtrack: Option<(usize, usize)> = None;
    while t < text.len() {
        match pattern.get(p) {
            Some('*') => {
                backtrack = Some((p + 1, t));
                p += 1;
            }
            Some(&c) if c == '?' || c == text[t] => {
                p += 1;
                t += 1;
            }
            _ => match backtrack {
                Some((star_p, star_t)) => {
                    p = star_p;
                    t = star_t + 1;
                    backtrack = Some((star_p, star_t + 1));
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob() {
        assert!(glob_match(
            "network-*@firecracker.*",
            "network-send@firecracker.hermit"
        ));
        assert!(glob_match("*@*.*.sev", "hello@uhyve.hermit.sev"));
        assert!(glob_match("hello@qemu.hermit", "hello@qemu.hermit"));
        assert!(glob_match("h?llo@*", "hello@qemu.hermit"));
        assert!(!glob_match(
            "*@*.*.sev",
            "hello@firecracker.linux-minimal.sev-bzimage"
        ));
        assert!(!glob_match("hello@qemu.*", "hello@qemu-microvm.hermit"));
    }
}
