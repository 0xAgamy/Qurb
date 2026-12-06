//! Scan records, serialized as one JSON object per line.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::Serialize;
use uuid::Uuid;

/// What happened to the device in this line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    /// The first advertisement seen from this address in this scan.
    DeviceAdded,
    /// BlueZ reported changed properties, typically a new RSSI.
    PropertyChanged,
    /// The device left BlueZ's device list.
    DeviceRemoved,
}

/// One line of a `ble-*.jsonl` capture.
#[derive(Debug, Serialize)]
pub struct DeviceRecord {
    /// UTC time at which the probe handled the event.
    pub ts: DateTime<Utc>,
    pub event: EventKind,
    /// Device address, e.g. `AA:BB:CC:DD:EE:FF`.
    pub address: String,
    /// BlueZ address type (`public`, `random`, ...).
    pub address_type: Option<String>,
    /// Remote name, once BlueZ has resolved one.
    pub name: Option<String>,
    /// Advertised 128-bit service UUIDs, sorted.
    pub uuids: Vec<String>,
    /// Service data keyed by service UUID, values in lowercase hex.
    pub service_data: BTreeMap<String, String>,
    /// Manufacturer data keyed by company identifier, values in lowercase hex.
    pub manufacturer_data: BTreeMap<String, String>,
    /// Signal strength in dBm; `null` for cached devices that are out of range.
    pub rssi: Option<i16>,
    /// Advertised TX power in dBm, when the advertisement carries it.
    pub tx_power: Option<i16>,
}

impl DeviceRecord {
    /// A record for a device that left BlueZ's list and has no properties to read anymore.
    pub fn removed(ts: DateTime<Utc>, address: String) -> Self {
        Self {
            ts,
            event: EventKind::DeviceRemoved,
            address,
            address_type: None,
            name: None,
            uuids: Vec::new(),
            service_data: BTreeMap::new(),
            manufacturer_data: BTreeMap::new(),
            rssi: None,
            tx_power: None,
        }
    }

    /// Whether the advertisement carries `uuid`, either as a service UUID or as service data.
    pub fn matches_uuid(&self, uuid: &Uuid) -> bool {
        let uuid = uuid.to_string();
        self.uuids.contains(&uuid) || self.service_data.contains_key(&uuid)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const UUID: &str = "6d2f9c1e-6a1b-4f2e-9c3d-8a7b6c5d4e3f";

    fn record() -> DeviceRecord {
        DeviceRecord {
            ts: DateTime::from_timestamp(0, 0).unwrap(),
            event: EventKind::DeviceAdded,
            address: "AA:BB:CC:DD:EE:FF".to_string(),
            address_type: Some("public".to_string()),
            name: Some("phone".to_string()),
            uuids: vec![UUID.to_string()],
            service_data: BTreeMap::from([(UUID.to_string(), "0102".to_string())]),
            manufacturer_data: BTreeMap::from([("0x004c".to_string(), "ff".to_string())]),
            rssi: Some(-60),
            tx_power: None,
        }
    }

    #[test]
    fn serializes_one_flat_object_with_hex_payloads() {
        let json = serde_json::to_value(record()).unwrap();

        assert_eq!(json["event"], "device_added");
        assert_eq!(json["address"], "AA:BB:CC:DD:EE:FF");
        assert_eq!(json["rssi"], -60);
        assert!(json["tx_power"].is_null());
        assert_eq!(json["service_data"][UUID], "0102");
        assert_eq!(json["manufacturer_data"]["0x004c"], "ff");
        assert_eq!(json["ts"], "1970-01-01T00:00:00Z");
    }

    #[test]
    fn matches_the_uuid_in_the_list_or_in_service_data() {
        let uuid = UUID.parse().unwrap();
        assert!(record().matches_uuid(&uuid));

        let mut in_list_only = record();
        in_list_only.service_data.clear();
        assert!(in_list_only.matches_uuid(&uuid));

        let mut in_service_data_only = record();
        in_service_data_only.uuids.clear();
        assert!(in_service_data_only.matches_uuid(&uuid));

        let other = "0000fff0-0000-1000-8000-00805f9b34fb".parse().unwrap();
        assert!(!record().matches_uuid(&other));
    }

    #[test]
    fn removal_records_carry_only_time_event_and_address() {
        let removed =
            DeviceRecord::removed(DateTime::from_timestamp(0, 0).unwrap(), "AA".to_string());

        assert_eq!(removed.event, EventKind::DeviceRemoved);
        assert!(removed.uuids.is_empty());
        assert!(removed.rssi.is_none());
    }
}
