package app.hush

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.runtime.getValue

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun OnboardingScreen(model: AppModel, snap: Snapshot) {
    val phrase by model.recoveryPhrase.collectAsState()
    var address by remember { mutableStateOf("") }
    var restoring by remember { mutableStateOf(false) }
    var identityName by remember { mutableStateOf("") }
    var restoreName by remember { mutableStateOf("") }
    var phraseInput by remember { mutableStateOf("") }
    var wroteItDown by remember { mutableStateOf(false) }
    val status = snap.status
    val ctx = androidx.compose.ui.platform.LocalContext.current
    val saver = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.CreateDocument("text/plain")) { uri ->
        val p = model.recoveryPhrase.value
        if (uri != null && p != null) {
            runCatching { ctx.contentResolver.openOutputStream(uri, "wt")?.use { it.write(Fmt.recoveryFile(p).toByteArray()) } }
                .onSuccess { model.message.value = "Saved. Keep that file offline." }
                .onFailure { model.failure.value = "Could not save the file" }
        }
    }

    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(16.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
        val p = phrase
        val code = status?.joiningCode
        if (p != null) {
            Text("Recovery phrase", style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold)
            Text("Write these 24 words down, in order, and keep them somewhere safe. They are the only way back if you lose every device. They are shown once.",
                color = MaterialTheme.colorScheme.onSurfaceVariant)
            Card {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalArrangement = Arrangement.spacedBy(6.dp), modifier = Modifier.testTag("phrase")) {
                    Fmt.numberedWords(p).forEach { (n, w) -> Text("$n. $w", fontFamily = FontFamily.Monospace) }
                }
            }
            OutlinedButton(onClick = { saver.launch("Hush recovery phrase.txt") }, modifier = Modifier.testTag("savePhrase")) { Text("Save to file…") }
            Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                Checkbox(wroteItDown, { wroteItDown = it }); Text("I wrote it down")
            }
            Button(onClick = { model.recoveryPhrase.value = null }, enabled = wroteItDown) { Text("Continue") }
        } else if (code != null) {
            Text("Waiting for approval", style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold)
            Text("On one of your other devices, open Hush and approve this device. Check that it shows exactly this code.",
                color = MaterialTheme.colorScheme.onSurfaceVariant)
            Card { Text(code, fontSize = 40.sp, fontFamily = FontFamily.Monospace, fontWeight = FontWeight.Bold,
                color = MaterialTheme.colorScheme.primary, modifier = Modifier.testTag("joinCode")) }
        } else {
            Text("Copy here. Paste there. Tell no one.", style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold)
            Text("Your clipboard and passwords, shared between your own devices. No server, no account.", color = MaterialTheme.colorScheme.onSurfaceVariant)
            Card {
                Text("This is my first device", style = MaterialTheme.typography.titleMedium)
                Text("Create a new identity. You will get a 24-word recovery phrase.", color = MaterialTheme.colorScheme.onSurfaceVariant)
                Spacer(Modifier.height(8.dp))
                OutlinedTextField(identityName, { identityName = it }, label = { Text("Identity name") }, singleLine = true, modifier = Modifier.fillMaxWidth().testTag("identityName"))
                Text("Your other devices see this name when they join.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Spacer(Modifier.height(8.dp))
                Button(onClick = { model.createIdentity(identityName) }, enabled = identityName.isNotBlank(), modifier = Modifier.testTag("createIdentity")) { Text("Create identity") }
            }
            Card {
                Text("Join my other devices", style = MaterialTheme.typography.titleMedium)
                val found = snap.discovered.filter { it.net.isNotEmpty() }
                if (found.isEmpty()) Text("Looking on your network…", color = MaterialTheme.colorScheme.onSurfaceVariant)
                found.forEach { d ->
                    OutlinedButton(onClick = { model.join(d.addrs) }, modifier = Modifier.fillMaxWidth()) {
                        Column(Modifier.fillMaxWidth()) {
                            Text(d.identityName.ifBlank { "Unnamed identity" }, fontWeight = FontWeight.Bold)
                            Text("via ${d.name}", style = MaterialTheme.typography.bodySmall)
                        }
                    }
                }
                HorizontalDivider(Modifier.padding(vertical = 8.dp))
                Text("Or enter an address", color = MaterialTheme.colorScheme.onSurfaceVariant)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                    OutlinedTextField(address, { address = it }, placeholder = { Text("100.64.0.7:4433") }, singleLine = true,
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri), modifier = Modifier.weight(1f).testTag("address"))
                    Button(onClick = { model.join(listOf(address.trim())) }, enabled = address.isNotBlank(), modifier = Modifier.testTag("join")) { Text("Join") }
                }
            }
            TextButton(onClick = { restoring = !restoring }) { Text(if (restoring) "Cancel" else "I lost all my devices") }
            if (restoring) Card {
                Text("Enter your 24-word recovery phrase")
                OutlinedTextField(phraseInput, { phraseInput = it }, modifier = Modifier.fillMaxWidth().height(110.dp))
                OutlinedTextField(restoreName, { restoreName = it }, label = { Text("Identity name (optional)") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                Spacer(Modifier.height(8.dp))
                Button(onClick = { model.restore(phraseInput, restoreName); phraseInput = "" }, enabled = phraseInput.trim().split(Regex("\\s+")).size >= 24) { Text("Restore identity") }
                Text("Then import an encrypted backup from Settings to bring your passwords back.", style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}
