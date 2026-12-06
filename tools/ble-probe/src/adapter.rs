//! Adapter selection shared by the subcommands.

use anyhow::{Context, Result};
use bluer::{Adapter, Session};

/// Connects to BlueZ over D-Bus and returns the requested adapter (or BlueZ's default), powered on.
pub async fn open(name: Option<&str>) -> Result<Adapter> {
    let session = Session::new()
        .await
        .context("failed to connect to BlueZ over D-Bus (is bluetoothd running?)")?;
    let adapter = match name {
        Some(name) => session
            .adapter(name)
            .with_context(|| format!("no Bluetooth adapter named {name}"))?,
        None => session
            .default_adapter()
            .await
            .context("no default Bluetooth adapter (is one available?)")?,
    };
    // A powered-off adapter silently produces no advertisements and no scan results.
    adapter
        .set_powered(true)
        .await
        .with_context(|| format!("failed to power on adapter {}", adapter.name()))?;
    Ok(adapter)
}
