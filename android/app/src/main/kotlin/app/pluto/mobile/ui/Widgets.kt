package app.pluto.mobile.ui

// The shared pieces of main.css: the round discs, the buttons, the toggle,
// the logo with its stars, the avatar and the project
// badges. Touch answers like the WebView's `:active`: discs, chips and
// buttons shrink a little, rows light up at once.

import android.graphics.BitmapFactory
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.keyframes
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.scale
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.pluto.core.Badge
import app.pluto.mobile.LocalModel
import app.pluto.mobile.R

// A click without ripple; `interaction` reports the finger on it. A control
// without a text of its own has a `name`, which a screen reader says
// (`NamesTest`); `label` says what the tap does.
@Composable
fun Modifier.tap(
    enabled: Boolean = true,
    role: Role = Role.Button,
    name: String? = null,
    label: String? = null,
    interaction: MutableInteractionSource = remember { MutableInteractionSource() },
    onClick: () -> Unit,
): Modifier = clickable(
    interactionSource = interaction,
    indication = null,
    enabled = enabled,
    role = role,
    onClickLabel = label,
    onClick = onClick,
).then(if (name != null) Modifier.semantics { contentDescription = name } else Modifier)

// Shrinks to `to` while pressed (`:active { transform: scale(…) }`).
@Composable
fun Modifier.pressScale(interaction: MutableInteractionSource, to: Float): Modifier {
    val pressed by interaction.collectIsPressedAsState()
    val scale by animateFloatAsState(if (pressed) to else 1f, tween(150), label = "press")
    return scale(scale)
}

// A row lit while pressed (`:active { background: var(--row-active) }`).
@Composable
fun Modifier.pressRow(interaction: MutableInteractionSource, base: Color = Color.Transparent): Modifier {
    val pressed by interaction.collectIsPressedAsState()
    return background(if (pressed) P.rowActive else base)
}

// Grok's round buttons: 48dp on the overlay, the accent when on.
@Composable
fun Disc(
    label: String,
    modifier: Modifier = Modifier,
    size: Dp = 48.dp,
    on: Boolean = false,
    enabled: Boolean = true,
    onClick: () -> Unit,
    content: @Composable BoxScope.() -> Unit,
) {
    val interaction = remember { MutableInteractionSource() }
    val fill by animateColorAsState(if (on) P.accent else P.overlay, tween(150), label = "disc")
    Box(
        modifier
            // `opacity` on the whole disc, its fill included.
            .graphicsLayer { alpha = if (enabled) 1f else .45f }
            .size(size)
            .pressScale(interaction, .94f)
            .clip(CircleShape)
            .background(fill)
            .border(1.dp, if (on) Color.Transparent else P.border, CircleShape)
            .tap(enabled = enabled, name = label, interaction = interaction, onClick = onClick),
        contentAlignment = Alignment.Center,
        content = content,
    )
}

@Composable
fun DiscIcon(name: String, label: String, modifier: Modifier = Modifier, on: Boolean = false, enabled: Boolean = true, size: Dp = 48.dp, onClick: () -> Unit) {
    Disc(label, modifier, size = size, on = on, enabled = enabled, onClick = onClick) {
        Icon(name, if (on) P.accentFg else P.text)
    }
}

enum class Tone { Plain, Primary, Danger, Ghost }

