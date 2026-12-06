package org.qurb.spike.blepeer

/** Hex helpers. Inputs accept whitespace and ':' separators so pasted dumps work. */
object Hex {

    /** Returns null when a character is not hex or the digit count is odd. */
    fun decode(input: String): ByteArray? {
        val cleaned = input.filterNot { it.isWhitespace() || it == ':' }
        if (cleaned.length % 2 != 0) return null
        val out = ByteArray(cleaned.length / 2)
        for (i in out.indices) {
            val high = Character.digit(cleaned[i * 2], 16)
            val low = Character.digit(cleaned[i * 2 + 1], 16)
            if (high < 0 || low < 0) return null
            out[i] = ((high shl 4) or low).toByte()
        }
        return out
    }

    /** Lowercase, no separators, matching ble-probe's service_data values. */
    fun encode(bytes: ByteArray): String = buildString(bytes.size * 2) {
        for (byte in bytes) {
            val value = byte.toInt() and 0xff
            append(DIGITS[value shr 4])
            append(DIGITS[value and 0x0f])
        }
    }

    private const val DIGITS = "0123456789abcdef"
}
