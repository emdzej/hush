package app.hush

import android.content.ClipboardManager
import android.content.Context
import android.util.Log
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.text.AnnotatedString
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.UiDevice
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import java.io.File

/**
 * Runs on an emulator against a real hushd on the CI host (reachable at 10.0.2.2). The host side is driven by
 * tests/ci-emulator.sh: it approves the join when it sees the code this test logs, then sends clips.
 *
 * Steps that need the host are marked; everything else runs entirely on the device.
 */
class EndToEndTest {
    init { Capture.allowedForTests = true } // screenshots of the debug build (never possible in a release)
    @get:Rule val rule = createAndroidComposeRule<MainActivity>()

    private val inst = InstrumentationRegistry.getInstrumentation()
    private val device = UiDevice.getInstance(inst)
    private val shots = File(inst.targetContext.getExternalFilesDir(null), "screens").apply { mkdirs() }

    private fun shot(name: String) {
        rule.waitForIdle()
        Thread.sleep(400)
        check(device.takeScreenshot(File(shots, "$name.png"))) { "screenshot $name failed" }
    }

    private fun waitText(text: String, ms: Long = 120_000, substring: Boolean = true) =
        rule.waitUntil(ms) { rule.onAllNodesWithText(text, substring = substring).fetchSemanticsNodes().isNotEmpty() }

    private fun waitTag(tag: String, ms: Long = 60_000) =
        rule.waitUntil(ms) { rule.onAllNodesWithTag(tag).fetchSemanticsNodes().isNotEmpty() }

