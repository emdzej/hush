package app.hush

import app.hush.LoginSaver.Decision
import app.hush.LoginSaver.Ref
import org.junit.Assert.assertEquals
import org.junit.Test

class LoginSaverTest {
    // The real site rule is the engine's (Public Suffix List, tested in hush-vault); the JVM has no engine library.
    @org.junit.Before fun plainSiteRule() {
        Fmt.siteRule = { a, b -> val (x, y) = Fmt.host(a) to Fmt.host(b); x == y || x.endsWith(".$y") || y.endsWith(".$x") }
    }

    private val logins = listOf(
        Ref("1", "https://github.com", "ann"),
        Ref("2", "https://mail.example.org/login", "bob@example.org"),
        Ref("3", "android://com.example.app", "carl"),
    )
    private val passwords = mapOf("1" to "old-pass", "2" to "mail-pass", "3" to "app-pass")
    private fun decide(service: String, user: String, pw: String) = LoginSaver.decide(logins, service, user, pw) { passwords[it] }

    @Test fun aNewSiteIsAdded() = assertEquals(Decision.New, decide("gitlab.com", "ann", "x"))

    @Test fun aNewUserOnAKnownSiteIsAdded() = assertEquals(Decision.New, decide("github.com", "dave", "x"))

    @Test fun aChangedPasswordUpdatesTheSameLogin() = assertEquals(Decision.Update("1"), decide("github.com", "ann", "new-pass"))

    @Test fun theSamePasswordChangesNothing() = assertEquals(Decision.Unchanged, decide("github.com", "ann", "old-pass"))

    @Test fun subdomainsAndWwwBelongToTheSameSite() {
        assertEquals(Decision.Unchanged, decide("www.github.com", "ann", "old-pass"))
        assertEquals(Decision.Update("2"), decide("example.org", "bob@example.org", "other"))
    }

    @Test fun anAppIsMatchedByItsPackage() {
        assertEquals(Decision.Unchanged, decide("android://com.example.app", "carl", "app-pass"))
        assertEquals(Decision.Update("3"), decide("android://com.example.app", "carl", "changed"))
        assertEquals(Decision.New, decide("android://com.other.app", "carl", "app-pass"))
    }

    @Test fun userNamesAreCaseSensitiveLikeOnTheApplePlatforms() = assertEquals(Decision.New, decide("github.com", "Ann", "old-pass"))

    @Test fun anUnreadablePasswordCountsAsChanged() {
        assertEquals(Decision.Update("1"), LoginSaver.decide(logins, "github.com", "ann", "x") { null })
    }

    @Test fun urlsGetAScheme() {
        assertEquals("https://example.org", LoginSaver.url("example.org"))
        assertEquals("android://com.example.app", LoginSaver.url("android://com.example.app"))
        assertEquals("https://a.example.org/x", LoginSaver.url("https://a.example.org/x"))
    }
}
