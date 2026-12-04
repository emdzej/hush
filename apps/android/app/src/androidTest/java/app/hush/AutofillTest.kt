package app.hush

import android.content.Intent
import android.widget.EditText
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.Until
import org.junit.Assert.assertEquals
import org.junit.Test
import java.io.File

/**
 * Enables Hush as the Autofill service through settings, focuses a login form, picks the entry the
 * end-to-end test synced, and checks the form gets filled. Runs after EndToEndTest (same install, same vault).
 */
class AutofillTest {
    private val inst = InstrumentationRegistry.getInstrumentation()
    private val device = UiDevice.getInstance(inst)
    private val shots = File(inst.targetContext.getExternalFilesDir(null), "screens").apply { mkdirs() }

    private fun shot(name: String) {
        Thread.sleep(500)
        device.takeScreenshot(File(shots, "$name.png"))
    }

    @Test fun fillsALoginForm() {
        device.executeShellCommand("settings put secure autofill_service app.hush/app.hush.HushAutofillService")
        val current = device.executeShellCommand("settings get secure autofill_service").trim()
        assertEquals("app.hush/app.hush.HushAutofillService", current)
        // The system binds the service a moment after the setting changes; an activity started before that has no autofill session with it.
        Thread.sleep(4000)

        val intent = Intent(inst.targetContext, FillTargetActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        ActivityScenario.launch<FillTargetActivity>(intent).use { scenario ->
            val user = device.wait(Until.findObject(By.res("app.hush:id/fill_user")), 15_000) ?: error("form did not appear")
            // Move focus around so the system starts a fresh fill request now that the service is bound.
            device.wait(Until.findObject(By.res("app.hush:id/fill_password")), 5_000)?.click()
            Thread.sleep(1000)
            user.click()
            shot("20-autofill-focus")
            // The system offers the single authentication entry from the service.
            val offer = device.wait(Until.findObject(By.textContains("Hush")), 20_000) ?: run { shot("20-autofill-no-offer"); error("Autofill never offered Hush") }
            shot("21-autofill-offer")
            offer.click()
            // Our gate and picker open (no lock screen is set on the emulator, so the gate has nothing to ask).
            val row = device.wait(Until.findObject(By.text("Example Mail")), 20_000) ?: run { shot("21-autofill-no-list"); error("credential list did not appear") }
            shot("22-autofill-list")
            row.click()
            device.wait(Until.hasObject(By.res("app.hush:id/fill_user")), 15_000)
            Thread.sleep(1500)
            var u = ""; var p = ""
            scenario.onActivity {
                u = it.findViewById<EditText>(R.id.fill_user).text.toString()
                p = it.findViewById<EditText>(R.id.fill_password).text.toString()
            }
            shot("23-autofill-filled")
            assertEquals("demo@example.org", u)
            assertEquals("demo-pass-1", p)
        }
    }
}
