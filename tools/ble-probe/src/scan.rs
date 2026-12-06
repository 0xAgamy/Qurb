//! `scan`: stream LE advertisements as JSON lines.

use std::collections::{BTreeMap, HashSet};
use std::io::Write;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result};
use bluer::{Adapter, AdapterEvent, Address, DiscoveryFilter, DiscoveryTransport};
use chrono::Utc;
use futures::{pin_mut, StreamExt};
use uuid::Uuid;

use crate::adapter;
use crate::capture::CaptureWriter;
use crate::hex;
use crate::record::{DeviceRecord, EventKind};

/// Options for one scan run.
pub struct Options {
    /// Adapter name; defaults to BlueZ's default adapter.
    pub adapter: Option<String>,
    /// Stop after this long; `None` runs until Ctrl-C.
    pub duration: Option<Duration>,
    /// Only report advertisements carrying this service UUID.
    pub uuid: Option<Uuid>,
    /// Directory receiving the `.jsonl` capture.
    pub out_dir: PathBuf,
}

/// Scans LE advertisements until `duration` elapses or Ctrl-C is pressed.
pub async fn run(options: Options) -> Result<()> {
    let adapter = adapter::open(options.adapter.as_deref()).await?;
    adapter
        .set_discovery_filter(DiscoveryFilter {
            transport: DiscoveryTransport::Le,
            // Report repeated advertisements too; without this BlueZ collapses them and the
            // capture cannot show how often, or how promptly, a peer is seen.
            duplicate_data: true,
            ..Default::default()
        })
        .await
        .context("failed to restrict discovery to LE")?;

    let mut out = CaptureWriter::create(&options.out_dir, Utc::now())?;
    tracing::info!(
        path = %out.path().display(),
        uuid = ?options.uuid,
        "scanning; press Ctrl-C to stop"
    );

    let events = adapter
        .discover_devices_with_changes()
        .await
        .context("failed to start discovery")?;
    pin_mut!(events);

    let deadline = options
        .duration
        .map(|duration| tokio::time::Instant::now() + duration);
    tokio::select! {
        result = async {
            let mut seen = HashSet::new();
            while let Some(event) = events.next().await {
                handle_event(&adapter, event, &mut seen, options.uuid, &mut out).await?;
            }
            Ok::<(), anyhow::Error>(())
        } => result?,
        _ = async {
            match deadline {
                Some(deadline) => tokio::time::sleep_until(deadline).await,
                None => std::future::pending::<()>().await,
            }
        } => tracing::info!("scan duration elapsed"),
        _ = tokio::signal::ctrl_c() => tracing::info!("interrupted"),
    }
    Ok(())
}

/// Turns one BlueZ event into at most one capture line.
async fn handle_event(
    adapter: &Adapter,
    event: AdapterEvent,
    seen: &mut HashSet<Address>,
    filter: Option<Uuid>,
    out: &mut CaptureWriter,
) -> Result<()> {
    match event {
        AdapterEvent::DeviceAdded(address) => {
            // BlueZ re-emits this event for every property change, so track first sightings.
            let event = if seen.insert(address) {
                EventKind::DeviceAdded
            } else {
                EventKind::PropertyChanged
            };
            match snapshot(adapter, address, event).await {
                Ok(record) if filter.is_none_or(|uuid| record.matches_uuid(&uuid)) => {
                    emit(&record, out)
                }
                Ok(_) => Ok(()),
                Err(err) => {
                    // Properties can vanish between the event and the reads; keep scanning.
                    tracing::warn!(%address, %err, "skipping device whose properties are unavailable");
                    Ok(())
                }
            }
        }
        AdapterEvent::DeviceRemoved(address) => {
            seen.remove(&address);
            emit(&DeviceRecord::removed(Utc::now(), address.to_string()), out)
        }
        _ => Ok(()),
    }
}

/// Reads everything an advertisement can carry from BlueZ.
async fn snapshot(adapter: &Adapter, address: Address, event: EventKind) -> Result<DeviceRecord> {
    let device = adapter
        .device(address)
        .with_context(|| format!("failed to open device {address}"))?;

    let address_type = device
        .address_type()
        .await
        .context("failed to read address type")?
        .to_string();
    let name = device.name().await.context("failed to read name")?;
    let mut uuids: Vec<String> = device
        .uuids()
        .await
        .context("failed to read service UUIDs")?
        .unwrap_or_default()
        .iter()
        .map(Uuid::to_string)
        .collect();
    uuids.sort_unstable();
    let service_data: BTreeMap<String, String> = device
        .service_data()
        .await
        .context("failed to read service data")?
        .unwrap_or_default()
        .iter()
        .map(|(uuid, data)| (uuid.to_string(), hex::encode(data)))
        .collect();
    let manufacturer_data: BTreeMap<String, String> = device
        .manufacturer_data()
        .await
        .context("failed to read manufacturer data")?
        .unwrap_or_default()
        .iter()
        .map(|(company, data)| (format!("0x{company:04x}"), hex::encode(data)))
        .collect();
    let rssi = device.rssi().await.context("failed to read RSSI")?;
    let tx_power = device.tx_power().await.context("failed to read TX power")?;

    Ok(DeviceRecord {
        ts: Utc::now(),
        event,
        address: address.to_string(),
        address_type: Some(address_type),
        name,
        uuids,
        service_data,
        manufacturer_data,
        rssi,
        tx_power,
    })
}

/// Writes the record to stdout and to the capture file.
fn emit(record: &DeviceRecord, out: &mut CaptureWriter) -> Result<()> {
    let line = serde_json::to_string(record).context("failed to serialize the device record")?;
    writeln!(std::io::stdout(), "{line}").context("failed to write to stdout")?;
    out.append_line(&line)
}
