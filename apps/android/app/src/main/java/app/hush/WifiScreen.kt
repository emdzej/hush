package app.hush

import android.app.Activity
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.net.wifi.WifiNetworkSuggestion
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.RGBLuminanceSource
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import kotlinx.coroutines.launch
import uniffi.hush_ffi.QrCode
import uniffi.hush_ffi.WifiInfo

/** Reading a QR code out of a picture, for the Wi-Fi form. */
object QrImage {
    /** The text of the first QR code in the image at [uri], or null when there is none. */
    fun read(context: Context, uri: Uri): String? {
        val bm = decodeSampled(context, uri) ?: return null
        return read(bm)
    }

    fun read(bm: Bitmap): String? {
        val px = IntArray(bm.width * bm.height)
        bm.getPixels(px, 0, bm.width, 0, 0, bm.width, bm.height)
        val bin = BinaryBitmap(HybridBinarizer(RGBLuminanceSource(bm.width, bm.height, px)))
        return try { QRCodeReader().decode(bin, mapOf(DecodeHintType.TRY_HARDER to true)).text } catch (_: Exception) { null }
    }

    /** A photo can be 50 megapixels: read it at a size a QR reader copes with. */
    private fun decodeSampled(context: Context, uri: Uri): Bitmap? {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        context.contentResolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, bounds) }
        var sample = 1
        while (bounds.outWidth / sample > 2400 || bounds.outHeight / sample > 2400) sample *= 2
        return context.contentResolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, BitmapFactory.Options().apply { inSampleSize = sample }) }
    }

    /** The picture of a code as phones expect it: dark on white, with a quiet zone of 4 modules. For tests. */
    fun render(qr: QrCode, scale: Int = 8): Bitmap {
        val n = qr.size.toInt()
        val side = (n + 8) * scale
        val bm = Bitmap.createBitmap(side, side, Bitmap.Config.ARGB_8888)
        bm.eraseColor(android.graphics.Color.WHITE)
        for (i in qr.modules.indices) if (qr.modules[i]) {
            val x0 = (4 + i % n) * scale
            val y0 = (4 + i / n) * scale
            for (y in y0 until y0 + scale) for (x in x0 until x0 + scale) bm.setPixel(x, y, android.graphics.Color.BLACK)
        }
        return bm
    }
}

/** The join QR code: dark on white with a quiet zone of 4 modules, whatever the theme. */
@Composable
fun QrView(qr: QrCode, modifier: Modifier = Modifier) {
    val n = qr.size.toInt()
    Canvas(modifier.size(240.dp)) {
        drawRect(Color.White)
        val cell = size.width / (n + 8)
        for (i in qr.modules.indices) if (qr.modules[i]) {
            drawRect(Color.Black, Offset((4 + i % n) * cell, (4 + i / n) * cell), Size(cell, cell))
        }
    }
}

