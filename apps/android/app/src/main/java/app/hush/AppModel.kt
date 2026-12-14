package app.hush

import android.app.Application
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PersistableBundle
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Job
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.hush_ffi.*
import java.io.File
import java.util.concurrent.Executors

/** Everything the UI shows, fetched together so a screen never mixes two moments in time. */
data class Snapshot(
    val status: StatusInfo? = null,
    val devices: List<DeviceInfo> = emptyList(),
    val pending: List<PendingInfo> = emptyList(),
    val discovered: List<DiscoveredInfo> = emptyList(),
    val clips: List<ClipInfo> = emptyList(),
    val entries: List<EntrySummary> = emptyList(),
)

/**
 * Owns the engine handle for the UI. Every engine call can block (network, disk), so they all run on
 * one background thread and never on the main thread.
 */
class AppModel(app: Application) : AndroidViewModel(app) {
    private val hushApp = app as HushApplication
    private val io: CoroutineDispatcher = Executors.newSingleThreadExecutor { Thread(it, "hush-engine") }.asCoroutineDispatcher()
    private val main = Handler(Looper.getMainLooper())

    private val _snap = MutableStateFlow(Snapshot())
    val snap: StateFlow<Snapshot> = _snap
    /** Shown once after creating an identity, then dropped from memory. */
    val recoveryPhrase = MutableStateFlow<String?>(null)
    val message = MutableStateFlow<String?>(null)
    val failure = MutableStateFlow<String?>(null)

    /** Bluetooth LE sync (Settings): whether it is on, and whether this phone has the radio at all. */
    val bluetooth = MutableStateFlow(hushApp.bluetoothOn)
    val bluetoothSupported = BleLink.supported(app)

    fun setBluetooth(on: Boolean) {
        val running = hushApp.setBluetooth(on)
        bluetooth.value = on
        if (on && !running) message.value = s(R.string.ble_unavailable)
    }

    private var hush: Hush? = null
    private var poller: Job? = null
    private var holding = false

    // lifecycle: foreground only (see HushApplication)

    fun start() {
        if (holding) return
        holding = true
        viewModelScope.launch(io) { pruneClipFiles(File(getApplication<Application>().cacheDir, "clips")) }
        viewModelScope.launch {
            try {
                hush = withContext(io) { hushApp.acquire(deviceName()) }
                poll()
            } catch (e: Exception) {
                holding = false
                failure.value = describe(e)
            }
        }
    }

    fun stop() {
        poller?.cancel(); poller = null
        if (!holding) return
        holding = false
        hush = null
        viewModelScope.launch(io) { hushApp.release() }
    }

    private fun deviceName(): String = hushApp.defaultDeviceName()

    private fun poll() {
        poller?.cancel()
        poller = viewModelScope.launch {
            while (isActive) { refresh(); delay(1500) }
        }
    }

    fun describe(e: Throwable): String = (e as? HushException.Failed)?.message ?: (e.message ?: e.javaClass.simpleName)

    private suspend fun <T> engine(work: (Hush) -> T): T {
        val h = hush ?: throw HushException.Failed(s(R.string.engine_not_running))
        return withContext(io) { work(h) }
    }

    private suspend fun attempt(work: suspend () -> Unit) {
        try { work() } catch (e: Exception) { failure.value = describe(e) }
    }

    suspend fun refresh() {
        val h = hush ?: return
        val s = try {
            withContext(io) {
                val st = h.status()
                var out = Snapshot(status = st, discovered = h.discovered())
                if (st.initialized) {
                    out = out.copy(
                        devices = runCatching { h.devices() }.getOrDefault(emptyList()),
                        pending = h.pending(),
                        clips = runCatching { h.clipList(100u) }.getOrDefault(emptyList()),
                        entries = runCatching { h.vaultList() }.getOrDefault(emptyList()),
                    )
                }
                out
            }
        } catch (_: Exception) { return }
        if (_snap.value != s) _snap.value = s
    }

    // identity and joining

    fun createIdentity(name: String) = viewModelScope.launch {
        attempt { recoveryPhrase.value = engine { it.initNamed(name.trim()) } }
        refresh()
    }

