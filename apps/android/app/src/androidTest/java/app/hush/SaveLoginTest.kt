package app.hush

import android.content.Intent
import android.view.autofill.AutofillManager
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.Until
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * Saving a login a user typed. [engineSavesNewChangedAndSame] is the part that does not depend on the system: the
 * service's save path against the real engine (joined to the host by the end-to-end test), which the host script then
 * reads back. [systemSheetOffersToSave] drives the system's own "Save" sheet from a login form; it needs the
 * emulator's autofill UI and is reported separately.
 */
class SaveLoginTest {
    init { Capture.allowedForTests = true } // screenshots of the debug build (never possible in a release)
    private val inst = InstrumentationRegistry.getInstrumentation()
    private val device = UiDevice.getInstance(inst)
    private val app = inst.targetContext.applicationContext as HushApplication
    private val shots = File(inst.targetContext.getExternalFilesDir(null), "screens").apply { mkdirs() }

    private fun shot(name: String) {
        Thread.sleep(500)
        device.takeScreenshot(File(shots, "$name.png"))
    }

    @Test fun engineSavesNewChangedAndSame() {
        // Hold the engine for the whole test so a connected host receives each change.
        val h = app.acquire(app.defaultDeviceName())
        try {
            val site = "saves.example.org"
            assertEquals(LoginSaver.Outcome.NEW, LoginSaver.save(app, site, site, "saver@example.org", "saved-pass-1"))
            assertEquals(LoginSaver.Outcome.UNCHANGED, LoginSaver.save(app, site, site, "saver@example.org", "saved-pass-1"))
            assertEquals(LoginSaver.Outcome.UPDATED, LoginSaver.save(app, site, site, "saver@example.org", "saved-pass-2"))
            // A second user name on the same site is a second login.
            assertEquals(LoginSaver.Outcome.NEW, LoginSaver.save(app, site, site, "other@example.org", "other-pass-1"))
            // An app is saved by its package.
            assertEquals(LoginSaver.Outcome.NEW, LoginSaver.save(app, "android://com.example.shop", "Example Shop", "shopper", "shop-pass-1"))
            val saved = h.vaultList().filter { it.url == "https://$site" }
            assertEquals(2, saved.size)
            assertEquals("saved-pass-2", h.vaultGet(saved.first { it.username == "saver@example.org" }.id).password)
            assertTrue(h.vaultList().any { it.url == "android://com.example.shop" })
            // Let the host pick the changes up before the engine goes away.
            Thread.sleep(25_000)
        } finally {
            app.release()
        }
    }

    @Test fun systemSheetOffersToSave() {
        device.executeShellCommand("settings put secure autofill_service app.hush/app.hush.HushAutofillService")
        Thread.sleep(4000)
        val intent = Intent(inst.targetContext, FillTargetActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        ActivityScenario.launch<FillTargetActivity>(intent).use { scenario ->
            val user = device.wait(Until.findObject(By.res("app.hush:id/fill_user")), 15_000) ?: error("form did not appear")
            user.click()
            Thread.sleep(1500)
            user.text = "sheet@example.org"
            device.wait(Until.findObject(By.res("app.hush:id/fill_password")), 5_000)?.apply { click(); text = "sheet-pass-1" }
            Thread.sleep(1000)
            shot("25-save-typed")
            // Submitting the form: the app tells the system it is done.
            scenario.onActivity { it.getSystemService(AutofillManager::class.java).commit() }
            val yes = device.wait(Until.findObject(By.res("android:id/autofill_save_yes")), 20_000)
                ?: device.wait(Until.findObject(By.textContains("Save")), 5_000)
                ?: run { shot("25-save-no-sheet"); error("the system never offered to save") }
            shot("26-save-sheet")
            yes.click()
        }
        // The service stores it with the engine; wait for it to show up.
        val h = app.acquire(app.defaultDeviceName())
        try {
            var found = false
            repeat(40) { if (!found) { found = h.vaultList().any { it.username == "sheet@example.org" }; if (!found) Thread.sleep(500) } }
            assertTrue("the login typed into the form was not saved", found)
        } finally {
            app.release()
        }
    }
}
