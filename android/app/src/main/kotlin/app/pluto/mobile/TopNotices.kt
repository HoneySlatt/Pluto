package app.pluto.mobile

// What floats at the top of the screen, under the top bar: the connection's
// notice, then the toast below it. A page that has something to read there
// starts it below them (`room`).

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.max

// All from the top of the screen, inside the system's bars (`safeBars`).
val TOP_BAR = 64.dp
val CONNECTION_TOP = 70.dp
private val TOAST_TOP = 84.dp

class TopNotices {
    // How tall each one is; 0 when it does not show.
    var connection by mutableStateOf(0.dp)
    var toast by mutableStateOf(0.dp)
}

// Where the toast starts, under a notice this tall.
fun toastTop(connection: Dp): Dp =
    if (connection > 0.dp) max(TOAST_TOP, CONNECTION_TOP + connection + 8.dp) else TOAST_TOP

// How far under the top bar the notices of these heights reach.
fun room(connection: Dp, toast: Dp): Dp = when {
    toast > 0.dp -> toastTop(connection) + toast - TOP_BAR
    connection > 0.dp -> CONNECTION_TOP + connection - TOP_BAR
    else -> 0.dp
}
