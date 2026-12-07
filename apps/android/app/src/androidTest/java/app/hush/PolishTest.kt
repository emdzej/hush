package app.hush

import android.content.Intent
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.Until
import org.junit.After
import org.junit.Assert.assertNotNull
import org.junit.Test
import java.io.File

/**
 * Switches the app's language to Polish (per-app locale, Android 13+), opens the app that EndToEndTest already
 * set up, walks the four tabs and checks Polish text is on screen. Screenshots go to the same folder.
 */
class PolishTest {
    init { Capture.allowedForTests = true } // screenshots of the debug build (never possible in a release)
    private val inst = InstrumentationRegistry.getInstrumentation()
    private val device = UiDevice.getInstance(inst)
    private val shots = File(inst.targetContext.getExternalFilesDir(null), "screens").apply { mkdirs() }

    private fun shot(name: String) { Thread.sleep(600); check(device.takeScreenshot(File(shots, "$name.png"))) }
    private fun see(text: String, ms: Long = 20_000) = assertNotNull("'$text' never appeared", device.wait(Until.findObject(By.text(text)), ms))

    @Test fun polishScreens() {
        device.executeShellCommand("cmd locale set-app-locales app.hush --locales pl")
        val intent = inst.targetContext.packageManager.getLaunchIntentForPackage("app.hush")!!.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
        inst.targetContext.startActivity(intent)
        see("Schowek")
        shot("30-pl-clips")
        device.findObject(By.text("Hasła")).click(); see("Szukaj"); shot("31-pl-passwords")
        device.findObject(By.text("Urządzenia")).click(); see("Twoje urządzenia"); shot("32-pl-devices")
        device.findObject(By.text("Ustawienia")).click(); see("Tożsamość"); see("Sieć"); shot("33-pl-settings")
    }

    @After fun back() { device.executeShellCommand("cmd locale set-app-locales app.hush --locales en") }
}
