package app.hush

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap

/** The Hush mark: four devices, each linked to every other, one lit. Same geometry as scripts/icon.py (1000-unit square). */
object Mesh {
    val nodes = listOf(Triple(344f, 278f, 66f), Triple(748f, 382f, 50f), Triple(288f, 668f, 54f), Triple(676f, 702f, 86f))
    val edges = listOf(0 to 1, 0 to 2, 0 to 3, 1 to 2, 1 to 3, 2 to 3)
    const val BOX_X = 222f
    const val BOX_Y = 212f
    const val BOX_W = 612f
    const val BOX_H = 576f
}

/** A large, faint mark bleeding off the bottom-right corner, behind a screen's content. */
@Composable
fun MeshWatermark(modifier: Modifier = Modifier) {
    val tint = MaterialTheme.colorScheme.primary
    Canvas(modifier.fillMaxSize()) {
        val width = maxOf(size.width, size.height) * 0.75f
        val k = width / Mesh.BOX_W
        val cx = size.width * 0.92f
        val cy = size.height * 0.86f
        fun p(x: Float, y: Float) = Offset(cx + (x - Mesh.BOX_X - Mesh.BOX_W / 2) * k, cy + (y - Mesh.BOX_Y - Mesh.BOX_H / 2) * k)
        val ink = tint.copy(alpha = 0.06f)
        val lit = tint.copy(alpha = 0.10f)
        for ((a, b) in Mesh.edges) {
            drawLine(ink, p(Mesh.nodes[a].first, Mesh.nodes[a].second), p(Mesh.nodes[b].first, Mesh.nodes[b].second), strokeWidth = 20f * k, cap = StrokeCap.Round)
        }
        Mesh.nodes.forEachIndexed { i, (x, y, r) ->
            drawCircle(if (i == Mesh.nodes.lastIndex) lit else ink, radius = r * k, center = p(x, y))
        }
    }
}
