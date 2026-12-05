package app.hush

import android.app.Application
import android.content.Context
import android.net.wifi.WifiManager
import uniffi.hush_ffi.Hush
import java.io.File

/**
 * Owns the engine so the activity, Autofill and the keyboard share one process-wide instance.
 * Foreground-only: the engine runs while an Hush screen is visible (see [acquire]/[release]) and is shut
 * down shortly after the last one goes away. There is no foreground service, so Hush does not sync in the
 * background; other devices catch up the next time you open it.
 */
class HushApplication : Application() {
    private val lock = Any()
    private var engine: Hush? = null
    private var users = 0
    private var multicast: WifiManager.MulticastLock? = null
    private var ble: BleLink? = null

    /** The name this device goes by in the network: the phone's model, with the maker when the model lacks it. */
    fun defaultDeviceName(): String {
        val m = android.os.Build.MODEL ?: "Android"
        return if (m.startsWith(android.os.Build.MANUFACTURER ?: "", ignoreCase = true)) m else "${android.os.Build.MANUFACTURER} $m"
    }

    val engineDir: File get() = File(filesDir, "hush").apply { mkdirs() }

    /** Blocking (opens SQLCipher, binds a socket): call off the main thread. */
    fun acquire(deviceName: String, port: Int = 0): Hush = synchronized(lock) {
        users++
        engine ?: Hush.startWrapped(engineDir.path, deviceName, AndroidKeyWrapper(), port.toUShort(), true).also {
            engine = it
            // mDNS needs the Wi-Fi multicast lock; without it Android drops multicast packets.
            val wm = getSystemService(Context.WIFI_SERVICE) as WifiManager
            multicast = wm.createMulticastLock("hush-mdns").apply { setReferenceCounted(false); acquire() }
            if (BleLink.supported(this)) ble = BleLink(this, it).also { b -> if (bluetoothOn) b.start() }
        }
    }

    /** Bluetooth LE sync is opt-in (Settings): this phone then advertises while Hush is open. */
    var bluetoothOn: Boolean
        get() = getSharedPreferences("hush", MODE_PRIVATE).getBoolean("bluetooth", false)
        private set(v) { getSharedPreferences("hush", MODE_PRIVATE).edit().putBoolean("bluetooth", v).apply() }

    /** Turns it on or off; true if it is running. Needs the permissions from [BleLink.permissions] first. */
    fun setBluetooth(on: Boolean): Boolean = synchronized(lock) {
        bluetoothOn = on
        val b = ble ?: return false
        if (on) b.start() else { b.stop(); false }
    }

    fun release() = synchronized(lock) {
        users = (users - 1).coerceAtLeast(0)
        if (users == 0) {
            ble?.close()
            ble = null
            engine?.shutdown()
            engine?.close()
            engine = null
            multicast?.takeIf { it.isHeld }?.release()
            multicast = null
        }
    }
}
