package org.qurb.spike.blepeer

import android.bluetooth.le.ScanResult
import org.json.JSONArray
import org.json.JSONObject
import java.util.Locale

/**
 * One device line: the same keys as ble-probe's DeviceRecord, plus `source`.
 *
 * `address_type` is always null because Android's ScanResult does not expose the controller's
 * public/random address type. `tx_power` is null when the advertisement has no TX power field,
 * which ScanRecord reports as Integer.MIN_VALUE. `manufacturer_data` keys are company
 * identifiers as `0xNNNN`, like ble-probe.
 */
fun deviceRecord(result: ScanResult, event: String): JSONObject {
    val record = result.scanRecord

    val uuids: List<String> = record?.serviceUuids
        ?.map { it.uuid.toString() }
        ?.sorted()
        ?: emptyList()

    val serviceData = linkedMapOf<String, String>()
    record?.serviceData?.forEach { (uuid, data) ->
        serviceData[uuid.uuid.toString()] = Hex.encode(data)
    }

    val manufacturerData = linkedMapOf<String, String>()
    record?.manufacturerSpecificData?.let { sparse ->
        for (index in 0 until sparse.size()) {
            val key = String.format(Locale.ROOT, "0x%04x", sparse.keyAt(index))
            manufacturerData[key] = Hex.encode(sparse.valueAt(index))
        }
    }

    val rawTxPower = record?.txPowerLevel ?: Int.MIN_VALUE

    return JSONObject()
        .put("ts", Timestamps.now())
        .put("event", event)
        .put("source", "android")
        .put("address", result.device?.address ?: "")
        .put("address_type", JSONObject.NULL)
        .put("name", record?.deviceName ?: JSONObject.NULL)
        .put("uuids", JSONArray(uuids))
        .put("service_data", JSONObject(serviceData))
        .put("manufacturer_data", JSONObject(manufacturerData))
        .put("rssi", result.rssi)
        .put("tx_power", if (rawTxPower == Int.MIN_VALUE) JSONObject.NULL else rawTxPower)
}

/** A scan/advertise control line: what was attempted and, verbatim, the callback's status code. */
fun controlRecord(event: String, detail: String?, code: Int?): JSONObject {
    val json = JSONObject()
        .put("ts", Timestamps.now())
        .put("event", event)
        .put("source", "android")
    if (detail != null) json.put("detail", detail)
    if (code != null) json.put("code", code)
    return json
}
