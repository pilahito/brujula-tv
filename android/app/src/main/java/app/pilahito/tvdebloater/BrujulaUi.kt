package app.pilahito.tvdebloater

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

internal val BrujulaBackground = Color(0xFF0A1420)
internal val BrujulaPanel = Color(0xFF132334)
internal val BrujulaNav = Color(0xFF0E1E2D)
internal val BrujulaMuted = Color(0xFFA8BBCD)
internal val BrujulaCyan = Color(0xFF66E6D7)
internal val BrujulaBorder = Color(0xFF294151)

internal enum class ConsoleTab(val label: String) {
    Radar("Radar"),
    Optimizar("Optimizador"),
    Samsung("Samsung"),
    DNS("DNS"),
}

@Composable
internal fun ConsoleFrame(
    screen: ConsoleTab,
    select: (ConsoleTab) -> Unit,
    busyLabel: String?,
    content: @Composable (PaddingValues) -> Unit,
) {
    Scaffold(
        containerColor = BrujulaBackground,
        contentWindowInsets = WindowInsets(0, 0, 0, 0),
        topBar = {
            Surface(color = BrujulaNav) {
                Column(Modifier.fillMaxWidth().statusBarsPadding()) {
                    Row(
                        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 9.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Image(painterResource(R.drawable.nexos_tv), null, Modifier.size(42.dp))
                        Column(Modifier.weight(1f)) {
                            Text("BRÚJULA TV", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Bold)
                            Text("CENTRO DE CONTROL", fontSize = 9.sp, letterSpacing = 1.4.sp, color = BrujulaMuted)
                        }
                        LivePill("Solo Wi-Fi", accent = true)
                    }
                    HorizontalDivider(color = BrujulaBorder)
                    if (busyLabel != null) {
                        Row(
                            Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 7.dp)
                                .semantics { liveRegion = LiveRegionMode.Polite },
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            CircularProgressIndicator(Modifier.size(15.dp), strokeWidth = 2.dp)
                            Text(busyLabel, style = MaterialTheme.typography.labelMedium)
                        }
                    }
                }
            }
        },
        bottomBar = {
            NavigationBar(containerColor = BrujulaNav) {
                for (destination in ConsoleTab.entries) {
                    NavigationBarItem(
                        selected = destination == screen,
                        onClick = { select(destination) },
                        icon = { PanelGlyph(destination, if (destination == screen) BrujulaCyan else BrujulaMuted) },
                        label = { Text(destination.label, fontSize = 10.sp, maxLines = 1) },
                        alwaysShowLabel = true,
                        colors = NavigationBarItemDefaults.colors(
                            indicatorColor = Color(0xFF1E4248),
                            selectedTextColor = BrujulaCyan,
                            unselectedTextColor = BrujulaMuted,
                        ),
                    )
                }
            }
        },
        content = content,
    )
}

@Composable
internal fun ConsoleHero(tab: ConsoleTab, title: String, description: String, action: (@Composable () -> Unit)? = null) {
    Surface(Modifier.fillMaxWidth(), shape = RoundedCornerShape(18.dp), color = BrujulaPanel) {
        Column(
            Modifier.fillMaxWidth().background(
                Brush.linearGradient(listOf(Color(0xFF163341), Color(0xFF121D2C)))
            ).padding(15.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(5.dp)) {
                    Text(tab.label.uppercase(), style = MaterialTheme.typography.labelMedium,
                        color = BrujulaCyan, letterSpacing = 1.1.sp)
                    Text(title, style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold)
                    Text(description, style = MaterialTheme.typography.bodySmall, color = BrujulaMuted)
                }
                PanelGlyph(tab, BrujulaCyan, Modifier.size(74.dp))
            }
            action?.invoke()
        }
    }
}

@Composable
internal fun LivePill(label: String, accent: Boolean = false) {
    Surface(shape = CircleShape, color = if (accent) Color(0xFF1C3B41) else BrujulaNav) {
        Text(label, Modifier.padding(horizontal = 9.dp, vertical = 5.dp),
            style = MaterialTheme.typography.labelSmall,
            color = if (accent) BrujulaCyan else BrujulaMuted, maxLines = 1)
    }
}

@Composable
internal fun ConsoleNotice(text: String, problem: Boolean = false) {
    if (text.isBlank()) return
    Surface(Modifier.fillMaxWidth(), color = if (problem) Color(0xFF3B2430) else Color(0xFF1C3339),
        shape = RoundedCornerShape(11.dp)) {
        Text(text, Modifier.padding(12.dp).semantics { liveRegion = LiveRegionMode.Polite },
            color = if (problem) Color(0xFFFFC5CD) else Color(0xFFC9F8F3),
            style = MaterialTheme.typography.bodySmall)
    }
}

@Composable
private fun PanelGlyph(tab: ConsoleTab, ink: Color, modifier: Modifier = Modifier.size(23.dp)) {
    Canvas(modifier) {
        val scale = size.minDimension / 24f
        fun p(x: Float, y: Float) = Offset(x * scale, y * scale)
        fun l(x: Float, y: Float, x2: Float, y2: Float, strength: Float = 1.5f) =
            drawLine(ink, p(x,y), p(x2,y2), strokeWidth = strength * scale, cap = StrokeCap.Round)
        when (tab) {
            ConsoleTab.Radar -> {
                listOf(4f, 7f, 10f).forEach { ring ->
                    drawCircle(ink.copy(alpha = if (ring == 10f) .9f else .47f), ring * scale,
                        p(12f,12f), style = Stroke(width = 1f * scale))
                }
                l(12f, 12f, 19.5f, 5f, 1.2f)
                drawCircle(ink, 1.25f * scale, p(17.3f, 8.3f))
                drawCircle(ink.copy(alpha = .8f), 1f * scale, p(8.5f, 16.3f))
            }
            ConsoleTab.Optimizar -> {
                for ((y, knob) in listOf(6f to 9f, 12f to 16f, 18f to 11f)) {
                    l(3f, y, 21f, y)
                    drawCircle(ink, 2.15f * scale, p(knob,y))
                }
            }
            ConsoleTab.Samsung -> {
                drawRoundRect(ink, p(3f,5f), Size(18f*scale,13f*scale),
                    cornerRadius = androidx.compose.ui.geometry.CornerRadius(2f*scale),
                    style = Stroke(1.5f * scale))
                l(8f, 21f, 16f, 21f)
                l(12f, 8f, 12f, 15f)
                l(8.5f, 11.5f, 15.5f, 11.5f)
            }
            ConsoleTab.DNS -> {
                for (y in listOf(5f, 13f)) {
                    drawRoundRect(ink, p(3f,y), Size(18f*scale,6f*scale),
                        cornerRadius = androidx.compose.ui.geometry.CornerRadius(1.4f*scale),
                        style = Stroke(1.4f * scale))
                    drawCircle(ink, .8f*scale, p(6.6f,y+3f))
                    l(11f, y+3f, 17.7f,y+3f, 1.2f)
                }
            }
        }
    }
}
