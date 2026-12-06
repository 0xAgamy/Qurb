//! `advertise`: register a BlueZ LE advertisement carrying a custom service UUID.

use std::time::Duration;

use anyhow::{Context, Result};
use bluer::adv::{Advertisement, Type};
use uuid::Uuid;

use crate::{adapter, hex};

/// Where the service UUID is carried in the advertisement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// The UUID alone in the Service UUIDs list, with no payload.
    UuidList,
    /// The UUID together with the payload in a Service Data field.
    ServiceData,
}

/// Builds the advertisement for `uuid` and `data`, reporting the layout it used.
///
/// A 128-bit UUID costs 18 bytes on the air. With a 31-byte legacy payload, listing the UUID and
/// also adding service data for it does not fit, so the data form carries the UUID once, inside
/// the Service Data field.
pub fn advertisement(uuid: Uuid, data: &[u8], name: Option<&str>) -> (Advertisement, Layout) {
    let mut advertisement = Advertisement {
        advertisement_type: Type::Peripheral,
        local_name: name.map(str::to_string),
        discoverable: Some(true),
        ..Default::default()
    };
    let layout = if data.is_empty() {
        advertisement.service_uuids.insert(uuid);
        Layout::UuidList
    } else {
        advertisement.service_data.insert(uuid, data.to_vec());
        Layout::ServiceData
    };
    (advertisement, layout)
}

/// Advertises one 128-bit service UUID with optional service data until stopped.
///
/// The advertisement lives as long as the registration handle, so the process must stay alive.
pub async fn run(
    adapter_name: Option<&str>,
    uuid: Uuid,
    data: &[u8],
    name: Option<&str>,
    duration: Option<Duration>,
) -> Result<()> {
    let adapter = adapter::open(adapter_name).await?;
    let (advertisement, layout) = advertisement(uuid, data, name);

    // Registering with BlueZ also validates the payload size for the controller.
    let _handle = adapter.advertise(advertisement).await.with_context(|| {
        format!(
            "failed to register advertisement ({} bytes of service data); \
             is another advertiser running or is the payload too large?",
            data.len()
        )
    })?;

    tracing::info!(
        adapter = adapter.name(),
        address = %adapter.address().await.context("failed to read adapter address")?,
        %uuid,
        ?layout,
        payload = hex::encode(data),
        bytes = data.len(),
        "advertising; press Ctrl-C to stop"
    );

    match duration {
        Some(duration) => tokio::time::sleep(duration).await,
        None => {
            tokio::signal::ctrl_c()
                .await
                .context("failed to listen for Ctrl-C")?;
        }
    }
    tracing::info!("stopping advertisement");
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    const UUID: &str = "6d2f9c1e-6a1b-4f2e-9c3d-8a7b6c5d4e3f";

    #[test]
    fn without_data_the_uuid_goes_into_the_uuid_list() {
        let uuid = UUID.parse().unwrap();
        let (advertisement, layout) = advertisement(uuid, &[], None);

        assert_eq!(layout, Layout::UuidList);
        assert!(advertisement.service_uuids.contains(&uuid));
        assert!(advertisement.service_data.is_empty());
        assert_eq!(advertisement.advertisement_type, Type::Peripheral);
    }

    #[test]
    fn with_data_the_uuid_and_payload_share_one_service_data_field() {
        let uuid = UUID.parse().unwrap();
        let (advertisement, layout) = advertisement(uuid, &[0x01, 0x02], None);

        assert_eq!(layout, Layout::ServiceData);
        assert!(advertisement.service_uuids.is_empty());
        assert_eq!(
            advertisement.service_data,
            BTreeMap::from([(uuid, vec![1, 2])])
        );
    }

    #[test]
    fn local_name_is_optional() {
        let uuid = UUID.parse().unwrap();
        let (without_name, _) = advertisement(uuid, &[], None);
        let (with_name, _) = advertisement(uuid, &[], Some("qurb-probe"));

        assert_eq!(without_name.local_name, None);
        assert_eq!(with_name.local_name.as_deref(), Some("qurb-probe"));
    }
}
