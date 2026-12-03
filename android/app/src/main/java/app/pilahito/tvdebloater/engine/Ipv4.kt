package app.pilahito.tvdebloater.engine

internal object Ipv4 {
    fun parse(value: String): Long? {
        val parts = value.split('.')
        if (parts.size != 4) return null
        var result = 0L
        for (part in parts) {
            if (part.isEmpty() || part.length > 3 || (part.length > 1 && part[0] == '0') ||
                part.any { it !in '0'..'9' }) return null
            val n = part.toIntOrNull()?.takeIf { it in 0..255 } ?: return null
            result = (result shl 8) or n.toLong()
        }
        return result
    }

    fun privateAddress(value: String): Long? {
        val n = parse(value) ?: return null
        return n.takeIf { it shr 24 == 10L || it shr 20 == 0xAC1L || it shr 16 == 0xC0A8L }
    }

    fun inPrefix(address: Long, local: Long, length: Int): Boolean =
        length in 1..32 && (address shr (32-length)) == (local shr (32-length))
}
