//! `ble-probe` — BLE research probe for Phase 0 spike S1.
//!
//! Answers two questions with real hardware: what a Linux BLE advertiser can carry, and what a
//! Linux scanner can see and record about nearby LE advertisements.
//!
//! - `scan` prints one JSON line per LE event and appends the same lines to
//!   `docs/captures/ble-<timestamp>.jsonl` (git-ignored).
//! - `advertise` registers a BlueZ LE advertisement carrying a custom 128-bit service UUID and a
//!   small service-data payload, and keeps it alive until stopped.
//!
//! Spike code: nothing here is imported by production crates.

mod adapter;
mod advertise;
mod capture;
mod hex;
mod record;
mod scan;

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::{Args, Parser, Subcommand};
use tracing_subscriber::EnvFilter;
use uuid::Uuid;

/// BLE advertising/scanning probe for spike S1.
#[derive(Debug, Parser)]
#[command(name = "ble-probe", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Scan for LE advertisements and write one JSON object per event.
    Scan(ScanArgs),
    /// Advertise a custom 128-bit service UUID carrying optional service data.
    Advertise(AdvertiseArgs),
}

#[derive(Debug, Args)]
struct ScanArgs {
    /// Adapter to use (e.g. `hci0`); defaults to BlueZ's default adapter.
    #[arg(long, value_name = "NAME")]
    adapter: Option<String>,
    /// Stop after this many seconds; defaults to running until Ctrl-C.
    #[arg(long, value_name = "SECONDS")]
    duration: Option<u64>,
    /// Only report devices advertising this 128-bit service UUID.
    #[arg(long, value_name = "UUID")]
    uuid: Option<Uuid>,
    /// Directory for the `.jsonl` capture, created if missing.
    #[arg(long, value_name = "DIR", default_value = "docs/captures")]
    out_dir: PathBuf,
}

#[derive(Debug, Args)]
struct AdvertiseArgs {
    /// Adapter to use (e.g. `hci0`); defaults to BlueZ's default adapter.
    #[arg(long, value_name = "NAME")]
    adapter: Option<String>,
    /// 128-bit service UUID to advertise.
    #[arg(long, value_name = "UUID")]
    uuid: Uuid,
    /// Service data as hex, e.g. `0102ff`; the controller limits the total payload.
    #[arg(long, value_name = "HEX", default_value = "")]
    data: String,
    /// Optional local name to include in the advertisement.
    #[arg(long, value_name = "NAME")]
    name: Option<String>,
    /// Stop advertising after this many seconds; defaults to running until Ctrl-C.
    #[arg(long, value_name = "SECONDS")]
    duration: Option<u64>,
}

#[tokio::main]
async fn main() -> Result<()> {
    init_logging();
    match Cli::parse().command {
        Command::Scan(args) => {
            scan::run(scan::Options {
                adapter: args.adapter,
                duration: args.duration.map(Duration::from_secs),
                uuid: args.uuid,
                out_dir: args.out_dir,
            })
            .await
        }
        Command::Advertise(args) => {
            // Fail on a malformed payload before touching Bluetooth.
            let data = hex::decode(&args.data).context("invalid --data hex")?;
            advertise::run(
                args.adapter.as_deref(),
                args.uuid,
                &data,
                args.name.as_deref(),
                args.duration.map(Duration::from_secs),
            )
            .await
        }
    }
}

/// Logs diagnostics to stderr, honoring `RUST_LOG` (default: `info`).
fn init_logging() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();
}
