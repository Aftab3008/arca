//! Minimal create, start, and delete example using youki's `libcontainer`.
//!
//! The bundle must contain an OCI `config.json` and a root filesystem. Rootless
//! operation also requires suitable user-namespace mappings in that config.

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use libcontainer::container::builder::ContainerBuilder;
use libcontainer::syscall::syscall::SyscallType;

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let Some(container_id) = args.next() else {
        bail!(
            "usage: cargo run -p arca-runtime --example run_bundle -- <container-id> <oci-bundle>"
        );
    };
    let Some(bundle) = args.next() else {
        bail!(
            "usage: cargo run -p arca-runtime --example run_bundle -- <container-id> <oci-bundle>"
        );
    };
    if args.next().is_some() {
        bail!(
            "usage: cargo run -p arca-runtime --example run_bundle -- <container-id> <oci-bundle>"
        );
    }

    let container_id = container_id
        .into_string()
        .map_err(|_| anyhow::anyhow!("container ID must be valid UTF-8"))?;
    let bundle = PathBuf::from(bundle);
    let runtime_root = runtime_root()?;
    std::fs::create_dir_all(&runtime_root)
        .with_context(|| format!("failed to create runtime root {}", runtime_root.display()))?;

    let (mut container, _foreground_pty) =
        ContainerBuilder::new(container_id, SyscallType::default())
            .with_root_path(&runtime_root)?
            .validate_id()?
            .as_init(bundle)
            .with_systemd(false)
            .with_detach(true)
            .build()
            .context("failed to create container")?;

    println!("created {}: {}", container.id(), container.status());

    container.start().context("failed to start container")?;
    println!("started {}: {}", container.id(), container.status());

    // This focused example force-deletes a workload that has not exited yet.
    // Production code must supervise and reap it first.
    container
        .delete(true)
        .context("failed to delete container")?;
    println!("deleted container state");

    Ok(())
}

fn runtime_root() -> Result<PathBuf> {
    let xdg_runtime_dir = std::env::var_os("XDG_RUNTIME_DIR")
        .context("XDG_RUNTIME_DIR is required for the rootless example")?;
    Ok(PathBuf::from(xdg_runtime_dir).join("arca/runtime-example"))
}
