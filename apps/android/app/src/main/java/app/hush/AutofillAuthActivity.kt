package app.hush

import androidx.compose.ui.res.stringResource

import android.app.Activity
import android.app.KeyguardManager
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.service.autofill.Dataset
import android.view.WindowManager
import android.view.autofill.AutofillId
import android.view.autofill.AutofillManager
import android.view.autofill.AutofillValue
import android.widget.RemoteViews
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.material3.OutlinedButton
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import uniffi.hush_ffi.EntrySummary
import uniffi.hush_ffi.HushReader

/**
 * The gate and the picker for Autofill: device lock first (if the device has one), then the credential list.
 * It reads the vault through a read-only [HushReader] (no networking), so it works whether or not Hush is open,
 * and it fetches a password only for the entry the user taps.
 */
class AutofillAuthActivity : ComponentActivity() {
    private var reader: HushReader? = null
    private var entries by mutableStateOf<List<EntrySummary>?>(null)
    private var problem by mutableStateOf<String?>(null)
    private var showAll by mutableStateOf(false)

    private val unlock = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { r ->
        if (r.resultCode == RESULT_OK) load() else { setResult(RESULT_CANCELED); finish() }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // The list names accounts: keep it out of screenshots and the recents thumbnail (not in debug builds, so CI can screenshot).
        if (!BuildConfig.DEBUG) window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        val domain = intent.getStringExtra(EXTRA_DOMAIN)
        val pkg = intent.getStringExtra(EXTRA_PACKAGE)
        setContent {
            HushTheme {
                Surface(Modifier.fillMaxSize()) {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text("Hush", style = MaterialTheme.typography.headlineSmall)
                        Text(domain ?: pkg ?: stringResource(R.string.af_this_app), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        val list = entries
                        when {
                            problem != null -> Text(problem!!, color = MaterialTheme.colorScheme.error)
                            list == null -> Text(stringResource(R.string.af_unlocking))
                            list.isEmpty() -> Text(stringResource(R.string.af_none))
                            else -> {
                                // Only the logins saved for this site (or app). The moment a look-alike asks is when
                                // nothing matches, so then nothing is listed until asked for, with a warning (M23).
                                val service = domain ?: pkg?.let { "android://$it" }
                                val matching = if (service != null) list.filter { Fmt.matches(it.url, service) } else emptyList()
                                val where = domain ?: pkg ?: getString(R.string.af_this_app)
                                if (matching.isEmpty() && !showAll) {
                                    Text(stringResource(R.string.af_none_for_site, where))
                                    Text(stringResource(R.string.af_check_address), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                    OutlinedButton(onClick = { showAll = true }, modifier = Modifier.testTag("autofillShowAll")) { Text(stringResource(R.string.af_show_all)) }
                                } else {
                                    if (matching.isEmpty()) Text(stringResource(R.string.af_not_saved_here, where), color = MaterialTheme.colorScheme.error)
                                    LazyColumn(Modifier.testTag("autofillList")) {
                                        items(if (matching.isEmpty()) list else matching, key = { it.id }) { e ->
                                            ListItem(
                                                headlineContent = { Text(e.title.ifEmpty { Fmt.host(e.url) }) },
                                                supportingContent = { Text(e.username) },
                                                modifier = Modifier.clickable { choose(e) },
                                            )
                                            HorizontalDivider()
                                        }
                                    }
                                }
                            }
                        }
                        TextButton(onClick = { setResult(RESULT_CANCELED); finish() }) { Text(stringResource(R.string.cancel)) }
                    }
                }
            }
        }
        val km = getSystemService(Context.KEYGUARD_SERVICE) as KeyguardManager
        @Suppress("DEPRECATION")
        val i = if (km.isDeviceSecure) km.createConfirmDeviceCredentialIntent("Hush", getString(R.string.confirm_fill)) else null
        if (i != null) unlock.launch(i) else load()
    }

    private fun load() {
        try {
            val r = HushReader.openWrapped((application as HushApplication).engineDir.path, AndroidKeyWrapper())
            reader = r
            // Wi-Fi networks are not logins: never offered for a field.
            entries = r.vaultList().filter { !it.wifi }
        } catch (e: Exception) {
            problem = getString(R.string.af_not_set_up)
        }
    }

    private fun choose(e: EntrySummary) {
        val r = reader ?: return
        val detail = try { r.vaultGet(e.id) } catch (_: Exception) { problem = getString(R.string.af_read_failed); return }
        @Suppress("DEPRECATION")
        val ds = Dataset.Builder(RemoteViews(packageName, R.layout.autofill_item).apply { setTextViewText(android.R.id.text1, e.title) })
        val user = intent.getParcelableExtra<AutofillId>(EXTRA_USER)
        val pw = intent.getParcelableExtra<AutofillId>(EXTRA_PASSWORD)
        if (user != null) ds.setValue(user, AutofillValue.forText(detail.username))
        if (pw != null) ds.setValue(pw, AutofillValue.forText(detail.password))
        // A form that asks for a one-time code (platform hint) gets the current code of this login.
        val otpId = intent.getParcelableExtra<AutofillId>(EXTRA_OTP)
        if (otpId != null && detail.otp.isNotEmpty()) runCatching { r.vaultCode(e.id) }.getOrNull()?.let { ds.setValue(otpId, AutofillValue.forText(it.code)) }
        setResult(Activity.RESULT_OK, Intent().putExtra(AutofillManager.EXTRA_AUTHENTICATION_RESULT, ds.build()))
        finish()
    }

    override fun onDestroy() { reader?.close(); super.onDestroy() }

    companion object {
        const val EXTRA_USER = "hush.user"
        const val EXTRA_PASSWORD = "hush.password"
        const val EXTRA_OTP = "hush.otp"
        const val EXTRA_DOMAIN = "hush.domain"
        const val EXTRA_PACKAGE = "hush.package"
    }
}
