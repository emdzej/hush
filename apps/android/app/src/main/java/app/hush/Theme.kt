package app.hush

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.border
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp

/** Palette from the icon and site: navy, indigo, cream and one amber accent. Light and dark. */
object Brand {
    val navy = Color(0xFF070B1F)
    val navySoft = Color(0xFF0D1330)
    val deepIndigo = Color(0xFF2B2F6B)
    val cream = Color(0xFFFAF7F2)
    val amber = Color(0xFFF6A935)
    val lightAccent = Color(0xFF3A3FA0)
    val lightSecondary = Color(0xFF4A4F8A)
    val darkSecondary = Color(0xFFB8BDE6)
}

private val Light = lightColorScheme(
    primary = Brand.lightAccent, onPrimary = Color.White,
    background = Brand.cream, onBackground = Brand.navy,
    surface = Color.White, onSurface = Brand.navy,
    surfaceVariant = Color(0xFFEFEAF7), onSurfaceVariant = Brand.lightSecondary,
    error = Color(0xFFB3261E),
)
private val Dark = darkColorScheme(
    primary = Brand.amber, onPrimary = Brand.navy,
    background = Brand.navy, onBackground = Color(0xFFF1ECE3),
    surface = Brand.navySoft, onSurface = Color(0xFFF1ECE3),
    surfaceVariant = Color(0xFF161D45), onSurfaceVariant = Brand.darkSecondary,
    error = Color(0xFFFFB4AB),
)

@Composable
fun HushTheme(content: @Composable () -> Unit) =
    MaterialTheme(colorScheme = if (isSystemInDarkTheme()) Dark else Light, content = content)

@Composable
fun Card(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    Column(
        modifier.fillMaxWidth()
            .border(1.dp, Brand.deepIndigo.copy(alpha = 0.25f), RoundedCornerShape(14.dp))
            .padding(14.dp)
    ) { content() }
}

@Composable
fun Badge(text: String, highlighted: Boolean) {
    val c = if (highlighted) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant
    Text(
        text, color = c, style = MaterialTheme.typography.labelSmall,
        modifier = Modifier.border(1.dp, c, RoundedCornerShape(50)).padding(horizontal = 8.dp, vertical = 2.dp),
    )
}
