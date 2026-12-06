package org.qurb.spike.blepeer

import android.content.Context
import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.io.File
import java.util.UUID

/**
 * Owns the advertiser, the scanner and the capture file, and exposes plain Compose state to the UI.
 *
 * All state writes are marshalled to the main thread, because Bluetooth callbacks arrive on binder
 * threads. Logging happens before that hop so every event reaches the file even if the UI is busy.
 */
class BlePeerController(private val context: Context) {

    private val spikeUuid: UUID = UUID.fromString(SPIKE_SERVICE_UUID)
    private val main = Handler(Looper.getMainLooper())

    var capabilities by mutableStateOf(readCapabilities(context))
        private set
    var missingPermissions by mutableStateOf(Permissions.missing(context))
        private set
    var locationServicesEnabled by mutableStateOf(Permissions.locationServicesEnabled(context))
        private set
    var capturePath by mutableStateOf<String?>(null)
        private set
    var advertising by mutableStateOf(false)
        private set
    var scanning by mutableStateOf(false)
        private set
    var advertiseStatus by mutableStateOf("idle")
        private set
    var scanStatus by mutableStateOf("idle")
        private set
    var advertiseLog by mutableStateOf<List<String>>(emptyList())
        private set
    var scanLog by mutableStateOf<List<String>>(emptyList())
        private set
    var devices by mutableStateOf<List<DeviceRow>>(emptyList())
        private set

    private var logger: JsonlLogger? = null
    private var closed = false

    private val advertiser = Advertiser(context, spikeUuid) { event, detail, code ->
        onEvent(event, detail, code)
    }

    private val scanner = Scanner(
        context = context,
        spikeUuid = spikeUuid,
        records = { record -> log()?.append(record) },
        onEvent = { event, detail, code -> onEvent(event, detail, code) },
        onDevice = { row -> onMain { devices = (listOf(row) + devices).take(MAX_DEVICE_ROWS) } },
    )

    /** Re-reads permissions and adapter flags; call from `onResume` and after a permission dialog. */
    fun refreshPermissions() {
        missingPermissions = Permissions.missing(context)
        locationServicesEnabled = Permissions.locationServicesEnabled(context)
        capabilities = readCapabilities(context)
    }

    /** Starts one advertisement, or sets a visible error when the configuration cannot work. */
    fun startAdvertising(config: AdvertiseConfig) {
        val failure = advertiseValidation(config)
        if (failure != null) {
            advertiseStatus = "error: $failure"
            appendLog(advertise = true, line = "error: $failure")
            return
        }
        advertiser.start(config, Hex.decode(config.payloadHex) ?: ByteArray(0))
    }

    fun stopAdvertising() {
        advertiser.stop()
    }

    /** Starts one scan, or sets a visible error when permissions or the filter are wrong. */
    fun startScan(config: ScanConfig) {
        if (missingPermissions.isNotEmpty()) {
            scanStatus = "error: grant ${missingPermissions.joinToString { Permissions.shortName(it) }} first"
            appendLog(advertise = false, line = scanStatus)
            return
        }
        if (!locationServicesEnabled) {
            scanStatus = "error: location services are off; Android 11 and older return no LE results without them"
            appendLog(advertise = false, line = scanStatus)
            return
        }
        scanner.start(config)
    }

    fun stopScan() {
        scanner.stop()
    }

    fun captureFile(): File? = logger?.file

    /** Stops everything and closes the capture. A closed controller no longer recreates the file. */
    fun close() {
        closed = true
        advertiser.stop()
        scanner.stop()
        logger?.close()
        logger = null
    }

    private fun advertiseValidation(config: AdvertiseConfig): String? {
        if (missingPermissions.isNotEmpty()) {
            return "grant ${missingPermissions.joinToString { Permissions.shortName(it) }} first"
        }
        val payload = Hex.decode(config.payloadHex)
            ?: return "payload is not valid hex (even number of hex digits)"
        when (config.layout) {
            Layout.SERVICE_DATA_KEY ->
                if (payload.isEmpty()) {
                    return "layout 1 needs at least one payload byte; layout 2 is the UUID-only form"
                }
            Layout.UUID_LIST ->
                if (payload.isNotEmpty()) {
                    return "layout 2 carries no payload; clear the hex or switch to layout 1"
                }
        }
        if (config.extended && !capabilities.extendedAdvertising) {
            return "this device does not report LE extended advertising support"
        }
        return null
    }

    private fun onEvent(event: String, detail: String?, code: Int?) {
        if (closed) return
        log()?.append(controlRecord(event, detail, code))
        val line = buildString {
            append(event)
            if (detail != null) append(": ").append(detail)
            if (code != null) append(" [code ").append(code).append(']')
        }
        onMain {
            when (event) {
                "advertise_started" -> {
                    advertising = true
                    advertiseStatus = detail ?: "advertising"
                }
                "advertise_failed" -> {
                    advertising = false
                    advertiseStatus = "FAILED ${detail ?: ""}"
                }
                "advertise_stopped" -> {
                    advertising = false
                    advertiseStatus = "stopped"
                }
                "scan_started" -> {
                    scanning = true
                    scanStatus = detail ?: "scanning"
                }
                "scan_failed" -> {
                    scanning = false
                    scanStatus = "FAILED ${detail ?: ""}"
                }
                "scan_stopped" -> {
                    scanning = false
                    scanStatus = "stopped"
                }
            }
            appendLog(advertise = event.startsWith("advertise"), line = line)
        }
    }

    private fun appendLog(advertise: Boolean, line: String) {
        if (advertise) {
            advertiseLog = (advertiseLog + line).takeLast(MAX_LOG_LINES)
        } else {
            scanLog = (scanLog + line).takeLast(MAX_LOG_LINES)
        }
    }

    /** Opens the capture on first use, so a launch that never scans or advertises leaves no file. */
    @Synchronized
    private fun log(): JsonlLogger? {
        if (closed) return null
        logger?.let { return it }
        return runCatching { JsonlLogger(context, SPIKE_SERVICE_UUID) }
            .onSuccess { created ->
                logger = created
                onMain { capturePath = created.file.absolutePath }
            }
            .onFailure { failure ->
                onMain { advertiseStatus = "cannot write capture: ${failure.message}" }
            }
            .getOrNull()
    }

    private fun onMain(block: () -> Unit) {
        if (Looper.myLooper() == Looper.getMainLooper()) block() else main.post(block)
    }

    private companion object {
        const val MAX_DEVICE_ROWS = 200
        const val MAX_LOG_LINES = 100
    }
}
