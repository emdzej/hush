package app.hush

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
fun SettingsScreen(model: AppModel, snap: Snapshot) {
    val ctx: Context = LocalContext.current
    val scope = rememberCoroutineScope()
    val st = snap.status
    var askExport by remember { mutableStateOf(false) }
    var newName by remember { mutableStateOf("") }
    var pass by remember { mutableStateOf("") }
    var pendingExport by remember { mutableStateOf<ByteArray?>(null) }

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

    Scaffold(containerColor = androidx.compose.ui.graphics.Color.Transparent, topBar = { TopAppBar(title = { Text("Settings") }) }) { pad ->
        Column(Modifier.padding(pad).padding(16.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Card {
                Text("Identity", style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
                Text(st?.identityName?.takeIf { it.isNotBlank() } ?: "Unnamed identity", modifier = Modifier.testTag("identityNameShown"))
                OutlinedTextField(newName, { newName = it }, label = { Text("New name") }, singleLine = true, modifier = Modifier.fillMaxWidth().testTag("newIdentityName"))
                OutlinedButton(onClick = { model.renameIdentity(newName); newName = "" }, enabled = newName.isNotBlank(), modifier = Modifier.testTag("renameIdentity")) { Text("Rename") }
                Text("Your other devices see this name when they join.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Card {
                Text("Network", style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
                Text("This device: ${st?.deviceName.orEmpty()}")
                Text("Listening on ${st?.listen.orEmpty()}", color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Card {
                Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text("Pause recording")
                        Text("Android lets apps read the clipboard only while they are on screen, so Hush sends only when you tap the send button in Clips.",
                            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    Switch(st?.paused == true, { model.setPaused(it) })
                }
            }
            Card {
                Text("Passwords", style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
                OutlinedButton(onClick = { importer.launch(arrayOf("text/csv", "text/comma-separated-values", "*/*")) }) { Text("Import Apple Passwords CSV…") }
                OutlinedButton(onClick = { askExport = true }) { Text("Export passwords (encrypted)…") }
                Text("A backup plus your 24-word recovery phrase restores everything if you lose every device.",
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Card {
                Text("Autofill and keyboard", style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
                Text("Settings → Passwords & accounts → Autofill service → Hush.", color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Card {
                Text("About", style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
                Text("Hush 0.1.0")
                Text("Nothing leaves your devices. No telemetry.", color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
    if (askExport) AlertDialog(
        onDismissRequest = { askExport = false; pass = "" },
        title = { Text("Passphrase for the backup") },
        text = {
            Column {
                OutlinedTextField(pass, { pass = it }, singleLine = true, visualTransformation = androidx.compose.ui.text.input.PasswordVisualTransformation())
                Text("You will need it to import the backup. It cannot be recovered.", style = MaterialTheme.typography.bodySmall)
            }
        },
        confirmButton = {
            TextButton(enabled = pass.length >= 8, onClick = {
                val p = pass; pass = ""; askExport = false
                scope.launch { model.exportEncrypted(p)?.let { pendingExport = it; exporter.launch("hush-backup.hushbak") } }
            }) { Text("Export") }
        },
        dismissButton = { TextButton(onClick = { askExport = false; pass = "" }) { Text("Cancel") } },
    )
}
