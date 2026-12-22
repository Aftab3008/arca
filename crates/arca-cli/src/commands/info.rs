use arca_core::Engine;

pub(super) fn execute(engine: &Engine) {
    println!("Arca {}", env!("CARGO_PKG_VERSION"));
    println!("runtime root: {}", engine.runtime_root().display());
    println!("OCI runtime: {}", engine.runtime_executable().display());
}
