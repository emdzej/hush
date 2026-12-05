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
        val (unit, n) = ageParts(ms, nowMs)
        return when (unit) { 0 -> "now"; 1 -> "$n s"; 2 -> "$n m"; 3 -> "$n h"; else -> "$n d" }
    }

    /** The unit (0 now, 1 s, 2 m, 3 h, 4 d) and the count behind [age], so the UI can localise it. */
    fun ageParts(ms: Long, nowMs: Long = System.currentTimeMillis()): Pair<Int, Int> {
        val secs = ((nowMs - ms) / 1000).toInt()
        return when {
            secs < 10 -> 0 to 0
            secs < 60 -> 1 to secs
            secs < 3600 -> 2 to secs / 60
            secs < 86400 -> 3 to secs / 3600
            else -> 4 to secs / 86400
        }
    }

    fun numberedWords(phrase: String): List<Pair<Int, String>> =
        phrase.trim().split(Regex("\\s+")).filter { it.isNotEmpty() }.mapIndexed { i, w -> (i + 1) to w }

    /** "123456" as "123 456" (six digits split in two, eight as 4 4), as the other apps show it. */
    fun groupCode(c: String): String = if (c.length in 6..8) c.substring(0, c.length / 2) + " " + c.substring(c.length / 2) else c

    /** The text of the "Save to file" recovery phrase export. */
    fun recoveryFile(phrase: String, title: String = "Hush recovery phrase",
                     note: String = "Anyone with these words can rebuild your identity. Keep this file offline."): String =
        "$title\n$note\n\n" +
            numberedWords(phrase).joinToString("\n") { "${it.first}. ${it.second}" } + "\n"

    fun digits(s: String): String = s.filter { it.isDigit() }

    /** The row's title: file name, else the preview, else the kind and size (`text`, `image`, `file` are "%1$s" formats). */
    fun clipTitle(name: String?, snippet: String?, mime: String, size: Long,
                  text: String = "Text, %1\$s", image: String = "Image, %1\$s", file: String = "File, %1\$s"): String = when {
        !name.isNullOrEmpty() -> name
        !snippet.isNullOrEmpty() -> snippet.replace("\n", " ")
        mime.startsWith("text/") -> text.format(bytes(size))
        mime.startsWith("image/") -> image.format(bytes(size))
        else -> file.format(bytes(size))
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

/** [Fmt.age] in the user's language. */
@androidx.compose.runtime.Composable
fun ageText(ms: Long): String {
    val (unit, n) = Fmt.ageParts(ms)
    return when (unit) {
        0 -> androidx.compose.ui.res.stringResource(R.string.age_now)
        1 -> androidx.compose.ui.res.stringResource(R.string.age_s, n)
        2 -> androidx.compose.ui.res.stringResource(R.string.age_m, n)
        3 -> androidx.compose.ui.res.stringResource(R.string.age_h, n)
        else -> androidx.compose.ui.res.stringResource(R.string.age_d, n)
    }
}
