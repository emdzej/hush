package app.hush

import androidx.compose.ui.res.stringResource

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import uniffi.hush_ffi.EntryDetail
import uniffi.hush_ffi.EntrySummary

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PasswordsScreen(model: AppModel, snap: Snapshot, activity: MainActivity) {
    var openId by remember { mutableStateOf<String?>(null) }
    var editing by remember { mutableStateOf(false) }
    var query by remember { mutableStateOf("") }

    if (openId != null || editing) {
        DetailScreen(model, openId, activity) { openId = null; editing = false }
        return
    }
    Scaffold(containerColor = androidx.compose.ui.graphics.Color.Transparent, 
        topBar = { TopAppBar(title = { Text(stringResource(R.string.pw_title)) }) },
        floatingActionButton = { FloatingActionButton(onClick = { editing = true }, Modifier.testTag("addPassword")) { Icon(Icons.Default.Add, stringResource(R.string.pw_add)) } },
    ) { pad ->
        Column(Modifier.padding(pad)) {
            OutlinedTextField(query, { query = it }, placeholder = { Text(stringResource(R.string.search)) }, singleLine = true, leadingIcon = { Icon(Icons.Default.Search, null) },
                modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp))
            val shown = snap.entries.filter { query.isBlank() || "${it.title} ${it.url} ${it.username}".contains(query, ignoreCase = true) }
            LazyColumn(Modifier.testTag("entryList")) {
                if (snap.entries.isEmpty()) item {
                    Text("No passwords yet. Add one, or import an Apple Passwords export from Settings.", Modifier.padding(16.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                items(shown, key = { it.id }) { e ->
                    ListItem(
                        headlineContent = { Text(e.title.ifEmpty { Fmt.host(e.url) }) },
                        supportingContent = { Text(e.username, color = MaterialTheme.colorScheme.onSurfaceVariant) },
                        modifier = Modifier.clickable { openId = e.id },
                    )
                    HorizontalDivider()
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun DetailScreen(model: AppModel, id: String?, activity: MainActivity, close: () -> Unit) {
    var d by remember { mutableStateOf<EntryDetail?>(null) }
    var title by remember { mutableStateOf("") }
    var url by remember { mutableStateOf("") }
    var user by remember { mutableStateOf("") }
    var pw by remember { mutableStateOf("") }
    var notes by remember { mutableStateOf("") }
    var reveal by remember { mutableStateOf(false) }
    var confirmDelete by remember { mutableStateOf(false) }
    val summaries by model.snap.collectAsState()

    // Keep this screen out of screenshots and the recents thumbnail while it holds a password.
    DisposableEffect(Unit) { activity.setSecure(true); onDispose { activity.setSecure(false) } }
    LaunchedEffect(id) {
        if (id != null) model.detail(id)?.let { d = it; title = it.title; url = it.url; user = it.username; pw = it.password; notes = it.notes }
    }
    androidx.activity.compose.BackHandler(onBack = close)
    Scaffold(containerColor = androidx.compose.ui.graphics.Color.Transparent, topBar = {
        TopAppBar(
            title = { Text(if (id == null) stringResource(R.string.pw_new) else title.ifEmpty { stringResource(R.string.pw_one) }) },
            navigationIcon = { IconButton(onClick = close) { Icon(Icons.Default.ArrowBack, stringResource(R.string.back)) } },
            actions = {
                TextButton(onClick = { model.save(id, title, url, user, pw, notes); close() }, enabled = pw.isNotEmpty() && (title.isNotEmpty() || url.isNotEmpty()), modifier = Modifier.testTag("savePassword")) { Text(stringResource(R.string.save)) }
            },
        )
    }) { pad ->
        Column(Modifier.padding(pad).padding(16.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            OutlinedTextField(title, { title = it }, label = { Text(stringResource(R.string.pw_name)) }, singleLine = true, modifier = Modifier.fillMaxWidth().testTag("fieldTitle"))
            OutlinedTextField(url, { url = it }, label = { Text(stringResource(R.string.pw_site)) }, singleLine = true, modifier = Modifier.fillMaxWidth().testTag("fieldUrl"))
            OutlinedTextField(user, { user = it }, label = { Text(stringResource(R.string.pw_user)) }, singleLine = true, modifier = Modifier.fillMaxWidth().testTag("fieldUser"))
            OutlinedTextField(
                pw, { pw = it }, label = { Text(stringResource(R.string.pw_one)) }, singleLine = true,
                visualTransformation = if (reveal || id == null) VisualTransformation.None else PasswordVisualTransformation(),
                textStyle = androidx.compose.ui.text.TextStyle(fontFamily = FontFamily.Monospace),
                modifier = Modifier.fillMaxWidth().testTag("fieldPassword"),
                trailingIcon = {
                    Row {
                        IconButton(onClick = { if (reveal) reveal = false else activity.authenticate { reveal = true } }) {
                            Icon(if (reveal) Icons.Default.VisibilityOff else Icons.Default.Visibility, if (reveal) stringResource(R.string.pw_hide) else stringResource(R.string.pw_reveal))
                        }
                        IconButton(onClick = { activity.authenticate { model.copySecret(pw) } }, Modifier.testTag("copyPassword")) { Icon(Icons.Default.ContentCopy, stringResource(R.string.pw_copy)) }
                    }
                },
            )
            OutlinedTextField(notes, { notes = it }, label = { Text(stringResource(R.string.pw_notes)) }, modifier = Modifier.fillMaxWidth())
            Text(stringResource(R.string.pw_note_sensitive),
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            if (id != null) TextButton(onClick = { confirmDelete = true }) { Text(stringResource(R.string.delete), color = MaterialTheme.colorScheme.error) }
        }
    }
    if (confirmDelete) AlertDialog(
        onDismissRequest = { confirmDelete = false },
        confirmButton = { TextButton(onClick = {
            summaries.entries.firstOrNull { it.id == id }?.let { model.delete(it) }; confirmDelete = false; close()
        }) { Text(stringResource(R.string.delete), color = MaterialTheme.colorScheme.error) } },
        dismissButton = { TextButton(onClick = { confirmDelete = false }) { Text(stringResource(R.string.cancel)) } },
        title = { Text(stringResource(R.string.pw_delete_title)) }, text = { Text(stringResource(R.string.pw_delete_body)) },
    )
}
