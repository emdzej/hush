package app.hush

import android.annotation.SuppressLint
import android.bluetooth.*
import android.bluetooth.le.AdvertiseCallback
import android.bluetooth.le.AdvertiseData
import android.bluetooth.le.AdvertiseSettings
import android.bluetooth.le.BluetoothLeAdvertiser
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.ParcelUuid
import uniffi.hush_ffi.Hush
import uniffi.hush_ffi.LinkSink
import uniffi.hush_ffi.bleLayout
import java.util.UUID

/** The arithmetic of the Bluetooth link, apart from the radio so it can be tested. */
object BleFrames {
    const val ATT_HEADER = 3
    const val DEFAULT_MTU = 23

    /** The largest frame a link carries: the ATT payload (MTU - 3), at most [limit]. */
    fun frameSize(mtu: Int, limit: Int): Int = (mtu - ATT_HEADER).coerceIn(1, limit)

    /** What the presence characteristic holds: the token, then the largest notification as a big-endian u16. */
    fun presence(token: ByteArray, mtu: Int, limit: Int): ByteArray {
        val n = frameSize(mtu, limit)
        return token + byteArrayOf((n shr 8).toByte(), (n and 0xff).toByte())
    }

    /** True for a "notifications on" write to the client configuration descriptor. */
    fun notificationsOn(value: ByteArray?): Boolean = value != null && value.size >= 2 && value[0].toInt() and 0x01 != 0
}

/**
 * Frames waiting for the radio, in order, never reordered. Bounded: when the radio stalls, new frames are dropped
 * rather than queued without end (QUIC resends what is lost).
 */
class Outbox(private val max: Int = MAX) {
    private val q = ArrayDeque<Pair<UInt, ByteArray>>()
    val size: Int get() = q.size
    fun add(link: UInt, frame: ByteArray) { if (q.size < max) q.addLast(link to frame) }
    fun peek(): Pair<UInt, ByteArray>? = q.firstOrNull()
    fun pop() { q.removeFirstOrNull() }
    fun drop(link: UInt) { q.removeAll { it.first == link } }
    fun clear() = q.clear()

    companion object { const val MAX = 4096 }
}

/**
 * Hush over Bluetooth LE, the phone's side: a GATT peripheral that a Mac or PC (whose hushd is the central)
 * connects to when you share no network. The engine does everything above the radio (QUIC, the same device-key
 * handshake as over Wi-Fi); this only moves frames. Layout: [bleLayout]. Foreground only, like the engine.
 *
 * Not exercised on an emulator (it has no Bluetooth LE): compiled and unit-tested ([BleFrames], [Outbox]) only.
 */
@SuppressLint("MissingPermission") // the caller checks [hasPermissions] before [start]
class BleLink(private val context: Context, private val hush: Hush) : LinkSink {
    private val layout = bleLayout()
    private val thread = HandlerThread("hush-ble").apply { start() }
    private val h = Handler(thread.looper)
    private val serviceUuid = UUID.fromString(layout.service)
    private val limit = layout.maxFrame.toInt()

    private var server: BluetoothGattServer? = null
    private var advertiser: BluetoothLeAdvertiser? = null
    private var tx: BluetoothGattCharacteristic? = null
    private val mtuOf = HashMap<String, Int>()
    private val linkOf = HashMap<String, UInt>()
    private val deviceOf = HashMap<UInt, BluetoothDevice>()
    private val outbox = Outbox()
    private var inFlight = false
    private var nextLink = 0x8000_0000u
    private var running = false

    init {
        // One driver per engine; the radio itself starts and stops with [start] and [stop].
        runCatching { hush.setLinkSink(this) }
    }

    companion object {
        private val CCC: UUID = UUID.fromString("00002902-0000-1000-8000-00805f9b34fb")

        fun supported(context: Context) = context.packageManager.hasSystemFeature(PackageManager.FEATURE_BLUETOOTH_LE)

        /** The runtime permissions to ask for before [start]; none below Android 12. */
        fun permissions(): Array<String> =
            if (Build.VERSION.SDK_INT >= 31) arrayOf(android.Manifest.permission.BLUETOOTH_ADVERTISE, android.Manifest.permission.BLUETOOTH_CONNECT) else emptyArray()

        fun hasPermissions(context: Context) = permissions().all { context.checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED }
    }

    /** Opens the GATT server and starts advertising. False if Bluetooth is off, missing or not allowed. */
    fun start(): Boolean {
        if (running) return true
        if (!supported(context) || !hasPermissions(context)) return false
        val bm = context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager ?: return false
        val adapter = bm.adapter?.takeIf { it.isEnabled } ?: return false
        running = true
        h.post {
            val svc = BluetoothGattService(serviceUuid, BluetoothGattService.SERVICE_TYPE_PRIMARY)
            val presence = BluetoothGattCharacteristic(UUID.fromString(layout.presence), BluetoothGattCharacteristic.PROPERTY_READ, BluetoothGattCharacteristic.PERMISSION_READ)
            val rx = BluetoothGattCharacteristic(
                UUID.fromString(layout.rx),
                BluetoothGattCharacteristic.PROPERTY_WRITE or BluetoothGattCharacteristic.PROPERTY_WRITE_NO_RESPONSE,
                BluetoothGattCharacteristic.PERMISSION_WRITE,
            )
            val txc = BluetoothGattCharacteristic(UUID.fromString(layout.tx), BluetoothGattCharacteristic.PROPERTY_NOTIFY, BluetoothGattCharacteristic.PERMISSION_READ)
            txc.addDescriptor(BluetoothGattDescriptor(CCC, BluetoothGattDescriptor.PERMISSION_READ or BluetoothGattDescriptor.PERMISSION_WRITE))
            svc.addCharacteristic(presence); svc.addCharacteristic(rx); svc.addCharacteristic(txc)
            tx = txc
            server = bm.openGattServer(context, callback)?.also { it.addService(svc) }
            advertiser = adapter.bluetoothLeAdvertiser
            advertiser?.startAdvertising(
                AdvertiseSettings.Builder().setAdvertiseMode(AdvertiseSettings.ADVERTISE_MODE_LOW_LATENCY).setConnectable(true).setTimeout(0).build(),
                AdvertiseData.Builder().setIncludeDeviceName(false).addServiceUuid(ParcelUuid(serviceUuid)).build(),
                advertiseCallback,
            )
        }
        return true
    }

