package app.hush

import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.hush_ffi.WifiInfo

/** The Wi-Fi code round trip on the device: the engine's code, drawn as a picture, read back like a photo would be. */
@RunWith(AndroidJUnit4::class)
class WifiTest {
    init { Capture.allowedForTests = true } // screenshots of the debug build (never possible in a release)
    @Test fun codeSurvivesBeingDrawnAndRead() {
        val info = WifiInfo("Café; Net", "wpa", true)
        val qr = uniffi.hush_ffi.wifiQr(info, "pa:ss;word-123")
        val text = QrImage.read(QrImage.render(qr))
        assertNotNull("the drawn code could not be read back", text)
        assertEquals(qr.text, text)
        val scan = uniffi.hush_ffi.wifiParseQr(text!!)
        assertNotNull(scan)
        assertEquals(info, scan!!.wifi)
        assertEquals("pa:ss;word-123", scan.password)
    }

    @Test fun engineChecksThePassword() {
        assertNotNull(uniffi.hush_ffi.wifiCheck(WifiInfo("Home", "wpa", false), "short"))
        assertNull(uniffi.hush_ffi.wifiCheck(WifiInfo("Home", "wpa", false), "long-enough-pass"))
        assertNull(uniffi.hush_ffi.wifiCheck(WifiInfo("Open", "none", false), ""))
        assertNull(uniffi.hush_ffi.wifiParseQr("not a wifi code"))
        assertTrue(uniffi.hush_ffi.wifiParseQr("WIFI:T:nopass;S:Cafe;;")?.wifi?.security == "none")
    }
}
