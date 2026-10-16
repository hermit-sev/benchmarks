//! Where artifacts and results live. All paths are relative to the repo root.

use std::path::{Path, PathBuf};

use indexmap::IndexMap;

use super::{
    App, AppKind, ContainerBuild, Crate, Flavor, HashOf, Image, ImageKind, IMAGE_PLACEHOLDER,
};

const BUILD_DIR: &str = "build";
const RESULTS_DIR: &str = "results";

/// Path of an artifact reference. Panics if the reference doesn't resolve, which
/// [`Config::load`](super::Config::load) rules out for references from the config.
pub fn artifact_path(crates: &IndexMap<String, Crate>, reference: &str) -> PathBuf {
    let build = Path::new(BUILD_DIR);
    let (section, name) = reference
        .split_once('.')
        .unwrap_or_else(|| panic!("invalid reference `{reference}`"));
    match section {
        "download" => build.join("downloads").join(name),
        "toolchain" => build.join("toolchains").join(format!("{name}.stamp")),
        "crate" => {
            let krate = &crates[name];
            let mut path = crate_target_dir(name);
            if let Some(target) = &krate.target {
                path.push(target);
            }
            path.join("release").join(&krate.bin)
        }
        "custom" => build.join(name),
        "libhermit" => build.join("libhermit").join(name).join("libhermit.a"),
        "firmware" => build.join("firmware").join(format!("{name}.bin")),
        "firecracker" => build.join("firecracker").join(name),
        "linux-kernel" => {
            let (kernel, output) = name
                .split_once('.')
                .unwrap_or_else(|| panic!("invalid reference `{reference}`"));
            build.join("linux-kernel").join(kernel).join(output)
        }
        _ => panic!("invalid reference `{reference}`"),
    }
}

/// Path of a hash file. `image` is substituted for `{image}`.
pub fn hash_path(crates: &IndexMap<String, Crate>, hash: &HashOf, image: &Path) -> PathBuf {
    let of = if hash.of == IMAGE_PLACEHOLDER {
        image.to_path_buf()
    } else {
        artifact_path(crates, &hash.of)
    };
    let mut path = of.into_os_string();
    path.push(".");
    path.push(hash.hash.as_str());
    path.into()
}

/// Guest image of `app` built with `flavor`. Panics if `app` is a container app and
/// `flavor` can't build those.
pub fn image_path(app: &App, image: &Image, flavor: &Flavor) -> PathBuf {
    let dir = app_dir(&app.name).join(&image.flavor);
    let service_stem = || {
        let service = image
            .service
            .as_deref()
            .expect("ubuntu images have a service");
        Path::new(service)
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .into_owned()
    };
    match image.kind {
        ImageKind::Elf => match app.kind {
            AppKind::Rust => rust_app_path(&app.name, &image.flavor),
            AppKind::Container => {
                let container = flavor.container.as_ref().unwrap_or_else(|| {
                    panic!("flavor `{}` can't build container apps", image.flavor)
                });
                let binary = app.binary.as_deref().expect("container apps have a binary");
                tree_path(&app.name, container).join(binary)
            }
        },
        ImageKind::UbuntuQcow2 => dir.join(format!("ubuntu-{}.qcow2", service_stem())),
        ImageKind::UbuntuRaw => dir.join(format!("ubuntu-{}.raw", service_stem())),
        ImageKind::MinimalInitrd => dir.join("initrd.img"),
        ImageKind::HermitImage => match app.kind {
            AppKind::Rust => rust_app_path(&app.name, &image.flavor),
            AppKind::Container => dir.join(format!("{}.hermit", app.name)),
        },
    }
}

/// Binary of a rust app built for a flavor.
pub fn rust_app_path(app: &str, flavor: &str) -> PathBuf {
    app_dir(app).join(flavor).join(app)
}

/// Built tree of a container app. Flavors with identical container settings share it.
pub fn tree_path(app: &str, container: &ContainerBuild) -> PathBuf {
    let mut name = format!("tree-{}", container.mode);
    if let Some(libhermit) = &container.libhermit {
        name = format!("{name}-{libhermit}");
    }
    app_dir(app).join(name)
}

/// Built tree of a container app's host tool.
pub fn host_tool_tree(app: &str, tool: &str) -> PathBuf {
    app_dir(app).join(tool)
}

pub fn results_dir() -> PathBuf {
    PathBuf::from(RESULTS_DIR)
}

pub fn result_path(run_id: &str) -> PathBuf {
    results_dir().join(format!("{run_id}.json"))
}

/// Out-of-tree build directory of a Linux kernel.
pub fn linux_kernel_obj_dir(name: &str) -> PathBuf {
    Path::new(BUILD_DIR)
        .join("linux-kernel")
        .join(name)
        .join("obj")
}

/// Cargo target directory of a crate entry. Separate per entry, so entries building
/// the same crate with different features don't overwrite each other's binary.
pub fn crate_target_dir(name: &str) -> PathBuf {
    Path::new(BUILD_DIR).join("crates").join(name)
}

fn app_dir(app: &str) -> PathBuf {
    Path::new(BUILD_DIR).join("apps").join(app)
}
