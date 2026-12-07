package app.hush

import androidx.compose.ui.res.stringResource

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import uniffi.hush_ffi.DeviceInfo

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DevicesScreen(model: AppModel, snap: Snapshot, activity: MainActivity) {
    var removing by remember { mutableStateOf<DeviceInfo?>(null) }
    var words by remember { mutableStateOf("") }
    // Two devices removed each other: only a removal the recovery words sign settles it (H1).
    val conflict = snap.status?.removalConflict == true
    Scaffold(containerColor = androidx.compose.ui.graphics.Color.Transparent, topBar = { TopAppBar(title = { Text(stringResource(R.string.tab_devices)) }) }) { pad ->
        LazyColumn(Modifier.padding(pad).fillMaxSize().testTag("deviceList"), contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            if (conflict) item { Text(stringResource(R.string.dev_conflict), color = MaterialTheme.colorScheme.error, modifier = Modifier.testTag("removalConflict")) }
            if (snap.pending.isNotEmpty()) item { Text(stringResource(R.string.dev_waiting), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary) }
            items(snap.pending, key = { it.code }) { p ->
                Card {
                    Text(p.name, style = MaterialTheme.typography.titleMedium)
                    Text(p.code, fontSize = 30.sp, fontFamily = FontFamily.Monospace, fontWeight = FontWeight.Bold, color = MaterialTheme.colorScheme.primary, modifier = Modifier.testTag("pendingCode"))
                    Text(stringResource(R.string.dev_approve_only), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(top = 8.dp)) {
                        Button(onClick = { activity.authenticate(R.string.confirm_approve) { model.approve(p) } }, Modifier.testTag("approve")) { Text(stringResource(R.string.approve)) }
                        OutlinedButton(onClick = { model.deny(p) }) { Text(stringResource(R.string.deny), color = MaterialTheme.colorScheme.error) }
                    }
                }
            }
            item { Text(stringResource(R.string.dev_yours), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary) }
            items(snap.devices, key = { it.key }) { d ->
                Card {
                    Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text(d.name, style = MaterialTheme.typography.titleMedium)
                            Text(if (d.isThis) stringResource(R.string.dev_this) else if (d.connected) stringResource(R.string.dev_connected) else stringResource(R.string.dev_offline), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            Text(d.key.take(8), fontFamily = FontFamily.Monospace, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                        if (!d.isThis) TextButton(onClick = { removing = d }) { Text(stringResource(R.string.remove), color = MaterialTheme.colorScheme.error) }
                    }
                }
            }
            item {
                Text(stringResource(R.string.dev_net_note),
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
    removing?.let { d ->
        AlertDialog(
            onDismissRequest = { removing = null },
            confirmButton = {
                TextButton(enabled = !conflict || words.trim().split(Regex("\\s+")).size == 24, onClick = {
                    val w = words.trim().split(Regex("\\s+")).joinToString(" "); words = ""; removing = null
                    activity.authenticate(R.string.confirm_remove) { if (conflict) model.removeWithPhrase(d, w) else model.remove(d) }
                }) { Text(stringResource(R.string.remove), color = MaterialTheme.colorScheme.error) }
            },
            dismissButton = { TextButton(onClick = { removing = null; words = "" }) { Text(stringResource(R.string.cancel)) } },
            title = { Text(stringResource(R.string.dev_remove_title, d.name)) },
            text = {
                Column {
                    Text(stringResource(if (conflict) R.string.dev_conflict_remove else R.string.dev_remove_body))
                    if (conflict) OutlinedTextField(words, { words = it }, label = { Text(stringResource(R.string.words_label)) },
                        keyboardOptions = androidx.compose.foundation.text.KeyboardOptions(keyboardType = androidx.compose.ui.text.input.KeyboardType.Password, autoCorrectEnabled = false))
                }
            },
        )
    }
}