// `.btn`: a 48dp pill; Primary is the gradient one.
@Composable
fun Btn(
    text: String,
    modifier: Modifier = Modifier,
    tone: Tone = Tone.Plain,
    enabled: Boolean = true,
    height: Dp = 48.dp,
    fontSize: Float = 16f,
    icon: String? = null,
    spin: Boolean = false,
    onClick: () -> Unit,
) {
    val interaction = remember { MutableInteractionSource() }
    val shape = RoundedCornerShape(50)
    // `.btn:disabled { opacity }`: the whole button, its fill included.
    val fade = when {
        enabled -> 1f
        tone == Tone.Primary -> .7f
        else -> .45f
    }
    val base = modifier
        .graphicsLayer { alpha = fade }
        .height(height)
        .pressScale(interaction, .98f)
        .clip(shape)
    val filled = when (tone) {
        Tone.Primary -> base.background(P.accent)
        Tone.Danger -> base.background(P.error.copy(alpha = .14f)).border(1.dp, P.error.copy(alpha = .3f), shape)
        Tone.Ghost -> base.border(1.dp, P.border, shape)
        Tone.Plain -> base.background(P.overlay).border(1.dp, P.border, shape)
    }
    val color = when (tone) {
        Tone.Primary -> P.accentFg
        Tone.Danger -> P.error
        else -> P.text
    }
    Row(
        filled
            .tap(enabled = enabled, interaction = interaction, onClick = onClick)
            .padding(horizontal = 18.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (icon != null) {
            if (spin) Spinner(color, 22.dp) else Icon(icon, color)
        }
        BasicText(
            text,
            style = style(fontSize, if (tone == Tone.Primary) FontWeight.SemiBold else FontWeight.Medium, color, line = 1.2f),
            maxLines = 1,
        )
    }
}

// `.spin`: a loader turning once a second.
@Composable
fun Spinner(tint: Color, size: Dp = 22.dp, name: String = "loader-circle") {
    val turn = if (LocalReduceMotion.current) 0f else rememberInfiniteTransition(label = "spin").animateFloat(
        0f,
        360f,
        infiniteRepeatable(tween(1000, easing = androidx.compose.animation.core.LinearEasing)),
        label = "spin",
    ).value
    Icon(name, tint, Modifier.graphicsLayer { rotationZ = turn }, size = size)
}

// `.toggle`: 52×32, the knob sliding 20dp.
@Composable
fun Toggle(checked: Boolean, label: String, enabled: Boolean = true, onChange: (Boolean) -> Unit) {
    val x by animateFloatAsState(if (checked) 20f else 0f, tween(180, easing = Ease), label = "knob")
    val track by animateColorAsState(if (checked) P.accent else P.input, tween(180), label = "track")
    val knob by animateColorAsState(if (checked) P.accentFg else P.muted2, tween(180), label = "knob")
    val haptic = androidx.compose.ui.platform.LocalHapticFeedback.current
    Box(
        Modifier
            .size(52.dp, 32.dp)
            .clip(RoundedCornerShape(16.dp))
            .background(track)
            .semantics { toggleableState = ToggleableState(checked) }
            .tap(enabled = enabled, role = Role.Switch, name = label) {
                haptic.performHapticFeedback(
                    if (checked) androidx.compose.ui.hapticfeedback.HapticFeedbackType.ToggleOff
                    else androidx.compose.ui.hapticfeedback.HapticFeedbackType.ToggleOn,
                )
                onChange(!checked)
            },
    ) {
        Box(
            Modifier
                .offset(x = (4 + x).dp, y = 4.dp)
                .size(24.dp)
                .clip(CircleShape)
                .background(knob),
        )
    }
}

// Pluto's logo, the amber planet (`assets/logo/pluto.png`, `logo.rs` on the
// desktop), fitted in its box; `dim` fades and greys it.
@Composable
fun Logo(modifier: Modifier = Modifier, dim: Boolean = false) {
    Image(
        painterResource(R.drawable.pluto_logo),
        null,
        modifier,
        contentScale = ContentScale.Fit,
        alpha = if (dim) .45f else 1f,
        colorFilter = if (dim) {
            androidx.compose.ui.graphics.ColorFilter.colorMatrix(
                androidx.compose.ui.graphics.ColorMatrix().apply { setToSaturation(.6f) },
            )
        } else null,
    )
}

// Pixel stars around the hero (`backdrop.rs`'s sky), from a fixed seed.
@Composable
fun Stars(modifier: Modifier = Modifier) {
    val stars = remember {
        var seed = 7L
        val rnd = {
            seed = (seed * 16807) % 2_147_483_647
            seed.toDouble() / 2_147_483_647.0
        }
        val out = ArrayList<FloatArray>()
        while (out.size < 46) {
            val x = rnd()
            val y = rnd()
            val dx = (x - .5) / .32
            val dy = (y - .45) / .3
            if (dx * dx + dy * dy < 1.0) continue
            val size = if (rnd() < .3) 3f else 2f
            val opacity = .15 + rnd() * .45
            out.add(floatArrayOf(x.toFloat(), y.toFloat(), size, opacity.toFloat()))
        }
        out
    }
    Canvas(modifier.fillMaxSize()) {
        for ((x, y, px, opacity) in stars.map { listOf(it[0], it[1], it[2], it[3]) }) {
            drawRect(
                P.text.copy(alpha = opacity),
                topLeft = Offset(x * size.width, y * size.height),
                size = Size(px.dp.toPx(), px.dp.toPx()),
            )
        }
    }
}

// The logo in a round avatar (the drawer's and Settings' server card).
@Composable
fun Avatar(size: Dp = 52.dp) {
    Box(
        Modifier
            .size(size)
            .clip(CircleShape)
            .background(P.surface)
            .border(1.dp, P.border, CircleShape),
        contentAlignment = Alignment.Center,
    ) {
        Logo(Modifier.size(34.dp, 29.dp))
    }
}

// A badge's size: the tile, the monogram's font and the corner radius.
data class BadgeSize(val size: Dp, val font: Float, val radius: Dp, val emoji: Float = 15f)

val BadgeDefault = BadgeSize(22.dp, 9.5f, 6.dp)
val BadgeDisc = BadgeSize(26.dp, 11f, 7.dp, 22f)
val BadgeMeta = BadgeSize(18.dp, 8f, 5.dp)
val BadgeAttention = BadgeSize(30.dp, 11f, 9.dp)
val BadgeRow = BadgeSize(36.dp, 12f, 10.dp)
val BadgeHead = BadgeSize(56.dp, 18f, 16.dp, 40f)

// Project favicons, a few dozen at most.
private val favicons = android.util.LruCache<String, ImageBitmap>(64)

// Leaving the server forgets its favicons.
fun clearFavicons() {
    favicons.evictAll()
}

// A project's badge (`ProjectFavicon.tsx`): its Lucide icon, emoji or
// favicon, else the monogram on its color.
@Composable
fun ProjectBadge(badge: Badge, size: BadgeSize = BadgeDefault) {
    val model = LocalModel.current
    val shape = RoundedCornerShape(size.radius)
    val tile = Modifier.size(size.size)
    val color = Color(0xFF000000 or badge.color.toLong())
    when {
        badge.lucide != null -> Box(tile, contentAlignment = Alignment.Center) {
            Icon(badge.lucide!!, color, size = size.size)
        }
        badge.emoji -> Box(tile, contentAlignment = Alignment.Center) {
            BasicText(badge.text, style = style(size.emoji, line = 1f))
        }
        else -> {
            // Decoded off the main thread; asked again with each change
            // until the server sent it.
            val favicon = if (badge.favicon) {
                val cached = favicons[badge.projectId]
                val tick = if (cached == null) model.revision else -1
                val loaded by androidx.compose.runtime.produceState(cached, badge.projectId, tick) {
                    if (value == null) {
                        value = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.Default) {
                            model.core.favicon(badge.projectId)?.let { bytes ->
                                BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()?.also {
                                    favicons.put(badge.projectId, it)
                                }
                            }
                        }
                    }
                }
                loaded
            } else null
            if (favicon != null) {
                Image(favicon, null, tile.clip(shape), contentScale = ContentScale.Fit)
            } else {
                Box(tile.clip(shape).background(color), contentAlignment = Alignment.Center) {
                    BasicText(
                        badge.text,
                        style = style(size.font, FontWeight.SemiBold, P.accentFg, line = 1f, track = .02f, mono = true)
                            .copy(textAlign = TextAlign.Center),
                    )
                }
            }
        }
    }
}

