//! Minimal external OCI runtime example. Use arca-monitor for supervised execution.

use arca_runtime::{CreateContainerRequest, Runtime, RuntimeConfig};
use std::{error::Error, path::PathBuf};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [id, bundle] = args.as_slice() else {
        return Err("usage: run_bundle <container-id> <oci-bundle>".into());
    };
    let root = std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|value| !value.is_empty())
        .ok_or("XDG_RUNTIME_DIR is required for the rootless example")?;
    let runtime = Runtime::new(RuntimeConfig::new(
        PathBuf::from(root).join("arca/runtime-example"),
    ));
    let request = CreateContainerRequest::new(id.to_str().ok_or("non-UTF-8 container ID")?, bundle);
    let container = runtime.create_container(request)?;
    println!("created {} with PID {}", container.id(), container.pid());
    let started = container.start();
    // This example deliberately removes even a still-running workload.
    container.delete(true)?;
    started?;
    println!("deleted container state");
    Ok(())
}
