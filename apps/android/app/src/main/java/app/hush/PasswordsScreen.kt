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
import kotlinx.coroutines.launch

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PasswordsScreen(model: AppModel, snap: Snapshot, activity: MainActivity) {
    var openId by remember { mutableStateOf<String?>(null) }
    var editing by remember { mutableStateOf(false) }
    var wifiOpenId by remember { mutableStateOf<String?>(null) }
    var addingWifi by remember { mutableStateOf(false) }
    var query by remember { mutableStateOf("") }

    if (wifiOpenId != null || addingWifi) {
        WifiScreen(model, wifiOpenId, activity) { wifiOpenId = null; addingWifi = false }
        return
    }
    if (openId != null || editing) {
        DetailScreen(model, openId, activity) { openId = null; editing = false }
        return
    }
    Scaffold(containerColor = androidx.compose.ui.graphics.Color.Transparent, 
        topBar = { TopAppBar(title = { Text(stringResource(R.string.pw_title)) }) },
        floatingActionButton = {
            Column(horizontalAlignment = androidx.compose.ui.Alignment.End, verticalArrangement = Arrangement.spacedBy(12.dp)) {
                SmallFloatingActionButton(onClick = { addingWifi = true }, Modifier.testTag("addWifi")) { Icon(Icons.Default.Wifi, stringResource(R.string.wifi_add)) }
                FloatingActionButton(onClick = { editing = true }, Modifier.testTag("addPassword")) { Icon(Icons.Default.Add, stringResource(R.string.pw_add)) }
            }
        },
    ) { pad ->
        Column(Modifier.padding(pad)) {
            OutlinedTextField(query, { query = it }, placeholder = { Text(stringResource(R.string.search)) }, singleLine = true, leadingIcon = { Icon(Icons.Default.Search, null) },
                modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp))
            val shown = snap.entries.filter { query.isBlank() || "${it.title} ${it.url} ${it.username}".contains(query, ignoreCase = true) }
            LazyColumn(Modifier.testTag("entryList")) {
                if (snap.entries.isEmpty()) item {
                    Text(stringResource(R.string.pw_empty), Modifier.padding(16.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                items(shown, key = { it.id }) { e ->
                    ListItem(
                        headlineContent = { Text(e.title.ifEmpty { Fmt.host(e.url) }) },
                        supportingContent = { Text(if (e.wifi) stringResource(R.string.wifi_title) else e.username.ifEmpty { e.fields.firstOrNull() ?: "" }, color = MaterialTheme.colorScheme.onSurfaceVariant) },
                        trailingContent = when {
                            e.wifi -> ({ Icon(Icons.Default.Wifi, stringResource(R.string.wifi_title), Modifier.testTag("isWifi")) })
                            e.hasOtp -> ({ Icon(Icons.Default.Schedule, stringResource(R.string.otp_has), Modifier.testTag("hasOtp")) })
                            else -> null
                        },
                        modifier = Modifier.clickable { if (e.wifi) wifiOpenId = e.id else openId = e.id },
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
    var otp by remember { mutableStateOf("") }
    val fields = remember { mutableStateListOf<EditField>() }
    var kind by remember { mutableStateOf(Kind.LOGIN) }
    var otpCode by remember { mutableStateOf<uniffi.hush_ffi.OtpCode?>(null) }
    val scope = rememberCoroutineScope()
    var reveal by remember { mutableStateOf(false) }
    var confirmDelete by remember { mutableStateOf(false) }
    val summaries by model.snap.collectAsState()

    // Keep this screen out of screenshots and the recents thumbnail while it holds a password.
    DisposableEffect(Unit) { activity.setSecure(true); onDispose { activity.setSecure(false) } }
    LaunchedEffect(id) {
        if (id != null) model.detail(id)?.let {
            d = it; title = it.title; url = it.url; user = it.username; pw = it.password; notes = it.notes; otp = it.otp
            fields.clear(); fields.addAll(it.fields.map { f -> EditField(f.label, f.value, f.secret) })
            // A key or other credential with only fields: no username, password or code rows.
            kind = if (it.username.isEmpty() && it.password.isEmpty() && it.otp.isEmpty() && it.fields.isNotEmpty()) Kind.OTHER else Kind.LOGIN
        }
    }
    // The live code of a saved login: refetched every second (it also rolls over by itself).
    LaunchedEffect(id, d?.otp) {
        if (id != null && !d?.otp.isNullOrEmpty()) while (true) { otpCode = model.code(id); kotlinx.coroutines.delay(1000) }
    }
    androidx.activity.compose.BackHandler(onBack = close)
    Scaffold(containerColor = androidx.compose.ui.graphics.Color.Transparent, topBar = {
        TopAppBar(
            title = { Text(if (id == null) stringResource(R.string.pw_new) else title.ifEmpty { stringResource(R.string.pw_one) }) },
            navigationIcon = { IconButton(onClick = close) { Icon(Icons.Default.ArrowBack, stringResource(R.string.back)) } },
            actions = {
                val filled = fields.filter { !it.blank }
                TextButton(
                    onClick = { scope.launch { if (model.save(id, title, url, user, pw, notes, otp, filled.map { it.info })) close() } },
                    enabled = (pw.isNotEmpty() || filled.any { it.value.isNotEmpty() }) && (title.isNotEmpty() || url.isNotEmpty()) && fieldProblem(filled) == null,
                    modifier = Modifier.testTag("savePassword"),
                ) { Text(stringResource(R.string.save)) }
            },
        )
    }) { pad ->
        Column(Modifier.padding(pad).padding(16.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            if (id == null) {
                val keyId = stringResource(R.string.field_access_key); val secretKey = stringResource(R.string.field_secret_key)
                SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().testTag("entryKind")) {
                    Kind.entries.forEachIndexed { i, k ->
                        SegmentedButton(selected = kind == k, shape = SegmentedButtonDefaults.itemShape(i, Kind.entries.size), onClick = {
                            kind = k
                            // Swap the suggested fields only while nothing has been typed into them.
                            if (fields.all { it.value.isEmpty() }) {
                                fields.clear()
                                when (k) {
                                    Kind.APIKEY -> fields.addAll(listOf(EditField(keyId, "", false), EditField(secretKey, "", true)))
                                    Kind.OTHER -> fields.add(EditField())
                                    Kind.LOGIN -> {}
                                }
                            }
                            if (k != Kind.LOGIN) { user = ""; pw = ""; otp = "" }
                        }) { Text(stringResource(k.label)) }
                    }
                }
            }
            OutlinedTextField(title, { title = it }, label = { Text(stringResource(R.string.pw_name)) }, singleLine = true, modifier = Modifier.fillMaxWidth().testTag("fieldTitle"))
            OutlinedTextField(url, { url = it }, label = { Text(stringResource(R.string.pw_site)) }, singleLine = true, modifier = Modifier.fillMaxWidth().testTag("fieldUrl"))
            if (kind == Kind.LOGIN) {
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
            otpCode?.let { c ->
                Card {
                    Text(stringResource(R.string.otp_title), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
                    Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        Text(Fmt.groupCode(c.code), style = MaterialTheme.typography.headlineMedium, fontFamily = FontFamily.Monospace, modifier = Modifier.weight(1f).testTag("otpCode"))
                        androidx.compose.material3.CircularProgressIndicator(progress = { c.remaining.toFloat() / c.period.toFloat() }, modifier = Modifier.size(28.dp), strokeWidth = 3.dp)
                        IconButton(onClick = { activity.authenticate { model.copySecret(c.code) } }, Modifier.testTag("copyOtp")) { Icon(Icons.Default.ContentCopy, stringResource(R.string.otp_copy)) }
                    }
                    Text(androidx.compose.ui.res.pluralStringResource(R.plurals.otp_left, c.remaining.toInt(), c.remaining.toInt()), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            OutlinedTextField(
                otp, { otp = it }, label = { Text(stringResource(R.string.otp_title)) }, placeholder = { Text(stringResource(R.string.otp_placeholder)) }, singleLine = true,
                visualTransformation = if (reveal || id == null || otp.isEmpty()) VisualTransformation.None else PasswordVisualTransformation(),
                modifier = Modifier.fillMaxWidth().testTag("fieldOtp"),
                trailingIcon = if (otp.isNotEmpty()) ({ IconButton(onClick = { otp = ""; otpCode = null }, Modifier.testTag("removeOtp")) { Icon(Icons.Default.Close, stringResource(R.string.otp_remove)) } }) else null,
            )
            Text(stringResource(R.string.otp_note), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            fields.forEachIndexed { i, f -> FieldEditor(f, i, isNew = id == null, activity = activity, model = model,
                change = { fields[i] = it }, remove = { fields.removeAt(i) }) }
            TextButton(onClick = { fields.add(EditField()) }, Modifier.testTag("addField")) {
                Icon(Icons.Default.Add, null); Spacer(Modifier.width(6.dp)); Text(stringResource(R.string.field_add))
            }
            val problem = fieldProblem(fields.filter { !it.blank })
            if (problem != null) Text(stringResource(problem), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error, modifier = Modifier.testTag("fieldProblem"))
            else if (fields.isNotEmpty()) Text(stringResource(R.string.field_note), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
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

/** What a new entry starts as: a login, an API key (two fields ready to fill), or anything else. */
enum class Kind(val label: Int) { LOGIN(R.string.kind_login), APIKEY(R.string.kind_apikey), OTHER(R.string.kind_other) }

/** A field being edited. Holds a secret: never log it. */
data class EditField(val label: String = "", val value: String = "", val secret: Boolean = true) {
    val blank get() = label.isBlank() && value.isEmpty()
    val info get() = uniffi.hush_ffi.FieldInfo(label, value, secret)
    override fun toString() = "EditField($label)"
}

/** A field with a value but no label, or two with the same label: the engine refuses both. */
fun fieldProblem(filled: List<EditField>): Int? {
    if (filled.any { it.label.isBlank() }) return R.string.field_need_label
    val labels = filled.map { it.label.trim().lowercase() }
    return if (labels.toSet().size != labels.size) R.string.field_dup else null
}

/** One extra field: its label, its value (masked when secret until revealed with the screen lock), and buttons to
 *  lock it, reveal, copy (a secret one after the screen lock, like a password) and remove it. */
@Composable
private fun FieldEditor(f: EditField, i: Int, isNew: Boolean, activity: MainActivity, model: AppModel, change: (EditField) -> Unit, remove: () -> Unit) {
    var reveal by remember { mutableStateOf(false) }
    OutlinedCard(Modifier.fillMaxWidth().testTag("field$i")) {
        Column(Modifier.padding(horizontal = 12.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                OutlinedTextField(f.label, { change(f.copy(label = it)) }, label = { Text(stringResource(R.string.field_label)) }, singleLine = true,
                    modifier = Modifier.weight(1f).testTag("fieldLabel$i"))
                IconToggleButton(checked = f.secret, onCheckedChange = { change(f.copy(secret = it)) }, Modifier.testTag("fieldSecret$i")) {
                    Icon(if (f.secret) Icons.Default.Lock else Icons.Default.LockOpen, stringResource(R.string.field_secret))
                }
                IconButton(onClick = remove, Modifier.testTag("fieldRemove$i")) { Icon(Icons.Default.Close, stringResource(R.string.field_remove)) }
            }
            OutlinedTextField(
                f.value, { change(f.copy(value = it)) }, label = { Text(stringResource(R.string.field_value)) }, singleLine = true,
                visualTransformation = if (f.secret && !reveal && !isNew) PasswordVisualTransformation() else VisualTransformation.None,
                textStyle = androidx.compose.ui.text.TextStyle(fontFamily = if (f.secret) FontFamily.Monospace else FontFamily.Default),
                modifier = Modifier.fillMaxWidth().testTag("fieldValue$i"),
                trailingIcon = {
                    Row {
                        if (f.secret && !isNew) IconButton(onClick = { if (reveal) reveal = false else activity.authenticate { reveal = true } }) {
                            Icon(if (reveal) Icons.Default.VisibilityOff else Icons.Default.Visibility, stringResource(if (reveal) R.string.field_hide else R.string.field_show))
                        }
                        IconButton(onClick = { if (f.secret) activity.authenticate { model.copySecret(f.value) } else model.copySecret(f.value) }, Modifier.testTag("fieldCopy$i")) {
                            Icon(Icons.Default.ContentCopy, stringResource(R.string.field_copy, f.label))
                        }
                    }
                },
            )
        }
    }
}
