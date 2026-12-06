package org.qurb.spike.blepeer

import android.annotation.SuppressLint
import android.bluetooth.BluetoothManager
import android.bluetooth.le.AdvertiseCallback
import android.bluetooth.le.AdvertiseData
import android.bluetooth.le.AdvertiseSettings
import android.bluetooth.le.AdvertisingSet
import android.bluetooth.le.AdvertisingSetCallback
import android.bluetooth.le.AdvertisingSetParameters
import android.bluetooth.le.BluetoothLeAdvertiser
import android.content.Context
import android.os.ParcelUuid
import java.util.UUID

/**
 * Registers one advertisement at a time, legacy or extended.
 *
 * Callback status codes are reported verbatim (name plus number) through [onEvent] so a failed
 * registration is never hidden. The advertisement stops with [stop] or when the process dies.
 */
class Advertiser(
    context: Context,
    private val uuid: UUID,
    private val onEvent: (event: String, detail: String?, code: Int?) -> Unit,
) {

    private val advertiser: BluetoothLeAdvertiser? = runCatching {
        (context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager)
            ?.adapter
            ?.bluetoothLeAdvertiser
    }.getOrNull()

    private var legacyCallback: AdvertiseCallback? = null
    private var extendedCallback: AdvertisingSetCallback? = null

    /** Starts advertising [payload] with the layout selected in [config]. */
    @SuppressLint("MissingPermission")
    fun start(config: AdvertiseConfig, payload: ByteArray) {
        if (advertiser == null) {
            onEvent("advertise_failed", "no BluetoothLeAdvertiser on this device", null)
            return
        }
        if (legacyCallback != null || extendedCallback != null) {
            onEvent("advertise_failed", "already advertising; stop the current one first", null)
            return
        }
        if (config.extended) startExtended(config, payload) else startLegacy(config, payload)
    }

    /** Stops whichever advertisement is running. Legacy stops report here; extended reports from its callback. */
    @SuppressLint("MissingPermission")
    fun stop() {
        val legacy = legacyCallback
        if (legacy != null) {
            legacyCallback = null
            runCatching { advertiser?.stopAdvertising(legacy) }
            onEvent("advertise_stopped", "legacy advertisement stopped", null)
        }
        val extended = extendedCallback
        if (extended != null) {
            extendedCallback = null
            runCatching { advertiser?.stopAdvertisingSet(extended) }
        }
    }

    private fun buildData(config: AdvertiseConfig, payload: ByteArray): AdvertiseData {
        val parcelUuid = ParcelUuid(uuid)
        val builder = AdvertiseData.Builder()
        when (config.layout) {
            Layout.SERVICE_DATA_KEY -> builder.addServiceData(parcelUuid, payload)
            Layout.UUID_LIST -> builder.addServiceUuid(parcelUuid)
        }
        // Off by default so the Android payload budget matches ble-probe's measurement, which had
        // no TX-power field in the advertisement.
        builder.setIncludeTxPowerLevel(config.includeTxPowerLevel)
        builder.setIncludeDeviceName(false)
        return builder.build()
    }

    @SuppressLint("MissingPermission")
    private fun startLegacy(config: AdvertiseConfig, payload: ByteArray) {
        val settings = AdvertiseSettings.Builder()
            .setAdvertiseMode(config.mode.value)
            .setTxPowerLevel(config.legacyTxPower.value)
            .setConnectable(config.connectable)
            .setTimeout(0)
            .build()

        val callback = object : AdvertiseCallback() {
            override fun onStartSuccess(settingsInEffect: AdvertiseSettings) {
                onEvent(
                    "advertise_started",
                    "legacy: ${config.layout.label}, payload=${payload.size} B, " +
                        "mode=${settingsInEffect.mode}, txPowerLevel=${settingsInEffect.txPowerLevel}, " +
                        "connectable=${settingsInEffect.isConnectable}",
                    null,
                )
            }

            override fun onStartFailure(errorCode: Int) {
                legacyCallback = null
                onEvent(
                    "advertise_failed",
                    "legacy: ${config.layout.label}, payload=${payload.size} B, " +
                        legacyError(errorCode),
                    errorCode,
                )
            }
        }

        legacyCallback = callback
        runCatching { advertiser?.startAdvertising(settings, buildData(config, payload), callback) }
            .onFailure { failure ->
                legacyCallback = null
                onEvent("advertise_failed", "startAdvertising threw ${failure.javaClass.simpleName}: ${failure.message}", null)
            }
    }

    @SuppressLint("MissingPermission")
    private fun startExtended(config: AdvertiseConfig, payload: ByteArray) {
        // AdvertisingSetParameters documents -127..20 dBm; anything else throws when set.
        val txPowerDbm = config.extendedTxPowerDbm.trim().toIntOrNull()
        if (txPowerDbm != null && txPowerDbm !in -127..20) {
            onEvent(
                "advertise_failed",
                "extended TX power $txPowerDbm dBm is outside the platform's -127..20 dBm range",
                null,
            )
            return
        }

        val parameters = runCatching {
            AdvertisingSetParameters.Builder()
                .setLegacyMode(false)
                .setConnectable(config.connectable)
                .setScannable(false)
                .setInterval(AdvertisingSetParameters.INTERVAL_MEDIUM)
                .setIncludeTxPower(config.includeTxPowerLevel)
                .also { builder -> txPowerDbm?.let { builder.setTxPowerLevel(it) } }
                .build()
        }.getOrElse { failure ->
            onEvent(
                "advertise_failed",
                "extended parameters rejected: ${failure.javaClass.simpleName}: ${failure.message}",
                null,
            )
            return
        }

        val callback = object : AdvertisingSetCallback() {
            override fun onAdvertisingSetStarted(set: AdvertisingSet?, txPower: Int, status: Int) {
                if (status == AdvertisingSetCallback.ADVERTISE_SUCCESS) {
                    onEvent(
                        "advertise_started",
                        "extended: ${config.layout.label}, payload=${payload.size} B, " +
                            "txPower=$txPower dBm, connectable=${config.connectable}, interval=" +
                            "${AdvertisingSetParameters.INTERVAL_MEDIUM}",
                        status,
                    )
                } else {
                    extendedCallback = null
                    onEvent(
                        "advertise_failed",
                        "extended: ${config.layout.label}, payload=${payload.size} B, " +
                            legacyError(status),
                        status,
                    )
                }
            }

            override fun onAdvertisingSetStopped(set: AdvertisingSet?) {
                extendedCallback = null
                onEvent("advertise_stopped", "extended advertisement stopped", null)
            }
        }

        extendedCallback = callback
        runCatching {
            advertiser?.startAdvertisingSet(parameters, buildData(config, payload), null, null, null, callback)
        }.onFailure { failure ->
            extendedCallback = null
            onEvent(
                "advertise_failed",
                "startAdvertisingSet threw ${failure.javaClass.simpleName}: ${failure.message}",
                null,
            )
        }
    }

    /** `ADVERTISE_FAILED_*` names from AdvertiseCallback, plus the number the system returned. */
    private fun legacyError(code: Int): String {
        val name = when (code) {
            AdvertiseCallback.ADVERTISE_FAILED_DATA_TOO_LARGE -> "ADVERTISE_FAILED_DATA_TOO_LARGE"
            AdvertiseCallback.ADVERTISE_FAILED_TOO_MANY_ADVERTISERS -> "ADVERTISE_FAILED_TOO_MANY_ADVERTISERS"
            AdvertiseCallback.ADVERTISE_FAILED_ALREADY_STARTED -> "ADVERTISE_FAILED_ALREADY_STARTED"
            AdvertiseCallback.ADVERTISE_FAILED_INTERNAL_ERROR -> "ADVERTISE_FAILED_INTERNAL_ERROR"
            AdvertiseCallback.ADVERTISE_FAILED_FEATURE_UNSUPPORTED -> "ADVERTISE_FAILED_FEATURE_UNSUPPORTED"
            else -> "unknown advertise error"
        }
        return "$name (code $code)"
    }
}
