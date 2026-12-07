package app.hush

import androidx.compose.ui.res.stringResource

import android.content.Intent
import android.graphics.BitmapFactory
import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.PushPin
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import kotlinx.coroutines.launch
import uniffi.hush_ffi.ClipInfo

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ClipsScreen(model: AppModel, snap: Snapshot) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    Scaffold(containerColor = androidx.compose.ui.graphics.Color.Transparent, topBar = {
        TopAppBar(title = { Text(stringResource(R.string.tab_clips)) }, actions = {
            IconButton(onClick = model::sendClipboard, modifier = Modifier.testTag("sendClipboard")) { Icon(Icons.Default.Send, stringResource(R.string.clip_send)) }
        })
    }) { pad ->
        LazyColumn(Modifier.padding(pad).fillMaxSize().testTag("clipList")) {
            if (snap.clips.isEmpty()) item {
                Text(stringResource(R.string.clips_empty),
                    Modifier.padding(16.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            items(snap.clips, key = { it.id }) { c ->
                ClipRow(c, model, Modifier.clickable {
                    // Text goes to the clipboard; anything else is fetched and shown here, and can then be shared.
                    scope.launch { model.copy(c) }
                }, onPin = { model.pin(c) }, onShare = {
                    scope.launch {
                        model.copy(c)?.let { f ->
                            val uri = FileProvider.getUriForFile(ctx, "app.hush.files", f)
                            val send = Intent(Intent.ACTION_SEND).setType(c.mime).putExtra(Intent.EXTRA_STREAM, uri)
                                .apply { clipData = android.content.ClipData.newRawUri("", uri) }.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                            ctx.startActivity(Intent.createChooser(send, null))
                        }
                    }
                })
                HorizontalDivider()
            }
        }
    }
}

@Composable
private fun ClipRow(c: ClipInfo, model: AppModel, modifier: Modifier, onPin: () -> Unit, onShare: () -> Unit) {
    var image by remember(c.id, c.cached) { mutableStateOf<androidx.compose.ui.graphics.ImageBitmap?>(null) }
    LaunchedEffect(c.id, c.cached) {
        if (c.mime.startsWith("image/")) {
            model.imageBytes(c)?.let { b -> thumbnail(b)?.let { image = it.asImageBitmap() } }
        }
    }
    Row(modifier.fillMaxWidth().alpha(if (c.cached || c.online) 1f else 0.55f).padding(16.dp, 12.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Icon(when { c.mime.startsWith("image/") -> Icons.Default.Image; c.mime.startsWith("text/") -> Icons.Default.TextSnippet; else -> Icons.Default.Description },
            null, tint = MaterialTheme.colorScheme.primary)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(Fmt.clipTitle(c.name, c.snippet, c.mime, c.size.toLong(),
                stringResource(R.string.clip_text_size), stringResource(R.string.clip_image_size), stringResource(R.string.clip_file_size)), maxLines = 2)
            image?.let { Image(it, null, Modifier.heightIn(max = 120.dp).clip(RoundedCornerShape(8.dp)).testTag("clipImage"), contentScale = ContentScale.Fit) }
            Text(buildString {
                append(c.originName.ifEmpty { stringResource(R.string.clip_unknown) }); append(" · "); append(ageText(c.createdMs.toLong()))
                if (c.size > 0u && c.snippet == null && !c.name.isNullOrEmpty()) append(" · ${Fmt.bytes(c.size.toLong())}")
            }, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Column(horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(4.dp)) {
            IconButton(onClick = onPin, Modifier.size(28.dp)) {
                Icon(if (c.pinned) Icons.Default.PushPin else Icons.Outlined.PushPin, if (c.pinned) stringResource(R.string.clip_unpin) else stringResource(R.string.clip_pin), tint = MaterialTheme.colorScheme.primary)
            }
            if (!c.mime.startsWith("text/") && c.cached) IconButton(onClick = onShare, Modifier.size(28.dp).testTag("shareClip")) { Icon(Icons.Default.Share, stringResource(R.string.clip_share)) }
            if (!c.cached) Badge(if (c.online) stringResource(R.string.clip_on_demand) else stringResource(R.string.clip_offline), c.online)
        }
    }
}

/**
 * A small preview of an image clip. The size is read first and the picture decoded at a fraction of it, so a huge
 * image (clips go up to 100 MB) cannot exhaust memory (L27).
 */
internal fun thumbnail(b: ByteArray, target: Int = 256): android.graphics.Bitmap? {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(b, 0, b.size, bounds)
    val (w, h) = bounds.outWidth to bounds.outHeight
    if (w <= 0 || h <= 0 || w.toLong() * h > 400_000_000L) return null
    var sample = 1
    while (w / (sample * 2) >= target && h / (sample * 2) >= target) sample *= 2
    return BitmapFactory.decodeByteArray(b, 0, b.size, BitmapFactory.Options().apply { inSampleSize = sample })
}