private val SECURITY = listOf("wpa", "wep", "none")

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun WifiScreen(model: AppModel, id: String?, activity: MainActivity, close: () -> Unit) {
    val context = androidx.compose.ui.platform.LocalContext.current
    val scope = rememberCoroutineScope()
    var ssid by remember { mutableStateOf("") }
    var pw by remember { mutableStateOf("") }
    var security by remember { mutableStateOf("wpa") }
    var hidden by remember { mutableStateOf(false) }
    var notes by remember { mutableStateOf("") }
    var reveal by remember { mutableStateOf(false) }
    var qr by remember { mutableStateOf<QrCode?>(null) }
    var status by remember { mutableStateOf<String?>(null) }
    var confirmDelete by remember { mutableStateOf(false) }
    val summaries by model.snap.collectAsState()
    val info = WifiInfo(ssid.trim(), security, hidden)
    val needName = stringResource(R.string.wifi_needs_name)
    val notCode = stringResource(R.string.wifi_not_code)
    val noQr = stringResource(R.string.wifi_no_qr)
    val added = stringResource(R.string.wifi_added)
    val notAdded = stringResource(R.string.wifi_not_added)
    val fallback = stringResource(R.string.wifi_fallback)

    DisposableEffect(Unit) { activity.setSecure(true); onDispose { activity.setSecure(false) } }
    LaunchedEffect(id) {
        if (id != null) model.detail(id)?.let { d ->
            d.wifi?.let { ssid = it.ssid; security = it.security.lowercase().let { s -> if (s in SECURITY) s else "wpa" }; hidden = it.hidden }
            pw = d.password; notes = d.notes
        }
    }
    // The code is drawn from what is on screen, so editing the form changes it.
    LaunchedEffect(security, ssid, pw, hidden) { if (qr != null) qr = model.wifiQr(info, pw) }

    fun fill(text: String): Boolean {
        val scan = runCatching { uniffi.hush_ffi.wifiParseQr(text) }.getOrNull() ?: return false
        ssid = scan.wifi.ssid; security = scan.wifi.security.lowercase().let { if (it in SECURITY) it else "wpa" }; hidden = scan.wifi.hidden; pw = scan.password
        qr = null; status = null
        return true
    }
    val pickImage = rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri ->
        if (uri != null) status = if (QrImage.read(context, uri)?.let { fill(it) } == true) null else noQr
    }
    val addResult = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { r ->
        status = if (r.resultCode == Activity.RESULT_OK) added else notAdded
    }

    androidx.activity.compose.BackHandler(onBack = close)
    Scaffold(containerColor = Color.Transparent, topBar = {
        TopAppBar(
            title = { Text(if (id == null) stringResource(R.string.wifi_new) else ssid.ifEmpty { stringResource(R.string.wifi_title) }) },
            navigationIcon = { IconButton(onClick = close) { Icon(Icons.Default.ArrowBack, stringResource(R.string.back)) } },
            actions = {
                TextButton(onClick = {
                    val err = model.wifiError(info, pw)
                    if (info.ssid.isEmpty()) status = needName
                    else if (err != null) status = err
                    else scope.launch { if (model.saveWifi(id, info, pw, notes)) close() }
                }, modifier = Modifier.testTag("saveWifi")) { Text(stringResource(R.string.save)) }
            },
        )
    }) { pad ->
        Column(Modifier.padding(pad).padding(16.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            if (id == null) Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                AssistChip(onClick = {
                    val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                    val text = cm.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context)?.toString().orEmpty()
                    status = if (fill(text)) null else notCode
                }, label = { Text(stringResource(R.string.wifi_paste)) }, modifier = Modifier.testTag("pasteWifi"))
                AssistChip(onClick = { pickImage.launch("image/*") }, label = { Text(stringResource(R.string.wifi_from_image)) }, modifier = Modifier.testTag("wifiFromImage"))
            }
            OutlinedTextField(ssid, { ssid = it }, label = { Text(stringResource(R.string.wifi_name)) }, singleLine = true, modifier = Modifier.fillMaxWidth().testTag("fieldSsid"))
            OutlinedTextField(
                pw, { pw = it }, label = { Text(stringResource(R.string.pw_one)) }, singleLine = true, enabled = security != "none",
                visualTransformation = if (reveal || id == null) VisualTransformation.None else PasswordVisualTransformation(),
                textStyle = androidx.compose.ui.text.TextStyle(fontFamily = FontFamily.Monospace),
                modifier = Modifier.fillMaxWidth().testTag("fieldWifiPassword"),
                trailingIcon = {
                    Row {
                        IconButton(onClick = { if (reveal) reveal = false else activity.authenticate { reveal = true } }) {
                            Icon(if (reveal) Icons.Default.VisibilityOff else Icons.Default.Visibility, if (reveal) stringResource(R.string.pw_hide) else stringResource(R.string.pw_reveal))
                        }
                        IconButton(onClick = { activity.authenticate { model.copySecret(pw) } }, Modifier.testTag("copyWifiPassword")) { Icon(Icons.Default.ContentCopy, stringResource(R.string.pw_copy)) }
                    }
                },
            )
            Text(stringResource(R.string.wifi_security), style = MaterialTheme.typography.labelLarge)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for ((value, label, tag) in listOf(Triple("wpa", R.string.wifi_wpa, "secWpa"), Triple("wep", R.string.wifi_wep, "secWep"), Triple("none", R.string.wifi_open, "secNone"))) {
                    FilterChip(security == value, { security = value; if (value == "none") pw = "" }, label = { Text(stringResource(label)) }, modifier = Modifier.testTag(tag))
                }
            }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Switch(hidden, { hidden = it }, modifier = Modifier.testTag("wifiHidden"))
                Text(stringResource(R.string.wifi_hidden))
            }
            OutlinedTextField(notes, { notes = it }, label = { Text(stringResource(R.string.pw_notes)) }, modifier = Modifier.fillMaxWidth())
            status?.let { Text(it, color = MaterialTheme.colorScheme.error, modifier = Modifier.testTag("wifiStatus")) }

            if (id != null) {
                // Joining: the system's own "add network" sheet (API 30+, not for WEP); otherwise the password is copied.
                Button(onClick = {
                    activity.authenticate {
                        if (Build.VERSION.SDK_INT >= 30 && security != "wep") {
                            val b = WifiNetworkSuggestion.Builder().setSsid(info.ssid).setIsHiddenSsid(hidden)
                            if (security == "wpa") b.setWpa2Passphrase(pw)
                            val i = Intent(Settings.ACTION_WIFI_ADD_NETWORKS).putParcelableArrayListExtra(Settings.EXTRA_WIFI_NETWORK_LIST, arrayListOf(b.build()))
                            addResult.launch(i)
                        } else {
                            model.copySecret(pw)
                            status = fallback
                            context.startActivity(Intent(Settings.ACTION_WIFI_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                        }
                    }
                }, modifier = Modifier.fillMaxWidth().testTag("joinWifi")) { Icon(Icons.Default.Wifi, null); Spacer(Modifier.width(8.dp)); Text(stringResource(R.string.join)) }
                // The code shows the password, so it appears only on request.
                if (qr == null) OutlinedButton(onClick = { activity.authenticate { qr = model.wifiQr(info, pw) } }, modifier = Modifier.fillMaxWidth().testTag("showWifiQr")) {
                    Icon(Icons.Default.QrCode2, null); Spacer(Modifier.width(8.dp)); Text(stringResource(R.string.wifi_show_qr))
                }
                qr?.let {
                    Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        QrView(it, Modifier.testTag("wifiQr"))
                        Text(stringResource(R.string.wifi_qr_note), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
                TextButton(onClick = { confirmDelete = true }) { Text(stringResource(R.string.delete), color = MaterialTheme.colorScheme.error) }
            }
        }
    }
    if (confirmDelete) AlertDialog(
        onDismissRequest = { confirmDelete = false },
        confirmButton = { TextButton(onClick = {
            summaries.entries.firstOrNull { it.id == id }?.let { model.delete(it) }; confirmDelete = false; close()
        }) { Text(stringResource(R.string.delete), color = MaterialTheme.colorScheme.error) } },
        dismissButton = { TextButton(onClick = { confirmDelete = false }) { Text(stringResource(R.string.cancel)) } },
        title = { Text(stringResource(R.string.wifi_delete_title)) }, text = { Text(stringResource(R.string.pw_delete_body)) },
    )
}
