package app.hush

/** Pure helpers (unit-tested without the engine). */
object Fmt {
    fun bytes(n: Long): String = when {
        n < 1024 -> "$n B"
        n < 1_048_576 -> String.format(java.util.Locale.US, "%.1f KB", n / 1024.0)
        else -> String.format(java.util.Locale.US, "%.1f MB", n / 1_048_576.0)
    }

    /** "now", "5 m", "3 h", "2 d" from a millisecond timestamp. */
    fun age(ms: Long, nowMs: Long = System.currentTimeMillis()): String {
        val secs = ((nowMs - ms) / 1000).toInt()
        return when {
            secs < 10 -> "now"
            secs < 60 -> "$secs s"
            secs < 3600 -> "${secs / 60} m"
            secs < 86400 -> "${secs / 3600} h"
            else -> "${secs / 86400} d"
        }
    }

    fun numberedWords(phrase: String): List<Pair<Int, String>> =
        phrase.trim().split(Regex("\\s+")).filter { it.isNotEmpty() }.mapIndexed { i, w -> (i + 1) to w }

    /** The text of the "Save to file" recovery phrase export. */
    fun recoveryFile(phrase: String): String =
        "Hush recovery phrase\nAnyone with these words can rebuild your identity. Keep this file offline.\n\n" +
            numberedWords(phrase).joinToString("\n") { "${it.first}. ${it.second}" } + "\n"

    fun digits(s: String): String = s.filter { it.isDigit() }

    fun clipTitle(name: String?, snippet: String?, mime: String, size: Long): String = when {
        !name.isNullOrEmpty() -> name
        !snippet.isNullOrEmpty() -> snippet.replace("\n", " ")
        else -> "$mime · ${bytes(size)}"
    }

    fun host(urlOrDomain: String): String {
        var s = urlOrDomain.trim().lowercase()
        s = s.substringAfter("://", s).substringBefore('/').substringBefore('?').substringBefore(':')
        return s.removePrefix("www.")
    }

    /** Whether a vault entry's URL belongs to the site Autofill asked about (same host or a subdomain). */
    fun matches(entryUrl: String, service: String): Boolean {
        val a = host(entryUrl)
        val b = host(service)
        if (a.isEmpty() || b.isEmpty()) return false
        return a == b || a.endsWith(".$b") || b.endsWith(".$a")
    }
}