    /** `name` is optional: without it the identity keeps whatever name its other devices give it. */
    fun restore(phrase: String, name: String = "") = viewModelScope.launch {
        attempt { engine { if (name.isBlank()) it.restore(phrase.trim()) else it.restoreNamed(phrase.trim(), name.trim()) } }
        refresh()
    }

    fun renameIdentity(name: String) = viewModelScope.launch {
        attempt { engine { it.setIdentityName(name.trim()) }; message.value = s(R.string.set_renamed) }
        refresh()
    }

    fun join(addresses: List<String>) = viewModelScope.launch {
        attempt { engine { it.joinStart(addresses) } }
        refresh()
    }

    /** On this (joining) device: whether the other device shows the same code. The join finishes only after true. */
    fun joinConfirm(same: Boolean) = viewModelScope.launch {
        attempt { engine { it.joinConfirm(same) } }
        if (!same) message.value = s(R.string.ob_join_cancelled)
        refresh()
    }

    fun approve(p: PendingInfo) = viewModelScope.launch { attempt { engine { it.approve(p.code) } }; refresh() }
    fun deny(p: PendingInfo) = viewModelScope.launch { attempt { engine { it.deny(p.code) } }; refresh() }
    fun remove(d: DeviceInfo) = viewModelScope.launch {
        attempt { engine { it.removeDevice(d.key) }; message.value = s(R.string.dev_removed, d.name) }
        refresh()
    }

    // clips

    /** Fetch (if needed) and copy the clip. Returns a cache file to share when it is not text. */
    suspend fun copy(c: ClipInfo): File? {
        try {
            val data = engine { it.clipContent(c.id) }
            if (c.mime.startsWith("text/")) {
                clipboard().setPrimaryClip(ClipData.newPlainText("Hush", String(data, Charsets.UTF_8)))
                message.value = s(R.string.clip_copied)
            } else {
                val dir = File(getApplication<Application>().cacheDir, "clips").apply { mkdirs() }
                pruneClipFiles(dir)
                val f = File(dir, (c.name?.takeIf { it.isNotBlank() } ?: "clip-${c.id.take(6)}").replace('/', '_'))
                f.writeBytes(data)
                message.value = s(R.string.clip_fetched)
                return f
            }
        } catch (e: Exception) { failure.value = describe(e) }
        return null
    }

    suspend fun imageBytes(c: ClipInfo): ByteArray? =
        if (!c.cached) null else runCatching { engine { it.clipContent(c.id) } }.getOrNull()

