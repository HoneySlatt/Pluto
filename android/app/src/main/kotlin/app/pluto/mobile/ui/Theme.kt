package app.pluto.mobile.ui

// Pluto stock (desktop `theme::PLUTO`), laid out for a phone after
// Grok's Android app: the Dioxus app's main.css tokens, in Compose. CSS
// pixels are dp; font sizes are sp.

import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import app.pluto.mobile.R

object P {
    // The owner's Carbonfox, from the desktop shell Amane: gray on
    // near-black, a light gray accent (docs/adr/0084).
    val canvas = Color(0xFF161616)
    val sidebar = Color(0xFF121212)
    val surface = Color(0xFF1C1C1C)
    val overlay = Color(0xFF222222)
    val text = Color(0xFFF2F4F8)
    val muted = Color(0xFF9A9CA0)
    val muted2 = Color(0xFFB2B4B8)
    val icon = Color(0xFF6E7074)
    val border = Color(0xFF2A2A2A)
    val input = Color(0xFF3A3A3A)
    val chip = Color(0xFF1C1C1C)
    val message = Color(0xFF222222)
    val rowActive = Color(0xFF2A2A2A)
    val accent = Color(0xFFDFDFE0)
    val accentHover = Color(0xFFFFFFFF)
    val accentFg = Color(0xFF161616)
    val warning = Color(0xFFFFB900)
    val info = Color(0xFF51A2FF)
    val success = Color(0xFF00D492)
    val error = Color(0xFFFF6467)
    val add = Color(0xFF00D492)
    val del = Color(0xFFFF6467)
    // A focused field's border.
    val focus = Color(0xFF525253)
}

// `prefers-reduced-motion`: Android's "Remove animations" (an animator
// duration scale of 0) stills the endless animations (moon, orb, dots,
// spinners).
val LocalReduceMotion = androidx.compose.runtime.staticCompositionLocalOf { false }

fun reduceMotion(context: android.content.Context): Boolean =
    android.provider.Settings.Global.getFloat(
        context.contentResolver,
        android.provider.Settings.Global.ANIMATOR_DURATION_SCALE,
        1f,
    ) == 0f

// `--ease`, `--enter` and `--exit`.
val Ease = CubicBezierEasing(.2f, .8f, .2f, 1f)
val Enter = CubicBezierEasing(.32f, .72f, 0f, 1f)
val Exit = CubicBezierEasing(.4f, 0f, .7f, .2f)

val Geist = FontFamily(
    Font(R.font.geist_regular, FontWeight.Normal),
    Font(R.font.geist_medium, FontWeight.Medium),
    Font(R.font.geist_semibold, FontWeight.SemiBold),
    // Bold text (`<b>`, pips) uses SemiBold's face, like the WebView did
    // with the faces it had.
    Font(R.font.geist_semibold, FontWeight.Bold),
)
val GeistMono = FontFamily(Font(R.font.geist_mono_regular, FontWeight.Normal))

// A text style: `size` sp, `line` its line height as a factor (CSS
// `line-height`), `track` its letter spacing in em.
fun style(
    size: Float,
    weight: FontWeight = FontWeight.Normal,
    color: Color = P.text,
    line: Float = 1.5f,
    track: Float = 0f,
    mono: Boolean = false,
): TextStyle = styles.getOrPut(StyleKey(size, weight, color, line, track, mono)) {
    makeStyle(size, weight, color, line, track, mono)
}

// The styles made so far: a screen asks for the same few again and again
// (built on the main thread only).
private data class StyleKey(
    val size: Float,
    val weight: FontWeight,
    val color: Color,
    val line: Float,
    val track: Float,
    val mono: Boolean,
)

private val styles = HashMap<StyleKey, TextStyle>()

private fun makeStyle(
    size: Float,
    weight: FontWeight,
    color: Color,
    line: Float,
    track: Float,
    mono: Boolean,
) = TextStyle(
    fontFamily = if (mono) GeistMono else Geist,
    fontSize = size.sp,
    fontWeight = weight,
    color = color,
    lineHeight = (size * line).sp,
    letterSpacing = if (track == 0f) TextUnit.Unspecified else track.em,
    // CSS spreads the line height evenly above and below, first and last
    // lines included.
    lineHeightStyle = LineHeightStyle(LineHeightStyle.Alignment.Center, LineHeightStyle.Trim.None),
    platformStyle = PlatformTextStyle(includeFontPadding = false),
)