// Text, one style.
@Composable
fun T(
    text: String,
    size: Float = 16f,
    color: Color = P.text,
    weight: FontWeight = FontWeight.Normal,
    modifier: Modifier = Modifier,
    line: Float = 1.5f,
    lines: Int = Int.MAX_VALUE,
    mono: Boolean = false,
    track: Float = 0f,
    align: TextAlign? = null,
) {
    BasicText(
        text,
        modifier,
        style = style(size, weight, color, line, track, mono).let { if (align != null) it.copy(textAlign = align) else it },
        maxLines = lines,
        overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
    )
}

@Composable
fun Spacer(width: Dp = 0.dp, height: Dp = 0.dp) {
    androidx.compose.foundation.layout.Spacer(Modifier.size(width, height))
}

@Composable
fun RowScope.Grow() {
    androidx.compose.foundation.layout.Spacer(Modifier.weight(1f))
}

// A shape's fill and border, the cards' usual pair.
fun Modifier.card(fill: Color, shape: Shape, border: Color = P.border) =
    this.clip(shape).background(fill).border(1.dp, border, shape)

/// The width of `n` zeros (CSS `ch`) at `size` sp.
@Composable
fun ch(n: Int, size: Float): Dp {
    val measurer = androidx.compose.ui.text.rememberTextMeasurer()
    val density = LocalDensity.current
    return remember(n, size) {
        with(density) { measurer.measure("0".repeat(n), style(size)).size.width.toDp() }
    }
}
