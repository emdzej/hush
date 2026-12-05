package app.hush

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class FmtTest {
    @Test fun bytes() { assertEquals("12 B", Fmt.bytes(12)); assertEquals("1.5 KB", Fmt.bytes(1536)); assertEquals("2.0 MB", Fmt.bytes(2 * 1_048_576)) }
    @Test fun age() {
        assertEquals("now", Fmt.age(1_000_000, 1_005_000)); assertEquals("5 m", Fmt.age(0, 300_000)); assertEquals("3 h", Fmt.age(0, 3 * 3600_000L)); assertEquals("2 d", Fmt.age(0, 2 * 86_400_000L))
    }
    @Test fun words() { assertEquals(listOf(1 to "hour", 2 to "fatal"), Fmt.numberedWords(" hour  fatal ")) }
    @Test fun digits() { assertEquals(Fmt.digits("109 991"), Fmt.digits("109991")) }
    @Test fun title() {
        assertEquals("a.png", Fmt.clipTitle("a.png", "x", "image/png", 1)); assertEquals("a b", Fmt.clipTitle(null, "a\nb", "text/plain", 1)); assertEquals("Image, 1 B", Fmt.clipTitle(null, null, "image/png", 1))
        assertEquals("Text, 27 B", Fmt.clipTitle(null, null, "text/plain", 27)); assertEquals("Tekst, 27 B", Fmt.clipTitle(null, null, "text/plain", 27, text = "Tekst, %1${'$'}s"))
    }
    @Test fun host() {
        assertEquals("example.com", Fmt.host("https://www.example.com:8443/login?x=1")); assertEquals("example.com", Fmt.host("Example.com"))
        assertEquals("evil.example", Fmt.host("https://bank.com:x@evil.example/"))
    }
    @Test fun matches() {
        // Web sites are the engine's call (Public Suffix List; tested in hush-vault). Here: what Kotlin decides itself.
        var asked: Pair<String, String>? = null
        Fmt.siteRule = { a, b -> asked = a to b; true }
        assertTrue(Fmt.matches("https://example.com/login", "accounts.example.com"))
        assertEquals("https://example.com/login" to "accounts.example.com", asked)
        assertFalse(Fmt.matches("", "example.com"))
        // An app's form matches only a login saved for that same app, never a web site.
        assertTrue(Fmt.matches("android://com.example.app", "android://com.example.app"))
        assertFalse(Fmt.matches("https://example.com", "android://com.example.app"))
        assertFalse(Fmt.matches("android://com.example.app", "android://com.example.evil"))
    }
    @Test fun recoveryFile() {
        assertEquals("Hush recovery phrase\nAnyone with these words can rebuild your identity. Keep this file offline.\n\n1. hour\n2. fatal\n", Fmt.recoveryFile("hour fatal"))
    }
}