    /** Stops advertising, drops every link and closes the server. */
    fun stop() {
        if (!running) return
        running = false
        h.post { teardown() }
    }

    /** Stops the radio and the thread for good, and returns once the links are down: the engine goes away next. */
    fun close() {
        running = false
        val done = java.util.concurrent.CountDownLatch(1)
        if (h.post { teardown(); thread.quitSafely(); done.countDown() }) done.await(2, java.util.concurrent.TimeUnit.SECONDS)
    }

    private fun teardown() {
        advertiser?.stopAdvertising(advertiseCallback)
        advertiser = null
        for (link in deviceOf.keys.toList()) runCatching { hush.linkDown(link) }
        linkOf.clear(); deviceOf.clear(); mtuOf.clear(); outbox.clear(); inFlight = false
        server?.close()
        server = null
        tx = null
    }

    // LinkSink: called from an engine thread; queue the frame and return.
    override fun send(link: UInt, frame: ByteArray) {
        h.post { outbox.add(link, frame); flush() }
    }

    private fun flush() {
        val srv = server ?: return
        val c = tx ?: return
        while (!inFlight) {
            val (link, frame) = outbox.peek() ?: return
            val dev = deviceOf[link]
            if (dev == null) { outbox.pop(); continue } // the link went away
            val ok = if (Build.VERSION.SDK_INT >= 33) {
                srv.notifyCharacteristicChanged(dev, c, false, frame) == BluetoothStatusCodes.SUCCESS
            } else {
                @Suppress("DEPRECATION") run { c.value = frame; srv.notifyCharacteristicChanged(dev, c, false) }
            }
            if (ok) { outbox.pop(); inFlight = true } else { h.postDelayed({ flush() }, 20); return } // the stack is busy: try again, in order
        }
    }

    private val advertiseCallback = object : AdvertiseCallback() {}

    private val callback = object : BluetoothGattServerCallback() {
        override fun onConnectionStateChange(device: BluetoothDevice, status: Int, newState: Int) {
            if (newState == BluetoothProfile.STATE_DISCONNECTED) dropLink(device)
        }

        override fun onMtuChanged(device: BluetoothDevice, mtu: Int) { mtuOf[device.address] = mtu }

        override fun onCharacteristicReadRequest(device: BluetoothDevice, requestId: Int, offset: Int, c: BluetoothGattCharacteristic) {
            val srv = server ?: return
            val token = if (c.uuid == UUID.fromString(layout.presence)) runCatching { hush.presenceToken() }.getOrNull() else null
            if (token == null) { srv.sendResponse(device, requestId, BluetoothGatt.GATT_READ_NOT_PERMITTED, offset, null); return }
            val value = BleFrames.presence(token, mtuOf[device.address] ?: BleFrames.DEFAULT_MTU, limit)
            if (offset > value.size) { srv.sendResponse(device, requestId, BluetoothGatt.GATT_INVALID_OFFSET, offset, null); return }
            srv.sendResponse(device, requestId, BluetoothGatt.GATT_SUCCESS, offset, value.copyOfRange(offset, value.size))
        }

        override fun onDescriptorWriteRequest(device: BluetoothDevice, requestId: Int, d: BluetoothGattDescriptor, preparedWrite: Boolean, responseNeeded: Boolean, offset: Int, value: ByteArray?) {
            if (d.uuid == CCC && d.characteristic.uuid == UUID.fromString(layout.tx)) {
                if (BleFrames.notificationsOn(value)) {
                    if (linkOf[device.address] == null) {
                        val link = nextLink++
                        linkOf[device.address] = link
                        deviceOf[link] = device
                        val size = BleFrames.frameSize(mtuOf[device.address] ?: BleFrames.DEFAULT_MTU, limit)
                        runCatching { hush.linkUp(link, size.toUInt(), false) }
                    }
                } else {
                    dropLink(device)
                }
            }
            if (responseNeeded) server?.sendResponse(device, requestId, BluetoothGatt.GATT_SUCCESS, offset, value)
        }

        override fun onCharacteristicWriteRequest(device: BluetoothDevice, requestId: Int, c: BluetoothGattCharacteristic, preparedWrite: Boolean, responseNeeded: Boolean, offset: Int, value: ByteArray?) {
            val link = linkOf[device.address]
            if (c.uuid == UUID.fromString(layout.rx) && link != null && value != null) runCatching { hush.linkFrame(link, value) }
            if (responseNeeded) server?.sendResponse(device, requestId, if (link != null) BluetoothGatt.GATT_SUCCESS else BluetoothGatt.GATT_WRITE_NOT_PERMITTED, offset, null)
        }

        override fun onNotificationSent(device: BluetoothDevice, status: Int) {
            inFlight = false
            flush()
        }
    }

    private fun dropLink(device: BluetoothDevice) {
        mtuOf.remove(device.address)
        val link = linkOf.remove(device.address) ?: return
        deviceOf.remove(link)
        outbox.drop(link)
        runCatching { hush.linkDown(link) }
        inFlight = false
    }
}
