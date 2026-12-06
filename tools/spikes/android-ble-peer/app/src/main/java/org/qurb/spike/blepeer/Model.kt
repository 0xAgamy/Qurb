package org.qurb.spike.blepeer

import android.bluetooth.BluetoothManager
import android.content.Context

/**
 * The 128-bit UUID used by `tools/ble-probe` (see its README and the S1 spike notes).
 *
 * This is a throwaway spike value, not a Qurb protocol constant: the real service UUID is a
 * spec-phase decision (ADR-0006 deliberately leaves it open).
 */
const val SPIKE_SERVICE_UUID: String = "6d2f9c1e-6a1b-4f2e-9c3d-8a7b6c5d4e3f"

/** Where the advertiser carries the UUID, mirroring ble-probe's two measured layouts. */
enum class Layout(val label: String) {
    SERVICE_DATA_KEY("Layout 1 - UUID as the Service Data key"),
    UUID_LIST("Layout 2 - UUID in the service-UUID list only"),
}

/** How the scanner filters; mirrors the three cases the spike has to compare. */
enum class ScanMode(val label: String) {
    UNFILTERED("Unfiltered"),
    SERVICE_UUID("ScanFilter.setServiceUuid"),
    SERVICE_DATA("ScanFilter.setServiceData"),
}

/** Legacy AdvertiseSettings modes. */
enum class AdvMode(val label: String, val value: Int) {
    LOW_POWER("Low power", android.bluetooth.le.AdvertiseSettings.ADVERTISE_MODE_LOW_POWER),
    BALANCED("Balanced", android.bluetooth.le.AdvertiseSettings.ADVERTISE_MODE_BALANCED),
    LOW_LATENCY("Low latency", android.bluetooth.le.AdvertiseSettings.ADVERTISE_MODE_LOW_LATENCY),
}

/** Legacy AdvertiseSettings TX power levels. Extended advertising takes a dBm value instead. */
enum class LegacyTxPower(val label: String, val value: Int) {
    ULTRA_LOW("Ultra low", android.bluetooth.le.AdvertiseSettings.ADVERTISE_TX_POWER_ULTRA_LOW),
    LOW("Low", android.bluetooth.le.AdvertiseSettings.ADVERTISE_TX_POWER_LOW),
    MEDIUM("Medium", android.bluetooth.le.AdvertiseSettings.ADVERTISE_TX_POWER_MEDIUM),
    HIGH("High", android.bluetooth.le.AdvertiseSettings.ADVERTISE_TX_POWER_HIGH),
}

/** Everything the advertise screen needs for one registration. */
data class AdvertiseConfig(
    val layout: Layout,
    val payloadHex: String,
    val extended: Boolean,
    val mode: AdvMode,
    val legacyTxPower: LegacyTxPower,
    val extendedTxPowerDbm: String,
    val includeTxPowerLevel: Boolean,
    val connectable: Boolean,
)

/** Everything the scan screen needs for one scan. */
data class ScanConfig(
    val mode: ScanMode,
    val dataHex: String,
    val maskHex: String,
)

/** What the adapter reports about its LE capabilities. */
data class Capabilities(
    val hasAdapter: Boolean,
    val adapterEnabled: Boolean,
    val hasAdvertiser: Boolean,
    val multipleAdvertisement: Boolean,
    val extendedAdvertising: Boolean,
    val le2mPhy: Boolean,
    val leCodedPhy: Boolean,
)

/** One row in the on-screen result list. */
data class DeviceRow(
    val address: String,
    val rssi: Int,
    val ts: String,
    val name: String?,
    val uuids: List<String>,
    val serviceData: Map<String, String>,
)

/** Reads the adapter flags the spike is interested in. Permission failures read as `false`. */
fun readCapabilities(context: Context): Capabilities {
    val adapter = runCatching {
        (context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager)?.adapter
    }.getOrNull()

    return Capabilities(
        hasAdapter = adapter != null,
        adapterEnabled = runCatching { adapter?.isEnabled == true }.getOrDefault(false),
        hasAdvertiser = runCatching { adapter?.bluetoothLeAdvertiser != null }.getOrDefault(false),
        multipleAdvertisement = runCatching {
            adapter?.isMultipleAdvertisementSupported == true
        }.getOrDefault(false),
        extendedAdvertising = runCatching {
            adapter?.isLeExtendedAdvertisingSupported == true
        }.getOrDefault(false),
        le2mPhy = runCatching { adapter?.isLe2MPhySupported == true }.getOrDefault(false),
        leCodedPhy = runCatching { adapter?.isLeCodedPhySupported == true }.getOrDefault(false),
    )
}
