package app.hush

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
fun DevicesScreen(model: AppModel, snap: Snapshot) {
    var removing by remember { mutableStateOf<DeviceInfo?>(null) }
    Scaffold(containerColor = androidx.compose.ui.graphics.Color.Transparent, topBar = { TopAppBar(title = { Text("Devices") }) }) { pad ->
        LazyColumn(Modifier.padding(pad).fillMaxSize().testTag("deviceList"), contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            if (snap.pending.isNotEmpty()) item { Text("Waiting for your approval", style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary) }
            items(snap.pending, key = { it.code }) { p ->
                Card {
                    Text(p.name, style = MaterialTheme.typography.titleMedium)
                    Text(p.code, fontSize = 30.sp, fontFamily = FontFamily.Monospace, fontWeight = FontWeight.Bold, color = MaterialTheme.colorScheme.primary, modifier = Modifier.testTag("pendingCode"))
                    Text("Approve only if this exact code is shown on that device.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(top = 8.dp)) {
                        Button(onClick = { model.approve(p) }, Modifier.testTag("approve")) { Text("Approve") }
                        OutlinedButton(onClick = { model.deny(p) }) { Text("Deny", color = MaterialTheme.colorScheme.error) }
                    }
                }
            }
            item { Text("Your devices", style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary) }
            items(snap.devices, key = { it.key }) { d ->
                Card {
                    Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text(d.name, style = MaterialTheme.typography.titleMedium)
                            Text(if (d.isThis) "This device" else if (d.connected) "Connected" else "Offline", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            Text(d.key.take(8), fontFamily = FontFamily.Monospace, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                        if (!d.isThis) TextButton(onClick = { removing = d }) { Text("Remove", color = MaterialTheme.colorScheme.error) }
                    }
                }
            }
            item {
                Text("Other devices on this network find this one automatically. Over a VPN, give them this port and your VPN address.",
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
    removing?.let { d ->
        AlertDialog(
            onDismissRequest = { removing = null },
            confirmButton = { TextButton(onClick = { model.remove(d); removing = null }) { Text("Remove", color = MaterialTheme.colorScheme.error) } },
            dismissButton = { TextButton(onClick = { removing = null }) { Text("Cancel") } },
            title = { Text("Remove ${d.name}?") },
            text = { Text("It keeps what it already had, but cannot sync new data. New passwords will use a new key.") },
        )
    }
}
