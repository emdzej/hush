package app.hush

import androidx.compose.ui.res.stringResource

import android.app.KeyguardManager
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.lifecycle.compose.collectAsStateWithLifecycle

class MainActivity : ComponentActivity() {
    private val model: AppModel by viewModels()
    private var afterAuth: (() -> Unit)? = null

    private val authLauncher = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { r ->
        if (r.resultCode == RESULT_OK) afterAuth?.invoke()
        afterAuth = null
    }

    /**
     * The gate in front of revealing or copying a password, exporting, approving a device or removing one: the device
     * lock screen credential (M20). If the device has no lock screen set there is nothing to ask for and the action
     * goes ahead; the app says so (L27, [deviceSecure]).
     */
    fun authenticate(reason: Int = R.string.confirm_show, then: () -> Unit) {
        val km = getSystemService(Context.KEYGUARD_SERVICE) as KeyguardManager
        if (!km.isDeviceSecure) return then()
        @Suppress("DEPRECATION")
        val i = km.createConfirmDeviceCredentialIntent("Hush", getString(reason))
        if (i == null) return then()
        afterAuth = then
        authLauncher.launch(i)
    }

    /** Whether the phone has a screen lock, without which [authenticate] has nothing to ask for. */
    val deviceSecure: Boolean get() = (getSystemService(Context.KEYGUARD_SERVICE) as KeyguardManager).isDeviceSecure

    /** Passwords stay out of screenshots, screen recording and the recents thumbnail, in every build (M26). */
    fun setSecure(on: Boolean) {
        if (Capture.allowedForTests) return
        if (on) window.addFlags(WindowManager.LayoutParams.FLAG_SECURE) else window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent { HushTheme { Root(model, this) } }
    }

    override fun onStart() { super.onStart(); model.start() }
    override fun onStop() { model.stop(); super.onStop() }
}

private enum class Tab(@androidx.annotation.StringRes val label: Int) { Clips(R.string.tab_clips), Passwords(R.string.tab_passwords), Devices(R.string.tab_devices), Settings(R.string.tab_settings) }

@Composable
private fun Root(model: AppModel, activity: MainActivity) {
    val snap by model.snap.collectAsStateWithLifecycle()
    val failure by model.failure.collectAsStateWithLifecycle()
    val message by model.message.collectAsStateWithLifecycle()
    val phrase by model.recoveryPhrase.collectAsStateWithLifecycle()
    val host = remember { SnackbarHostState() }
    LaunchedEffect(message) { message?.let { host.showSnackbar(it); model.clearMessages() } }
    var tab by remember { mutableStateOf(Tab.Clips) }

    val status = snap.status
    androidx.compose.foundation.layout.Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
    MeshWatermark()
    Scaffold(
        containerColor = androidx.compose.ui.graphics.Color.Transparent,
        snackbarHost = { SnackbarHost(host) },
        bottomBar = {
            if (status?.initialized == true && phrase == null) NavigationBar {
                Tab.values().forEach { t ->
                    NavigationBarItem(
                        selected = tab == t, onClick = { tab = t }, label = { Text(stringResource(t.label)) },
                        icon = {
                            Icon(when (t) {
                                Tab.Clips -> Icons.Default.ContentPaste
                                Tab.Passwords -> Icons.Default.Key
                                Tab.Devices -> Icons.Default.Devices
                                Tab.Settings -> Icons.Default.Settings
                            }, null)
                        },
                    )
                }
            }
        },
    ) { pad ->
        androidx.compose.foundation.layout.Box(Modifier.padding(pad)) {
            when {
                status == null -> androidx.compose.foundation.layout.Box {}
                !status.initialized || phrase != null -> OnboardingScreen(model, snap)
                else -> when (tab) {
                    Tab.Clips -> ClipsScreen(model, snap)
                    Tab.Passwords -> PasswordsScreen(model, snap, activity)
                    Tab.Devices -> DevicesScreen(model, snap, activity)
                    Tab.Settings -> SettingsScreen(model, snap, activity)
                }
            }
        }
    }
    }
    failure?.let {
        AlertDialog(
            onDismissRequest = model::clearMessages, confirmButton = { TextButton(onClick = model::clearMessages) { Text(stringResource(R.string.ok)) } },
            title = { Text(stringResource(R.string.something_wrong)) }, text = { Text(it) },
        )
    }
}

/** Screenshot protection can be lifted only by the instrumentation tests of a debug build, never in a release. */
object Capture {
    @Volatile private var tests = false
    var allowedForTests: Boolean
        get() = BuildConfig.DEBUG && tests
        set(v) { tests = v }
}
