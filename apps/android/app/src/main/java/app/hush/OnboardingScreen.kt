package app.hush

import androidx.compose.ui.res.stringResource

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
    val fileName = stringResource(R.string.ob_file_name)
    val fileTitle = stringResource(R.string.ob_file_title)
    val fileNote = stringResource(R.string.ob_file_note)
    val savedMsg = stringResource(R.string.ob_saved)
    val saveFailedMsg = stringResource(R.string.ob_save_failed)
    val saver = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.CreateDocument("text/plain")) { uri ->
        val p = model.recoveryPhrase.value
        if (uri != null && p != null) {
            runCatching { ctx.contentResolver.openOutputStream(uri, "wt")?.use { it.write(Fmt.recoveryFile(p, fileTitle, fileNote).toByteArray()) } }
                .onSuccess { model.message.value = savedMsg }
                .onFailure { model.failure.value = saveFailedMsg }
        }
    }

    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(16.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
        val p = phrase
        val code = status?.joiningCode
        if (p != null) {
            Text(stringResource(R.string.ob_phrase), style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold)
            Text(stringResource(R.string.ob_phrase_note),
                color = MaterialTheme.colorScheme.onSurfaceVariant)
            Card {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalArrangement = Arrangement.spacedBy(6.dp), modifier = Modifier.testTag("phrase")) {
                    Fmt.numberedWords(p).forEach { (n, w) -> Text("$n. $w", fontFamily = FontFamily.Monospace) }
                }
            }
            OutlinedButton(onClick = { saver.launch(fileName) }, modifier = Modifier.testTag("savePhrase")) { Text(stringResource(R.string.ob_save_file)) }
            Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                Checkbox(wroteItDown, { wroteItDown = it }); Text(stringResource(R.string.ob_wrote))
            }
            Button(onClick = { model.recoveryPhrase.value = null }, enabled = wroteItDown) { Text(stringResource(R.string.continue_)) }
        } else if (code != null) {
            Text(stringResource(R.string.ob_waiting), style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold)
            Text(stringResource(R.string.ob_waiting_note),
                color = MaterialTheme.colorScheme.onSurfaceVariant)
            Card { Text(code, fontSize = 40.sp, fontFamily = FontFamily.Monospace, fontWeight = FontWeight.Bold,
                color = MaterialTheme.colorScheme.primary, modifier = Modifier.testTag("joinCode")) }
            // The same check from this side: a device posing as yours shows a different code, or none at all.
            if (status?.joinConfirmed == true) {
                Text(stringResource(R.string.ob_join_confirmed), color = MaterialTheme.colorScheme.onSurfaceVariant)
            } else {
                Text(stringResource(R.string.ob_join_ask), style = MaterialTheme.typography.titleMedium)
                if (status?.joinGranted == true) Text(stringResource(R.string.ob_join_granted), color = MaterialTheme.colorScheme.onSurfaceVariant)
                Button(onClick = { model.joinConfirm(true) }, modifier = Modifier.testTag("joinSame")) { Text(stringResource(R.string.ob_join_same)) }
                OutlinedButton(onClick = { model.joinConfirm(false) }, modifier = Modifier.testTag("joinDifferent")) { Text(stringResource(R.string.ob_join_different)) }
            }
        } else {
            Text(stringResource(R.string.ob_tagline), style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold)
            Text(stringResource(R.string.ob_intro), color = MaterialTheme.colorScheme.onSurfaceVariant)
            Card {
                Text(stringResource(R.string.ob_first), style = MaterialTheme.typography.titleMedium)
                Text(stringResource(R.string.ob_create_note), color = MaterialTheme.colorScheme.onSurfaceVariant)
                Spacer(Modifier.height(8.dp))
                OutlinedTextField(identityName, { identityName = it }, label = { Text(stringResource(R.string.ob_identity_name)) }, singleLine = true, modifier = Modifier.fillMaxWidth().testTag("identityName"))
                Text(stringResource(R.string.set_name_note), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Spacer(Modifier.height(8.dp))
                Button(onClick = { model.createIdentity(identityName) }, enabled = identityName.isNotBlank(), modifier = Modifier.testTag("createIdentity")) { Text(stringResource(R.string.ob_create)) }
            }
            Card {
                Text(stringResource(R.string.ob_join_title), style = MaterialTheme.typography.titleMedium)
                val found = snap.discovered.filter { it.net.isNotEmpty() }
                if (found.isEmpty()) Text(stringResource(R.string.ob_looking), color = MaterialTheme.colorScheme.onSurfaceVariant)
                found.forEach { d ->
                    OutlinedButton(onClick = { model.join(d.addrs) }, modifier = Modifier.fillMaxWidth()) {
                        Column(Modifier.fillMaxWidth()) {
                            Text(d.identityName.ifBlank { stringResource(R.string.set_unnamed) }, fontWeight = FontWeight.Bold)
                            Text(stringResource(R.string.ob_via, d.name), style = MaterialTheme.typography.bodySmall)
                        }
                    }
                }
                HorizontalDivider(Modifier.padding(vertical = 8.dp))
                Text(stringResource(R.string.ob_or_address), color = MaterialTheme.colorScheme.onSurfaceVariant)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                    OutlinedTextField(address, { address = it }, placeholder = { Text("100.64.0.7:4433") }, singleLine = true,
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri), modifier = Modifier.weight(1f).testTag("address"))
                    Button(onClick = { model.join(listOf(address.trim())) }, enabled = address.isNotBlank(), modifier = Modifier.testTag("join")) { Text(stringResource(R.string.join)) }
                }
            }
            TextButton(onClick = { restoring = !restoring }) { Text(if (restoring) stringResource(R.string.cancel) else stringResource(R.string.ob_lost)) }
            if (restoring) Card {
                Text(stringResource(R.string.ob_enter_phrase))
                // A password-type keyboard: no suggestions, and nothing learned or synced from the words (L21). The
                // words stay visible, so they can be checked.
                OutlinedTextField(phraseInput, { phraseInput = it }, modifier = Modifier.fillMaxWidth().height(110.dp),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, autoCorrectEnabled = false))
                OutlinedTextField(restoreName, { restoreName = it }, label = { Text(stringResource(R.string.ob_name_optional)) }, singleLine = true, modifier = Modifier.fillMaxWidth())
                Spacer(Modifier.height(8.dp))
                Button(onClick = { model.restore(phraseInput, restoreName); phraseInput = "" }, enabled = phraseInput.trim().split(Regex("\\s+")).size >= 24) { Text(stringResource(R.string.ob_restore)) }
                Text(stringResource(R.string.ob_restore_note), style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}
