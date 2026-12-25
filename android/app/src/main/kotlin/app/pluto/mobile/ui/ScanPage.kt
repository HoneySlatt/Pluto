package app.pluto.mobile.ui

// The scanner of pairing codes over the connection screen (Scanner.kt): the
// camera's picture, what to scan, why a code is not one to pair with, and
// what to do when Android keeps the camera from Pluto or there is none.

import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.compose.CameraXViewfinder
import androidx.camera.core.SurfaceRequest
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import app.pluto.mobile.Lens
import app.pluto.mobile.LocalNetwork
import app.pluto.mobile.Scan
import app.pluto.mobile.Scanner
import app.pluto.mobile.safeBars

// `accept` takes what a code says: null once it is a pairing link, else why
// it is not one.
@Composable
fun ScanPage(accept: (String) -> String?, close: () -> Unit) {
    val context = LocalContext.current
    val owner = LocalLifecycleOwner.current
    val focus = LocalFocusManager.current
    var scan by remember { mutableStateOf<Scan>(Scan.Asking) }
    var picture by remember { mutableStateOf<SurfaceRequest?>(null) }
    val accepted by rememberUpdatedState(accept)
    // Android's answer comes to the scanner, which is made after its question.
    val answer = remember { arrayOfNulls<(Boolean) -> Unit>(1) }
    val question = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { answer[0]?.invoke(it) }
    val scanner = remember(owner) {
        Scanner(
            Lens(context, owner) { picture = it },
            ask = { question.launch(Manifest.permission.CAMERA) },
            accept = { accepted(it) },
            show = { scan = it },
        ).also { answer[0] = it::answered }
    }
    DisposableEffect(scanner) {
        // The keyboard of the screen beneath.
        focus.clearFocus()
        onDispose { scanner.close() }
    }
    // The camera is let go as soon as the app is out of sight.
    LifecycleStartEffect(scanner) {
        scanner.shown(context.checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED)
        onStopOrDispose { scanner.hidden() }
    }
    BackHandler(onBack = close)

    Box(Modifier.fillMaxSize().background(P.canvas)) {
        val looking = scan as? Scan.Looking
        if (looking != null) {
            picture?.let { CameraXViewfinder(it, Modifier.fillMaxSize()) }
            // Where to hold the code; it is read anywhere in the picture.
            Box(
                Modifier
                    .align(Alignment.Center)
                    .size(260.dp)
                    .border(3.dp, P.text.copy(alpha = .85f), RoundedCornerShape(28.dp)),
            )
        }
        Column(
            Modifier.fillMaxSize().safeBars().padding(horizontal = 20.dp),
            verticalArrangement = Arrangement.SpaceBetween,
        ) {
            DiscIcon("x", "Close the scanner", onClick = close)
            Column(
                Modifier
                    .padding(bottom = 16.dp)
                    .fillMaxWidth()
                    .card(P.surface, RoundedCornerShape(24.dp))
                    .padding(20.dp)
                    // Read aloud when it changes.
                    .semantics { liveRegion = LiveRegionMode.Polite },
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                val (title, text) = words(scan)
                T(title, 17f, weight = FontWeight.SemiBold)
                T(text, 14f, P.muted2)
                looking?.wrong?.let { T(it, 14f, P.error) }
                if (scan is Scan.Refused) {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Btn("Allow", height = 44.dp, fontSize = 14f, tone = Tone.Primary) { scanner.askAgain() }
                        Btn("Open settings", height = 44.dp, fontSize = 14f) { LocalNetwork.openSettings(context) }
                    }
                }
                if (scan is Scan.Refused || scan is Scan.NoCamera) {
                    Btn("Type the address instead", height = 44.dp, fontSize = 14f, onClick = close)
                }
            }
        }
    }
}

private fun words(scan: Scan): Pair<String, String> = when (scan) {
    is Scan.Asking -> "Camera" to "Pluto uses the camera to read the pairing code, and keeps no picture."
    is Scan.Refused -> "Pluto may not use the camera" to
        "Allow it to scan the code, or type the server's address and a token."
    is Scan.NoCamera -> "No camera to scan with" to
        "This phone has none, or it does not open. The server's address and a token can be typed."
    is Scan.Looking -> "Scan the pairing code" to
        "On the computer: Settings, Connections, Create link, then Show QR code."
}
