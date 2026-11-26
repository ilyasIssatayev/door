//! Explicit stack budgets and native task names for Rust workers.

use esp_idf_svc::hal::task::thread::ThreadSpawnConfiguration;
use std::ffi::CStr;

pub fn spawn(
    name: &'static CStr,
    stack_bytes: usize,
    work: impl FnOnce() + Send + 'static,
) -> anyhow::Result<()> {
    // Rust's thread name alone does not name the underlying ESP-IDF task.
    // Configure that name before creation so crash reports identify the worker.
    let previous = ThreadSpawnConfiguration::get().unwrap_or_default();
    ThreadSpawnConfiguration {
        name: Some(name),
        stack_size: stack_bytes,
        ..ThreadSpawnConfiguration::default()
    }
    .set()?;
    let spawned = std::thread::Builder::new()
        .name(name.to_string_lossy().into_owned())
        .stack_size(stack_bytes)
        .spawn(move || {
            log::info!(
                "Worker {}: stack {} bytes",
                name.to_string_lossy(),
                stack_bytes
            );
            work();
        });
    let restored = previous.set();
    spawned?;
    restored?;
    Ok(())
}