    @Test fun joinSyncAndUse() {
        // First run: the welcome screen, nothing set up yet.
        waitTag("createIdentity")
        shot("01-first-run")

        // Join the host's identity by address (the emulator cannot see the host's mDNS).
        rule.onNodeWithTag("address").performTextInput("10.0.2.2:4433")
        rule.onNodeWithTag("join").performClick()
        waitTag("joinCode")
        val code = rule.onNodeWithTag("joinCode").fetchSemanticsNode().config[SemanticsProperties.Text].joinToString("") { it.text }
        Log.i("HushTest", "HUSH_JOIN_CODE=$code")           // host script compares it with `hush pending`, then approves
        shot("02-join-code")
        // The person checks the code here as well; the join finishes only after this.
        rule.onNodeWithTag("joinSame").performClick()

        // HOST: approved. The tab bar appears once the device is a member.
        waitText("Clips", 180_000, substring = false)
        waitTag("clipList")
        hideKeyboard()

        // Keys are wrapped by the Android Keystore: the db key is 32 bytes, so its blob must be 12 (iv) + 32 + 16 (tag) = 60.
        val keys = File(inst.targetContext.filesDir, "hush/keys")
        val dbKey = File(keys, "default_db-key")
        assertTrue("db key file missing: ${keys.list()?.toList()}", dbKey.exists())
        assertEquals("db key is not stored wrapped", 60L, dbKey.length())

        // HOST: a text clip and an image clip are announced; the image content is not fetched yet.
        waitText("hello from host")
        waitText("on demand")
        shot("03-clips")
        rule.onAllNodesWithTag("clipImage", useUnmergedTree = true).assertCountEquals(0)

        // Tapping the image clip fetches it lazily (verified against its hash) and it then renders inline.
        rule.onNodeWithText("pixel.png", substring = true).performClick()
        try {
            rule.waitUntil(60_000) { rule.onAllNodesWithTag("clipImage", useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty() }
        } catch (e: Throwable) {
            shot("04-image-failed")
            rule.onRoot().printToLog("HushTest")
            throw e
        }
        shot("04-image-fetched")

        // Tapping the text clip puts it on the clipboard.
        rule.onNodeWithText("hello from host", substring = true).performClick()
        waitText("Copied", 10_000)
        assertEquals("hello from host", clipboardText())

        // Passwords synced from the host: open, check masked, check the decrypted value, copy.
        rule.onNodeWithText("Passwords").performClick()
        waitText("Example Mail")
        shot("05-passwords")
        rule.onNodeWithText("Example Mail").performClick()
        waitTag("fieldPassword")
        // Masked by default: the field exposes bullets, one per character, never the password.
        rule.onNodeWithTag("fieldPassword").assert(SemanticsMatcher.expectValue(SemanticsProperties.EditableText, AnnotatedString("\u2022".repeat("demo-pass-1".length))))
        shot("06-password-detail-masked")
        // Revealing goes through the device-lock gate (a no-op here: the emulator has no lock screen).
        rule.onNodeWithContentDescription("Reveal").performClick()
        rule.waitUntil(10_000) {
            rule.onAllNodesWithTag("fieldPassword").fetchSemanticsNodes().firstOrNull()?.config?.let { c ->
                if (c.contains(SemanticsProperties.EditableText)) c[SemanticsProperties.EditableText].text else null
            } == "demo-pass-1"
        }
        shot("06b-password-revealed")
        rule.onNodeWithTag("copyPassword").performClick()
        waitText("Clears in 30 seconds", 10_000)
        assertEquals("demo-pass-1", clipboardText())
        Thread.sleep(32_000)
        assertTrue("password still on the clipboard after 30 s: ${clipboardText()}", clipboardText() != "demo-pass-1")
        device.pressBack()

        // Add a password on the phone; the host script checks it arrived.
        rule.waitUntil(10_000) { rule.onAllNodesWithTag("addPassword").fetchSemanticsNodes().isNotEmpty() }
        // The "Copied" snackbar sits over the FAB until it times out.
        rule.waitUntil(15_000) { rule.onAllNodesWithText("Copied", substring = true).fetchSemanticsNodes().isEmpty() }
        shot("07-before-add")
        rule.onNodeWithTag("addPassword").performClick()
        try {
            rule.waitUntil(10_000) { rule.onAllNodesWithTag("fieldTitle").fetchSemanticsNodes().isNotEmpty() }
        } catch (e: Throwable) {
            shot("07-add-failed"); rule.onRoot().printToLog("HushTest"); throw e
        }
        rule.onNodeWithTag("fieldTitle").performTextInput("Phone Made")
        rule.onNodeWithTag("fieldUrl").performTextInput("https://phone.example.org")
        rule.onNodeWithTag("fieldUser").performTextInput("demo-user")
        rule.onNodeWithTag("fieldPassword").performTextInput("demo-pass-2")
        rule.onNodeWithTag("fieldOtp").performTextInput("JBSWY3DPEHPK3PXP")
        rule.onNodeWithTag("savePassword").performClick()
        waitText("Phone Made")
        // The new login carries a one-time code: the list shows the clock badge, the detail shows a live code.
        rule.waitUntil(10_000) { rule.onAllNodesWithTag("hasOtp", useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty() }
        rule.onNodeWithText("Phone Made").performClick()
        rule.waitUntil(15_000) { rule.onAllNodesWithTag("otpCode").fetchSemanticsNodes().isNotEmpty() }
        val shownCode = rule.onNodeWithTag("otpCode").fetchSemanticsNode().config[androidx.compose.ui.semantics.SemanticsProperties.Text].joinToString("") { it.text }
        assertTrue("code is not '123 456' shaped: $shownCode", Regex("\\d{3} \\d{3}").matches(shownCode))
        shot("07b-otp")
        device.pressBack()
        waitText("Phone Made")
        Log.i("HushTest", "HUSH_ADDED_ENTRY=Phone Made")

        // A Wi-Fi network: a too-short WPA password is refused on the form, a good one is saved with its icon,
        // the QR code is drawn on request, and Join hands the network to the system (what it does then is not checked).
        rule.waitUntil(15_000) { rule.onAllNodesWithText("Copied", substring = true).fetchSemanticsNodes().isEmpty() }
        rule.onNodeWithTag("addWifi").performClick()
        waitTag("fieldSsid")
        rule.onNodeWithTag("fieldSsid").performTextInput("Phone Net")
        rule.onNodeWithTag("fieldWifiPassword").performTextInput("short")
        rule.onNodeWithTag("saveWifi").performClick()
        waitTag("wifiStatus")
        rule.onNodeWithTag("fieldWifiPassword").performTextClearance()
        rule.onNodeWithTag("fieldWifiPassword").performTextInput("phone-wifi-pass")
        shot("07c-wifi-form")
        rule.onNodeWithTag("saveWifi").performClick()
        waitText("Phone Net")
        rule.waitUntil(10_000) { rule.onAllNodesWithTag("isWifi", useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty() }
        rule.onNodeWithText("Phone Net").performClick()
        waitTag("showWifiQr")
        rule.onNodeWithTag("showWifiQr").performClick()
        waitTag("wifiQr")
        shot("07d-wifi-qr")
        rule.onNodeWithTag("joinWifi").performClick()
        Thread.sleep(4_000)
        shot("07e-wifi-join")
        // Join opens a system sheet over the app; say which one, then get back to the app and its list.
        Log.i("HushTest", "HUSH_JOIN_SHOWS=${device.currentPackageName}")
        var tries = 0
        while (device.currentPackageName != "app.hush" && tries++ < 6) { device.pressBack(); Thread.sleep(1000) }
        rule.waitForIdle()
        waitTag("wifiQr")
        device.pressBack()
        waitText("Phone Net")
        Log.i("HushTest", "HUSH_ADDED_WIFI=Phone Net")

        // Devices: two devices, one is this phone.
        rule.onNodeWithText("Devices").performClick()
        waitText("This device")
        waitText("Connected", 60_000)
        shot("07-devices")

        // Settings, then dark mode on Clips.
        rule.onNodeWithText("Settings").performClick()
        waitText("Import Apple Passwords CSV")
        // The identity name given on the host arrives with the join; renaming from the phone works too.
        rule.waitUntil(30_000) { rule.onAllNodesWithTag("identityNameShown").fetchSemanticsNodes().isNotEmpty() }
        rule.onNodeWithTag("identityNameShown").assertTextEquals("CI Home")
        shot("08-settings")
        rule.onNodeWithTag("newIdentityName").performTextInput("CI Renamed")
        rule.onNodeWithTag("renameIdentity").performClick()
        rule.waitUntil(30_000) { rule.onAllNodesWithText("CI Renamed").fetchSemanticsNodes().isNotEmpty() }
        shot("08b-renamed")
        rule.onNodeWithText("Clips").performClick()
        device.executeShellCommand("cmd uimode night yes")
        Thread.sleep(2000)
        rule.waitForIdle()
        shot("09-clips-dark")
        device.executeShellCommand("cmd uimode night no")
        Log.i("HushTest", "HUSH_TEST_DONE")
    }

    private fun hideKeyboard() {
        var shown = false
        inst.runOnMainSync {
            val v = rule.activity.window.decorView
            shown = androidx.core.view.ViewCompat.getRootWindowInsets(v)?.isVisible(androidx.core.view.WindowInsetsCompat.Type.ime()) == true
        }
        if (shown) device.pressBack()
        rule.waitForIdle()
    }

    /** Reads through the focused activity: Android only lets the foreground app read the clipboard. */
    private fun clipboardText(): String? {
        // System windows (the clipboard preview, an "isn't responding" dialog for the launcher on a slow emulator) can
        // take focus and keep it, and Android then refuses the read. Borrow the shell's background-read permission for
        // the read, so the check is about what the app copied, not about which window has focus.
        val ua = inst.uiAutomation
        if (android.os.Build.VERSION.SDK_INT >= 29) ua.adoptShellPermissionIdentity("android.permission.READ_CLIPBOARD_IN_BACKGROUND")
        try {
            repeat(50) {
                var out: String? = null
                inst.runOnMainSync {
                    val act = rule.activity
                    val cm = act.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                    out = cm.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(act)?.toString()
                }
                if (out != null) return out
                Thread.sleep(200)
            }
        } finally {
            if (android.os.Build.VERSION.SDK_INT >= 29) ua.dropShellPermissionIdentity()
        }
        return null
    }
}
