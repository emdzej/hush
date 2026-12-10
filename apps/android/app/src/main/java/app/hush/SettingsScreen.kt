package app.hush

import androidx.compose.ui.res.stringResource

import android.content.Context
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SettingsScreen(model: AppModel, snap: Snapshot, activity: MainActivity) {
    val ctx: Context = LocalContext.current
    val scope = rememberCoroutineScope()
    val st = snap.status
    var askExport by remember { mutableStateOf(false) }
    var newName by remember { mutableStateOf("") }
    var pass by remember { mutableStateOf("") }
    var pendingExport by remember { mutableStateOf<ByteArray?>(null) }
    var restoreData by remember { mutableStateOf<ByteArray?>(null) }
    var restoreWords by remember { mutableStateOf("") }
    val backupPicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) scope.launch {
            restoreData = withContext(Dispatchers.IO) { ctx.contentResolver.openInputStream(uri)?.use { it.readBytes() } }
        }
    }

    val importer = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) scope.launch {
            val data = withContext(Dispatchers.IO) { ctx.contentResolver.openInputStream(uri)?.use { it.readBytes() } }
            if (data != null) model.importCsv(data)
        }
    }
    val exporter = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { uri ->
        val bytes = pendingExport; pendingExport = null
        if (uri != null && bytes != null) scope.launch(Dispatchers.IO) { ctx.contentResolver.openOutputStream(uri)?.use { it.write(bytes) } }
    }

    val bluetooth by model.bluetooth.collectAsState()
    val askBluetooth = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { granted ->
        model.setBluetooth(granted.values.all { it })
    }

    Scaffold(containerColor = androidx.compose.ui.graphics.Color.Transparent, topBar = { TopAppBar(title = { Text(stringResource(R.string.tab_settings)) }) }) { pad ->
        Column(Modifier.padding(pad).padding(16.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            // Without a screen lock the gate has nothing to ask for: say so rather than skip it silently (L27).
            if (!activity.deviceSecure) Card {
                Text(stringResource(R.string.set_no_lock), color = MaterialTheme.colorScheme.error, modifier = Modifier.testTag("noScreenLock"))
            }
            Card {
                Text(stringResource(R.string.set_identity), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
                Text(st?.identityName?.takeIf { it.isNotBlank() } ?: stringResource(R.string.set_unnamed), modifier = Modifier.testTag("identityNameShown"))
                OutlinedTextField(newName, { newName = it }, label = { Text(stringResource(R.string.set_new_name)) }, singleLine = true, modifier = Modifier.fillMaxWidth().testTag("newIdentityName"))
                OutlinedButton(onClick = { model.renameIdentity(newName); newName = "" }, enabled = newName.isNotBlank(), modifier = Modifier.testTag("renameIdentity")) { Text(stringResource(R.string.set_rename)) }
                Text(stringResource(R.string.set_name_note), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Card {
                Text(stringResource(R.string.set_network), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
                Text(stringResource(R.string.set_this_device, st?.deviceName.orEmpty()))
                Text(stringResource(R.string.set_listening, st?.listen.orEmpty()), color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (model.bluetoothSupported) Card {
                Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(stringResource(R.string.ble_switch))
                        Text(stringResource(R.string.ble_note),
                            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    // The permission is asked for here, the first time it is switched on.
                    Switch(bluetooth, { on ->
                        if (on && !BleLink.hasPermissions(ctx)) askBluetooth.launch(BleLink.permissions()) else model.setBluetooth(on)
                    }, modifier = Modifier.testTag("bluetoothSync"))
                }
            }
            Card {
                Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(stringResource(R.string.set_pause))
                        Text(stringResource(R.string.set_pause_note),
                            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    Switch(st?.paused == true, { model.setPaused(it) })
                }
                Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(stringResource(R.string.set_previews))
                        Text(stringResource(R.string.set_previews_note),
                            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    Switch(st?.previews == true, { model.setPreviews(it) }, Modifier.testTag("previews"))
                }
            }
            Card {
                Text(stringResource(R.string.tab_passwords), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
                OutlinedButton(onClick = { importer.launch(arrayOf("text/csv", "text/comma-separated-values", "*/*")) }) { Text("Import Apple Passwords CSV…") }
                OutlinedButton(onClick = { askExport = true }) { Text(stringResource(R.string.set_export)) }
                Text(stringResource(R.string.set_backup_note),
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            // Backups that only the recovery words open: one a day here, and one saved elsewhere on request (H3).
            Card {
                Text(stringResource(R.string.set_backups), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
                Text(stringResource(R.string.set_last_backup, st?.lastBackupMs?.let { java.text.DateFormat.getDateTimeInstance().format(java.util.Date(it.toLong())) } ?: stringResource(R.string.set_none_yet)))
                OutlinedButton(onClick = {
                    activity.authenticate(R.string.confirm_export) {
                        scope.launch { model.backupData()?.let { pendingExport = it; exporter.launch(uniffi.hush_ffi.backupFileName()) } }
                    }
                }) { Text(stringResource(R.string.set_backup_save)) }
                OutlinedButton(onClick = { backupPicker.launch(arrayOf("*/*")) }, Modifier.testTag("restoreBackup")) { Text(stringResource(R.string.set_backup_restore)) }
                Text(stringResource(R.string.set_backups_note), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Card {
                Text(stringResource(R.string.set_autofill), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
                Text(stringResource(R.string.set_autofill_how), color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Card {
                Text(stringResource(R.string.set_about), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
                Text("Hush ${BuildConfig.VERSION_NAME}")
                Text(stringResource(R.string.set_license), color = MaterialTheme.colorScheme.onSurfaceVariant)
                Text(stringResource(R.string.set_privacy), color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
    if (restoreData != null) AlertDialog(
        onDismissRequest = { restoreData = null; restoreWords = "" },
        title = { Text(stringResource(R.string.set_backup_restore_title)) },
        text = {
            Column {
                Text(stringResource(R.string.set_backup_restore_body), style = MaterialTheme.typography.bodySmall)
                OutlinedTextField(restoreWords, { restoreWords = it }, label = { Text(stringResource(R.string.words_label)) },
                    keyboardOptions = androidx.compose.foundation.text.KeyboardOptions(keyboardType = androidx.compose.ui.text.input.KeyboardType.Password, autoCorrectEnabled = false))
            }
        },
        confirmButton = {
            TextButton(enabled = restoreWords.trim().split(Regex("\\s+")).size == 24, onClick = {
                val (w, d) = restoreWords to restoreData; restoreWords = ""; restoreData = null
                if (d != null) model.restoreBackup(w.trim().split(Regex("\\s+")).joinToString(" "), d)
            }) { Text(stringResource(R.string.restore)) }
        },
        dismissButton = { TextButton(onClick = { restoreData = null; restoreWords = "" }) { Text(stringResource(R.string.cancel)) } },
    )
    if (askExport) AlertDialog(
        onDismissRequest = { askExport = false; pass = "" },
        title = { Text(stringResource(R.string.set_pass_title)) },
        text = {
            Column {
                OutlinedTextField(pass, { pass = it }, singleLine = true, visualTransformation = androidx.compose.ui.text.input.PasswordVisualTransformation())
                Text(stringResource(R.string.set_pass_note), style = MaterialTheme.typography.bodySmall)
            }
        },
        confirmButton = {
            TextButton(enabled = pass.length >= 8, onClick = {
                val p = pass; pass = ""; askExport = false
                activity.authenticate(R.string.confirm_export) {
                    scope.launch { model.exportEncrypted(p)?.let { pendingExport = it; exporter.launch("hush-backup.hushbak") } }
                }
            }) { Text(stringResource(R.string.export)) }
        },
        dismissButton = { TextButton(onClick = { askExport = false; pass = "" }) { Text(stringResource(R.string.cancel)) } },
    )
}
