package app.pluto.mobile.ui

// The connection screen (`#connect`): the scanner of pairing codes, the
// server's address with the remembered one as a chip, the token with show
// and paste, "Remember on this phone" (the Android Keystore), errors under
// the fields, and "Where do I get a token?". A pairing link fills the address
// and stands for the token: nothing is sent before Connect is pressed, and its
// code goes to that address only (`ConnectForm.kt`). Plain http is accepted
// for private addresses only, like `pluto_core::protocol::socket_url`.
// `#unreachable` is the launch with a remembered server that does not answer.

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.pluto.core.Net
import app.pluto.mobile.LocalGate
import kotlinx.coroutines.launch
import app.pluto.mobile.LocalModel
import app.pluto.mobile.LocalNetwork
import app.pluto.mobile.safeBars

private const val TOKEN_COMMAND =
    "pluto-server auth session issue --base-dir ~/.pluto --label phone --token-only"

// "192.168.1.20:3774" from "http://192.168.1.20:3774/" (the core's).
fun urlHost(server: String) = app.pluto.core.serverHost(server)

// A field in its pill (`.inbox`): its border lights when focused, reddens
// when wrong. `onPaste` may take a pasted text for itself: the field then
// keeps what it had. `onWhole` when its text is not being typed any more:
// after a paste, and when the field is left.
@Composable
fun Inbox(
    value: String,
    onValue: (String) -> Unit,
    onPaste: (String) -> Boolean = { false },
    onWhole: () -> Unit = {},
    bad: Boolean = false,
    mono: Boolean = false,
    hidden: Boolean = false,
    hint: String = "",
    enabled: Boolean = true,
    keyboard: KeyboardOptions = KeyboardOptions.Default,
    onDone: () -> Unit = {},
    trailing: @Composable () -> Unit = {},
) {
    var focused by remember { mutableStateOf(false) }
    val border = when {
        focused -> P.accent
        bad -> P.error.copy(alpha = .6f)
        else -> P.input
    }
    // The cursor is the field's own; the text is its caller's.
    var edit by remember { mutableStateOf(TextFieldValue(value)) }
    val shown = edit.copy(text = value)
    SideEffect { edit = shown }
    val shape = RoundedCornerShape(28.dp)
    Row(
        Modifier
            .fillMaxWidth()
            .height(56.dp)
            .clip(shape)
            .background(P.surface)
            .border(1.dp, border, shape)
            .padding(start = 20.dp, end = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        BasicTextField(
            shown,
            { now ->
                val before = edit
                edit = now
                edited(before, now, onPaste, onValue, onWhole)
            },
            Modifier.weight(1f).onFocusChanged {
                if (focused && !it.isFocused) onWhole()
                focused = it.isFocused
            },
            enabled = enabled,
            singleLine = true,
            textStyle = if (mono) style(15f, mono = true, track = .02f) else style(17f),
            cursorBrush = SolidColor(P.accent),
            visualTransformation = if (hidden) PasswordVisualTransformation() else VisualTransformation.None,
            keyboardOptions = keyboard,
            keyboardActions = KeyboardActions(onDone = { onDone() }, onGo = { onDone() }),
            decorationBox = { field ->
                if (value.isEmpty() && hint.isNotEmpty()) T(hint, if (mono) 15f else 17f, P.muted, lines = 1)
                field()
            },
        )
        trailing()
    }
}

// A round 44dp button inside a field.
@Composable
fun FieldButton(icon: String, label: String, onClick: () -> Unit) {
    Box(
        Modifier.size(44.dp).clip(CircleShape).tap(label = label, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) { Icon(icon, P.muted2) }
}

@Composable
fun FieldLabel(text: String) {
    T(text, 14f, P.muted2, FontWeight.Medium, Modifier.padding(start = 8.dp, end = 8.dp, bottom = 8.dp))
}

@Composable
fun Connect() {
    val model = LocalModel.current
    val core = model.core
    val shell = remember(model.revision) { core.shell() }
    val busy = shell.net is Net.Connecting
    // Read again after a try, which may have saved another.
    val remembered = remember(busy) { model.secret.server() }
    val form = rememberSaveable(saver = ConnectForm.Saver) { ConnectForm(remembered ?: "http://") }
    var remember by rememberSaveable { mutableStateOf(true) }
    var reveal by remember { mutableStateOf(false) }
    var help by remember { mutableStateOf(false) }
    var scanning by remember { mutableStateOf(false) }
    val clipboard = LocalClipboardManager.current
    val gate = LocalGate.current
    val scope = androidx.compose.runtime.rememberCoroutineScope()
    // The connection's own failure is the address's, but for a refused token.
    val error = form.problem ?: (shell.net as? Net.Disconnected)?.takeUnless { form.fresh }
        ?.let { net -> net.error?.let { it to !net.refused } }
    if (scanning) {
        ScanPage(
            accept = { text -> form.scan(text).also { if (it == null) scanning = false } },
            close = { scanning = false },
        )
        return
    }
    // A session whose token was refused goes on with a new one; another
    // server starts clean.
    val leaveOther = { address: String ->
        if (shell.host.isNotEmpty() && shell.host != urlHost(address)) model.nav.disconnect()
    }
    // The Keystore and the file are slow: off the main thread.
    val keepSecret = { keep: Boolean, address: String, secret: String ->
        if (keep) model.secret.save(address, secret)?.let { core.toast(it) } else model.secret.forget()
    }
    val submit = {
        val keep = remember
        when (val way = form.submit()) {
            null -> {}
            is Way.Link -> {
                val link = way.pairing
                leaveOther(link.address())
                gate.connect(link.address()) {
                    // It runs to its end even if this screen goes: the code
                    // serves once.
                    if (form.start()) scope.launch(kotlinx.coroutines.Dispatchers.IO) {
                        val secret = core.pair(link)
                        if (secret != null) keepSecret(keep, link.address(), secret)
                        kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.Main) { form.ended(link, secret) }
                    }
                }
            }
            is Way.Token -> {
                scope.launch(kotlinx.coroutines.Dispatchers.IO) { keepSecret(keep, way.address, way.token) }
                leaveOther(way.address)
                gate.connect(way.address) { core.connect(way.address, way.token, false) }
            }
        }
    }
    val badServer = error?.second == true
    val badToken = error?.second == false
    Box(Modifier.fillMaxSize().background(P.canvas)) {
        Column(
            Modifier
                .fillMaxSize()
                .safeBars()
                .imePadding()
                .verticalScroll(rememberScrollState())
                .padding(start = 20.dp, end = 20.dp, bottom = 24.dp),
        ) {
            Column(
                Modifier.fillMaxWidth().padding(start = 8.dp, end = 8.dp, top = 40.dp, bottom = 28.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Logo(Modifier.size(104.dp, 87.dp))
                Spacer(height = 20.dp)
                T("Connect to your server", 26f, weight = FontWeight.SemiBold, line = 1.25f, track = -.02f, align = TextAlign.Center)
                Spacer(height = 8.dp)
                T(
                    "Scan the code that Pluto shows on the computer, or type the server's address and a session token.",
                    16f,
                    P.muted2,
                    modifier = Modifier.widthIn(max = ch(30, 16f)),
                    align = TextAlign.Center,
                )
            }
            Btn(
                "Scan QR code",
                Modifier.fillMaxWidth().padding(bottom = 24.dp),
                enabled = !busy,
                height = 56.dp,
                fontSize = 17f,
                icon = "scan-qr-code",
            ) { scanning = true }
            FieldLabel("Server")
            Inbox(
                form.server,
                form::typeServer,
                onPaste = form::take,
                onWhole = { form.settle() },
                bad = badServer,
                mono = true,
                keyboard = KeyboardOptions(
                    capitalization = KeyboardCapitalization.None,
                    autoCorrectEnabled = false,
                    keyboardType = KeyboardType.Uri,
                    imeAction = ImeAction.Next,
                ),
            )
            // The recent server pulls up under the field (`margin: -4px 0 14px`).
            Spacer(height = if (remembered != null) 10.dp else 14.dp)
            if (remembered != null) {
                Row(
                    Modifier.padding(start = 4.dp, end = 4.dp, bottom = 14.dp).horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    val shape = RoundedCornerShape(18.dp)
                    Box(
                        Modifier
                            .height(36.dp)
                            .card(P.chip, shape)
                            .tap { form.typeServer(remembered) }
                            .padding(horizontal = 14.dp),
                        contentAlignment = Alignment.Center,
                    ) { T(urlHost(remembered), 13f, P.muted2, mono = true, line = 1.2f) }
                }
            }
            FieldLabel("Token")
            if (form.pairing != null) PairingCode(enabled = !busy) { form.dropLink() } else Inbox(
                form.token,
                form::typeToken,
                onPaste = form::take,
                onWhole = { form.settle() },
                bad = badToken,
                mono = true,
                hidden = !reveal,
                keyboard = KeyboardOptions(
                    capitalization = KeyboardCapitalization.None,
                    autoCorrectEnabled = false,
                    keyboardType = KeyboardType.Password,
                    imeAction = ImeAction.Go,
                ),
                onDone = submit,
            ) {
                FieldButton(if (reveal) "eye-off" else "eye", if (reveal) "Hide token" else "Show token") { reveal = !reveal }
                FieldButton("clipboard", "Paste token") {
                    val text = clipboard.getText()?.text?.trim().orEmpty()
                    if (text.isEmpty()) core.toast("Nothing to paste") else if (!form.take(text)) form.typeToken(text)
                }
            }
            Spacer(height = 14.dp)
            val shape = RoundedCornerShape(24.dp)
            Row(
                Modifier
                    .padding(top = 4.dp, bottom = 8.dp)
                    .fillMaxWidth()
                    .card(P.surface, shape)
                    .tap { remember = !remember }
                    .padding(start = 20.dp, end = 16.dp, top = 14.dp, bottom = 14.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                Column(Modifier.weight(1f)) {
                    T("Remember on this phone")
                    T("Encrypted with the Android Keystore", 13f, P.muted)
                }
                Toggle(remember, "Remember on this phone") { remember = it }
            }
            if (error != null) LocalNetworkNotice(form.server)
            if (error != null) {
                Row(
                    Modifier.padding(start = 4.dp, end = 4.dp, top = 8.dp),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Icon("circle-alert", P.error, Modifier.padding(top = 1.dp), size = 18.dp)
                    T(error.first, 14f, P.error)
                }
            }
            Btn(
                if (busy) "Connecting…" else "Connect",
                Modifier.fillMaxWidth().padding(top = 16.dp),
                tone = Tone.Primary,
                enabled = !busy,
                height = 56.dp,
                fontSize = 17f,
                icon = if (busy) "loader-circle" else null,
                spin = busy,
                onClick = submit,
            )
            // "Where do I get a token?"
            val helpShape = RoundedCornerShape(20.dp)
            Column(Modifier.padding(top = 24.dp).fillMaxWidth().card(P.surface, helpShape)) {
                val turn by animateFloatAsState(if (help) 180f else 0f, tween(200), label = "chev")
                Row(
                    Modifier.fillMaxWidth().heightIn(min = 52.dp).tap { help = !help }.padding(horizontal = 16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Icon("key-round", P.muted2, size = 18.dp)
                    T("Where do I get a token?", 15f, P.muted2, modifier = Modifier.weight(1f))
                    Icon("chevron-down", P.muted2, Modifier.rotate(turn), size = 18.dp)
                }
                AnimatedVisibility(help, enter = expandVertically(tween(200)), exit = shrinkVertically(tween(200))) {
                    Column(Modifier.padding(start = 16.dp, end = 16.dp, bottom = 16.dp)) {
                        T(
                            "Run this on the computer that hosts Pluto, then paste the token here. It stays on this phone.",
                            14f,
                            P.muted,
                        )
                        Row(
                            Modifier
                                .padding(top = 10.dp)
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(12.dp))
                                .background(P.chip)
                                .padding(start = 14.dp, end = 6.dp, top = 10.dp, bottom = 10.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Box(Modifier.weight(1f).horizontalScroll(rememberScrollState())) {
                                T(TOKEN_COMMAND, 12.5f, mono = true, lines = 1)
                            }
                            Box(
                                Modifier.size(36.dp).clip(RoundedCornerShape(10.dp)).tap(label = "Copy command") {
                                    clipboard.setText(AnnotatedString(TOKEN_COMMAND))
                                    core.toast("Command copied")
                                },
                                contentAlignment = Alignment.Center,
                            ) { Icon("copy", P.muted2, size = 18.dp) }
                        }
                    }
                }
            }
        }
    }
}

// In place of the token, once a pairing link was scanned or pasted.
@Composable
private fun PairingCode(enabled: Boolean, drop: () -> Unit) {
    val shape = RoundedCornerShape(28.dp)
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .card(P.surface, shape)
            .padding(start = 20.dp, end = 6.dp, top = 6.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Icon("qr-code", P.accent)
        Column(Modifier.weight(1f)) {
            T("Pairing code", 15f)
            T("Sent to this server when you connect. It serves once.", 13f, P.muted)
        }
        if (enabled) FieldButton("x", "Remove the pairing code", drop)
    }
}

// A remembered server that did not answer at launch (`#unreachable`).
@Composable
fun Unreachable() {
    val model = LocalModel.current
    val shell = remember(model.revision) { model.core.shell() }
    val busy = shell.net is Net.Connecting
    val gate = LocalGate.current
    Column(
        Modifier
            .fillMaxSize()
            .background(P.canvas)
            .safeBars()
            .verticalScroll(rememberScrollState())
            .padding(start = 20.dp, end = 20.dp, bottom = 24.dp),
    ) {
        Column(
            Modifier.fillMaxWidth().padding(start = 8.dp, end = 8.dp, top = 40.dp, bottom = 28.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Logo(Modifier.size(104.dp, 87.dp), dim = true)
            Spacer(height = 20.dp)
            T("Can’t reach your server", 26f, weight = FontWeight.SemiBold, line = 1.25f, track = -.02f, align = TextAlign.Center)
            Spacer(height = 8.dp)
            val text = androidx.compose.ui.text.buildAnnotatedString {
                append("Pluto couldn’t connect to ")
                pushStyle(androidx.compose.ui.text.SpanStyle(fontFamily = GeistMono, color = P.text))
                append(shell.host)
                pop()
                append(if (shell.noNetwork) ": this phone is offline. Pluto reconnects on its own." else ". It keeps trying.")
            }
            androidx.compose.foundation.text.BasicText(
                text,
                Modifier.widthIn(max = ch(30, 16f)),
                style = style(16f, color = P.muted2).copy(textAlign = TextAlign.Center),
            )
            // What the connection answered, for telling the causes apart.
            if (!busy) shell.error?.let { cause ->
                T(cause, 12.5f, P.muted, mono = true, align = TextAlign.Center, modifier = Modifier.padding(top = 10.dp))
            }
        }
        LocalNetworkNotice(shell.host) { model.core.retry() }
        val shape = RoundedCornerShape(24.dp)
        Column(Modifier.padding(top = 8.dp).fillMaxWidth().card(P.surface, shape).padding(vertical = 4.dp)) {
            Check("server", "The Pluto server runs on the computer", "systemctl --user status pluto-server")
            Check("globe", "This phone is on the same Wi-Fi as the computer")
            Check("shield", "NymVPN lets local network traffic through on both devices")
        }
        Btn(
            if (busy) "Connecting…" else "Try again",
            Modifier.fillMaxWidth().padding(top = 16.dp),
            tone = Tone.Primary,
            enabled = !busy,
            height = 56.dp,
            fontSize = 17f,
            icon = if (busy) "loader-circle" else null,
            spin = busy,
        ) { gate.connect(shell.host) { model.core.retry() } }
        Btn(
            "Change server",
            Modifier.fillMaxWidth().padding(top = 10.dp),
            tone = Tone.Ghost,
            height = 56.dp,
            fontSize = 17f,
        ) { model.nav.disconnect() }
    }
}

@Composable
private fun Check(icon: String, text: String, detail: String? = null) {
    Row(Modifier.padding(horizontal = 18.dp, vertical = 12.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Icon(icon, P.accent, Modifier.padding(top = 1.dp), size = 20.dp)
        Column {
            T(text, 15f, P.muted2)
            if (detail != null) T(detail, 12.5f, P.muted, mono = true, modifier = Modifier.padding(top = 2.dp))
        }
    }
}

// Android 17 keeps the app off the home network until it is allowed
// (LocalNetwork.kt): when that is why, this says so and asks again, or
// points to the app's settings once Android stopped asking.
@Composable
fun LocalNetworkNotice(server: String, onAllowed: () -> Unit = {}) {
    val context = androidx.compose.ui.platform.LocalContext.current
    val gate = LocalGate.current
    // Read again when the app comes back from its settings.
    var resumed by remember { mutableStateOf(0) }
    androidx.lifecycle.compose.LifecycleEventEffect(androidx.lifecycle.Lifecycle.Event.ON_RESUME) { resumed++ }
    val missing = remember(server, resumed) { LocalNetwork.missing(context, server) }
    if (!missing) return
    val shape = RoundedCornerShape(16.dp)
    Column(
        Modifier
            .padding(top = 12.dp)
            .fillMaxWidth()
            .card(P.warning.copy(alpha = .08f), shape, P.warning.copy(alpha = .28f))
            .padding(horizontal = 16.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Icon("triangle-alert", P.warning, Modifier.padding(top = 1.dp), size = 18.dp)
            T(
                "Android keeps Pluto off your home network until you allow it (Nearby devices).",
                14f,
                P.warning,
            )
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Btn("Allow", height = 40.dp, fontSize = 14f, tone = Tone.Primary) {
                gate.connect(server) {
                    resumed++
                    if (!LocalNetwork.missing(context, server)) onAllowed()
                }
            }
            Btn("Open settings", height = 40.dp, fontSize = 14f) { LocalNetwork.openSettings(context) }
        }
    }
}