    /** Sends what is on the clipboard now. Android only lets the foreground app read it, so this is manual. */
    fun sendClipboard() = viewModelScope.launch {
        attempt {
            val item = clipboard().primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)
            val text = item?.coerceToText(getApplication())?.toString().orEmpty()
            if (text.isEmpty()) throw HushException.Failed(s(R.string.clip_empty_board))
            engine { it.clipSend(text.toByteArray(), "text/plain", null, false) }
            message.value = s(R.string.clip_sent)
        }
        refresh()
    }

    fun pin(c: ClipInfo) = viewModelScope.launch { attempt { engine { it.clipPin(c.id, !c.pinned) } }; refresh() }

    // passwords

    suspend fun detail(id: String): EntryDetail? =
        try { engine { it.vaultGet(id) } } catch (e: Exception) { failure.value = describe(e); null }

    /** Saves a login; false (with the reason shown) if the engine refused it, e.g. an unreadable one-time-code setup. */
    suspend fun save(id: String?, title: String, url: String, username: String, password: String, notes: String, otp: String,
                     fields: List<uniffi.hush_ffi.FieldInfo>): Boolean {
        var ok = false
        attempt { engine { it.vaultPut(id, title, url, username, password, notes, otp.trim(), fields) }; ok = true }
        refresh()
        return ok
    }

    /** Saves a Wi-Fi network (title defaults to its name); false with the reason shown if the engine refused it. */
    suspend fun saveWifi(id: String?, wifi: uniffi.hush_ffi.WifiInfo, password: String, notes: String): Boolean {
        var ok = false
        attempt { engine { it.vaultPutWifi(id, "", wifi, password, notes) }; ok = true }
        refresh()
        return ok
    }

    /** The engine's own check of a network (password length for the security chosen), or null when it is fine. */
    fun wifiError(wifi: uniffi.hush_ffi.WifiInfo, password: String): String? = runCatching { uniffi.hush_ffi.wifiCheck(wifi, password) }.getOrNull()

    /** The join QR code for a network, drawn by the screen. */
    fun wifiQr(wifi: uniffi.hush_ffi.WifiInfo, password: String): uniffi.hush_ffi.QrCode? = runCatching { uniffi.hush_ffi.wifiQr(wifi, password) }.getOrNull()

    /** The current one-time code of a login, or null if it has none. */
    suspend fun code(id: String): uniffi.hush_ffi.OtpCode? =
        try { engine { it.vaultCode(id) } } catch (_: Exception) { null }

    fun delete(e: EntrySummary) = viewModelScope.launch { attempt { engine { it.vaultDelete(e.id) } }; refresh() }

    fun importCsv(data: ByteArray) = viewModelScope.launch {
        attempt {
            val n = engine { it.importCsv(data) }
            message.value = getApplication<Application>().resources.getQuantityString(R.plurals.set_imported, n.toInt(), n.toInt())
        }
        refresh()
    }

    /** A backup that only the recovery phrase opens, to save somewhere else (H3). Hush also keeps one a day here. */
    suspend fun backupData(): ByteArray? =
        try { engine { it.backupData() } } catch (e: Exception) { failure.value = describe(e); null }

    /** Bring back the passwords in a backup, opened with the recovery phrase. */
    fun restoreBackup(phrase: String, data: ByteArray) = viewModelScope.launch {
        attempt {
            val n = engine { it.restoreBackup(phrase, data) }
            message.value = getApplication<Application>().resources.getQuantityString(R.plurals.set_restored, n.toInt(), n.toInt())
        }
        refresh()
    }

    /** Two devices removed each other: a removal the recovery phrase signs settles it (H1). */
    fun removeWithPhrase(d: DeviceInfo, phrase: String) = viewModelScope.launch {
        attempt { engine { it.removeDeviceWithPhrase(d.key, phrase) }; message.value = s(R.string.dev_removed, d.name) }
        refresh()
    }

    suspend fun exportEncrypted(passphrase: String): ByteArray? =
        try { engine { it.exportEncrypted(passphrase) } } catch (e: Exception) { failure.value = describe(e); null }

    fun setPaused(p: Boolean) = viewModelScope.launch { attempt { engine { it.setPaused(p) } }; refresh() }
    fun setPreviews(on: Boolean) = viewModelScope.launch { attempt { engine { it.setPreviews(on) } }; refresh() }

    /** Keep clips for [ms] (also how long this phone's clips last everywhere) and at most [count] (0: no limit). */
    fun setClipKeep(ms: ULong, count: UInt) = viewModelScope.launch { attempt { engine { it.setClipKeep(ms, count) } }; refresh() }

    /** Copy a secret that is flagged sensitive (hidden from previews, API 33+) and clears itself after 30 s. */
    fun copySecret(secret: String) {
        val cm = clipboard()
        val clip = ClipData.newPlainText("Hush password", secret)
        if (Build.VERSION.SDK_INT >= 33) {
            clip.description.extras = PersistableBundle().apply { putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, true) }
        }
        cm.setPrimaryClip(clip)
        message.value = s(R.string.pw_copied)
        main.postDelayed({
            // Only clear our own copy; leave anything the user copied since.
            val cur = cm.primaryClip
            if (cur != null && cur.description.label == "Hush password") {
                if (Build.VERSION.SDK_INT >= 28) cm.clearPrimaryClip() else cm.setPrimaryClip(ClipData.newPlainText("", ""))
            }
        }, 30_000)
    }

    private fun s(id: Int, vararg a: Any): String = getApplication<Application>().getString(id, *a)

    fun clearMessages() { message.value = null; failure.value = null }

    private fun clipboard() = getApplication<Application>().getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager

    override fun onCleared() { stop() }
}

/**
 * Fetched file and image clips are written to the cache only so they can be shared, and kept just long enough for
 * the receiving app to read them (L20). Called before each new one and whenever the app starts.
 */
internal fun pruneClipFiles(dir: File, maxAgeMs: Long = 10 * 60_000L, now: Long = System.currentTimeMillis()) {
    dir.listFiles()?.forEach { if (now - it.lastModified() > maxAgeMs) it.delete() }
}
