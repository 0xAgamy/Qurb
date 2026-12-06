package org.qurb.spike.blepeer

import android.content.Context
import android.os.Build
import org.json.JSONObject
import java.io.BufferedWriter
import java.io.File
import java.io.FileWriter
import java.io.IOException

/** RFC 3339 timestamps, millisecond precision, matching ble-probe's `ts` field. */
object Timestamps {
    private val TIMESTAMP = java.time.format.DateTimeFormatter
        .ofPattern("yyyy-MM-dd'T'HH:mm:ss.SSS'Z'")
        .withZone(java.time.ZoneOffset.UTC)
    private val FILE_STAMP = java.time.format.DateTimeFormatter
        .ofPattern("yyyyMMdd'T'HHmmss'Z'")
        .withZone(java.time.ZoneOffset.UTC)

    fun now(): String = TIMESTAMP.format(java.time.Instant.now())

    fun forFile(): String = FILE_STAMP.format(java.time.Instant.now())
}

/**
 * App-private JSONL capture. Every line is flushed, so killing the app keeps what it already saw.
 *
 * The first line is a `capture_header` with the phone model and Android version; the rest are
 * device lines in ble-probe's shape plus control lines for scan/advertise results.
 */
class JsonlLogger(context: Context, spikeUuid: String) {

    val file: File
    private val writer: BufferedWriter

    init {
        val directory = File(context.filesDir, "captures")
        if (!directory.exists() && !directory.mkdirs()) {
            throw IOException("cannot create ${directory.absolutePath}")
        }
        file = File(directory, "ble-${Timestamps.forFile()}-android.jsonl")
        writer = BufferedWriter(FileWriter(file, true))
        append(
            JSONObject()
                .put("ts", Timestamps.now())
                .put("event", "capture_header")
                .put("source", "android")
                .put("device_model", Build.MODEL)
                .put("device_manufacturer", Build.MANUFACTURER)
                .put("android_release", Build.VERSION.RELEASE)
                .put("sdk_int", Build.VERSION.SDK_INT)
                .put("spike_service_uuid", spikeUuid)
                .put("app_package", context.packageName),
        )
    }

    @Synchronized
    fun append(record: JSONObject) {
        writer.write(record.toString())
        writer.newLine()
        writer.flush()
    }

    @Synchronized
    fun close() {
        runCatching { writer.close() }
    }
}
