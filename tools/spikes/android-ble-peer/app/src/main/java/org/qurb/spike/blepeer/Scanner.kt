package org.qurb.spike.blepeer

import android.annotation.SuppressLint
import android.bluetooth.BluetoothManager
import android.bluetooth.le.BluetoothLeScanner
import android.bluetooth.le.ScanCallback
import android.bluetooth.le.ScanFilter
import android.bluetooth.le.ScanResult
import android.bluetooth.le.ScanSettings
import android.content.Context
import android.os.ParcelUuid
import org.json.JSONObject
import java.util.Collections
import java.util.UUID

/**
 * One scan at a time, in one of the three filter modes the spike compares.
 *
 * The first sighting of an address is logged as `device_added`, every later one as
 * `property_changed`, matching how ble-probe classifies BlueZ events. Scan failures are logged
 * with their `SCAN_FAILED_*` code instead of being swallowed.
 */
class Scanner(
    context: Context,
    private val spikeUuid: UUID,
    private val records: (JSONObject) -> Unit,
    private val onEvent: (event: String, detail: String?, code: Int?) -> Unit,
    private val onDevice: (DeviceRow) -> Unit,
) {

    private val scanner: BluetoothLeScanner? = runCatching {
        (context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager)
            ?.adapter
            ?.bluetoothLeScanner
    }.getOrNull()

    private val seen: MutableSet<String> = Collections.synchronizedSet(mutableSetOf())
    private var callback: ScanCallback? = null

    val isScanning: Boolean get() = callback != null

    /** Validates the filter and starts scanning; errors are reported as `scan_failed` lines. */
    @SuppressLint("MissingPermission")
    fun start(config: ScanConfig) {
        val active = scanner
        if (active == null) {
            onEvent("scan_failed", "no BluetoothLeScanner on this device", null)
            return
        }
        if (callback != null) {
            onEvent("scan_failed", "already scanning", null)
            return
        }

        val filters = mutableListOf<ScanFilter>()
        when (config.mode) {
            ScanMode.UNFILTERED -> Unit
            ScanMode.SERVICE_UUID -> filters += ScanFilter.Builder()
                .setServiceUuid(ParcelUuid(spikeUuid))
                .build()
            ScanMode.SERVICE_DATA -> {
                val data = Hex.decode(config.dataHex)
                if (data == null || data.isEmpty()) {
                    onEvent("scan_failed", "setServiceData needs non-empty, even-length hex data", null)
                    return
                }
                val mask = if (config.maskHex.isBlank()) null else Hex.decode(config.maskHex)
                if (!config.maskHex.isBlank() && (mask == null || mask.size != data.size)) {
                    onEvent("scan_failed", "setServiceData mask must be hex of the same length as the data", null)
                    return
                }
                filters += ScanFilter.Builder()
                    .setServiceData(ParcelUuid(spikeUuid), data, mask)
                    .build()
            }
        }

        val settings = ScanSettings.Builder()
            .setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY)
            .setReportDelay(0)
            .build()

        val newCallback = object : ScanCallback() {
            override fun onScanResult(callbackType: Int, result: ScanResult) {
                val address = result.device?.address ?: return
                val event = if (seen.add(address)) "device_added" else "property_changed"
                records(deviceRecord(result, event))
                onDevice(rowOf(result))
            }

            override fun onBatchScanResults(results: MutableList<ScanResult>) {
                results.forEach { onScanResult(ScanSettings.CALLBACK_TYPE_ALL_MATCHES, it) }
            }

            override fun onScanFailed(errorCode: Int) {
                callback = null
                onEvent("scan_failed", scanError(errorCode), errorCode)
            }
        }

        seen.clear()
        val started = runCatching {
            if (filters.isEmpty()) {
                active.startScan(settings, newCallback)
            } else {
                active.startScan(filters, settings, newCallback)
            }
        }

        started.onSuccess {
            callback = newCallback
            onEvent("scan_started", config.mode.label, null)
        }.onFailure { failure ->
            callback = null
            onEvent(
                "scan_failed",
                "${failure.javaClass.simpleName}: ${failure.message}",
                null,
            )
        }
    }

    /** Stops the active scan. Safe to call when nothing is running. */
    @SuppressLint("MissingPermission")
    fun stop() {
        val active = callback ?: return
        callback = null
        runCatching { scanner?.stopScan(active) }
        onEvent("scan_stopped", "scan stopped", null)
    }

    private fun rowOf(result: ScanResult): DeviceRow {
        val record = result.scanRecord
        val serviceData: Map<String, String> = record?.serviceData
            ?.mapKeys { (uuid, _) -> uuid.uuid.toString() }
            ?.mapValues { (_, data) -> Hex.encode(data) }
            ?: emptyMap()
        return DeviceRow(
            address = result.device?.address ?: "",
            rssi = result.rssi,
            ts = Timestamps.now(),
            name = record?.deviceName,
            uuids = record?.serviceUuids?.map { it.uuid.toString() }?.sorted() ?: emptyList<String>(),
            serviceData = serviceData,
        )
    }

    /**
     * `SCAN_FAILED_*` names from ScanCallback, plus the number the system returned.
     *
     * SCAN_FAILED_OUT_OF_HARDWARE_RESOURCES and SCAN_FAILED_SCANNING_TOO_FREQUENTLY only became
     * public API at level 33, but the stack has returned those codes for longer, so they are
     * matched on every device; the values are compile-time constants and cost nothing at runtime.
     */
    @SuppressLint("NewApi")
    private fun scanError(code: Int): String {
        val name = when (code) {
            ScanCallback.SCAN_FAILED_ALREADY_STARTED -> "SCAN_FAILED_ALREADY_STARTED"
            ScanCallback.SCAN_FAILED_APPLICATION_REGISTRATION_FAILED -> "SCAN_FAILED_APPLICATION_REGISTRATION_FAILED"
            ScanCallback.SCAN_FAILED_INTERNAL_ERROR -> "SCAN_FAILED_INTERNAL_ERROR"
            ScanCallback.SCAN_FAILED_FEATURE_UNSUPPORTED -> "SCAN_FAILED_FEATURE_UNSUPPORTED"
            ScanCallback.SCAN_FAILED_OUT_OF_HARDWARE_RESOURCES -> "SCAN_FAILED_OUT_OF_HARDWARE_RESOURCES"
            ScanCallback.SCAN_FAILED_SCANNING_TOO_FREQUENTLY -> "SCAN_FAILED_SCANNING_TOO_FREQUENTLY"
            else -> "unknown scan error"
        }
        return "$name (code $code)"
    }
}
