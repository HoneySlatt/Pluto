package app.pluto.mobile.ui

// What an agent asks beside its approvals and questions (the core's
// asks.rs): a secret to type, or to link a machine, move the thread or send
// a report. A secret's field is masked and never saved with the screen; the
// core keeps what is typed until the request ends. Also the texts of an
// approval, in which nothing goes unseen.

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import app.pluto.core.ApprovalRow
import app.pluto.core.RequestCard
import app.pluto.core.SecretCard
import app.pluto.core.SecretField
import app.pluto.core.SecretPage
import app.pluto.core.TextPart
import app.pluto.mobile.LocalModel

/// A text of a card, on its margins.
val CardText = Modifier.padding(start = 16.dp, end = 16.dp, bottom = 12.dp)

/// What a card asks for, or why it waits.
@Composable
fun CardNote(text: String, color: Color = P.muted) {
    T(text, 13f, color, modifier = CardText)
}

/// The buttons at the end of a card, dimmed while offline.
@Composable
private fun CardActions(online: Boolean, content: @Composable RowScope.() -> Unit) {
    Row(
        Modifier.padding(start = 12.dp, end = 12.dp, bottom = 12.dp).fillMaxWidth().alpha(if (online) 1f else .45f),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        content = content,
    )
}

// A text to approve: the names of characters that would not show stand out,
// on the warning's colours.
@Composable
fun ExactText(parts: List<TextPart>, size: Float, color: Color = P.text, mono: Boolean = false, modifier: Modifier = Modifier) {
    val named = SpanStyle(color = P.warning, background = P.warning.copy(alpha = .16f))
    val text = buildAnnotatedString {
        for (part in parts) if (part.named) withStyle(named) { append(part.text) } else append(part.text)
    }
    BasicText(text, modifier, style = style(size, color = color, mono = mono))
}

/// What would run, wrapped: a line that scrolled aside would hide its end.
@Composable
fun ApprovedCode(content: @Composable () -> Unit) {
    Box(
        Modifier
            .padding(start = 16.dp, end = 16.dp, bottom = 14.dp)
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(P.chip)
            .padding(horizontal = 14.dp, vertical = 12.dp),
    ) { content() }
}

/// What a push would run: its branch, then each hook.
@Composable
fun HookRows(rows: List<ApprovalRow>) {
    ApprovedCode {
        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            for (row in rows) Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                T(row.label, 13f, P.muted, modifier = Modifier.width(104.dp))
                ExactText(row.text, 13f, mono = row.code, modifier = Modifier.weight(1f))
            }
        }
    }
}

@Composable
fun SecretCardView(thread: String, card: SecretCard, online: Boolean, ready: Boolean) {
    val core = LocalModel.current.core
    val enabled = online && !card.busy
    val taps = enabled && ready
    AskCard(P.info, "lock", card.label) {
        card.reason?.let { T(it, 15f, P.muted2, modifier = CardText) }
        card.page?.let { PageLink(it, ready) }
        for ((index, field) in card.fields.withIndex()) {
            SecretInput(thread, card, field, enabled, last = index == card.fields.lastIndex)
        }
        card.unreadable?.let { T(it, 14f, P.muted, modifier = CardText) }
        card.error?.let { T(it, 14f, P.error, modifier = CardText) }
        Row(CardText, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Icon("shield-check", P.muted, Modifier.padding(top = 2.dp), size = 16.dp)
            T(card.privacy, 13f, P.muted)
        }
        CardActions(online) {
            Btn("Decline", Modifier.weight(1f), enabled = taps) { core.answerSecret(thread, card.id, false) }
            if (card.fields.isNotEmpty()) {
                Btn(
                    "Save securely",
                    Modifier.weight(1f),
                    tone = Tone.Primary,
                    enabled = taps && card.ready,
                ) { core.answerSecret(thread, card.id, true) }
            }
        }
    }
}

// One value. The field shows its own text and the core follows it; `remember`
// alone, so that Android never writes it with the screen's state.
@Composable
private fun SecretInput(thread: String, card: SecretCard, field: SecretField, enabled: Boolean, last: Boolean) {
    val core = LocalModel.current.core
    val clipboard = LocalClipboardManager.current
    var value by remember(card.id, field.key) { mutableStateOf("") }
    // What was typed before the card left the screen, and nothing once saved.
    LaunchedEffect(card.id, field.key, card.busy) { value = core.typedSecret(card.id, field.key) }
    val type = { text: String ->
        value = text
        core.typeSecret(thread, card.id, field.key, text)
    }
    Column(Modifier.padding(start = 12.dp, end = 12.dp, bottom = 12.dp).alpha(if (enabled) 1f else .45f)) {
        field.label?.let { FieldLabel(it) }
        Inbox(
            value,
            type,
            mono = true,
            hidden = field.masked,
            hint = field.placeholder,
            enabled = enabled,
            keyboard = KeyboardOptions(
                capitalization = KeyboardCapitalization.None,
                autoCorrectEnabled = false,
                keyboardType = if (field.masked) KeyboardType.Password else KeyboardType.Text,
                imeAction = if (last) ImeAction.Done else ImeAction.Next,
            ),
        ) {
            FieldButton("clipboard", "Paste") {
                val text = clipboard.getText()?.text?.trim().orEmpty()
                if (text.isEmpty()) core.toast("Nothing to paste") else if (enabled) type(text)
            }
        }
    }
}

// The page a key is made on: where it leads, then its whole address. Only a
// tap opens it.
@Composable
private fun PageLink(page: SecretPage, ready: Boolean) {
    val core = LocalModel.current.core
    val links = LocalUriHandler.current
    Column(
        CardText
            .waiting(ready)
            .heightIn(min = 44.dp)
            .tap(enabled = ready, label = "Open ${page.host}") {
                runCatching { links.openUri(page.href) }.onFailure { core.toast("No app opens this page") }
            },
        verticalArrangement = Arrangement.Center,
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            T(page.host, 15f, P.accentHover)
            Icon("arrow-up-right", P.accentHover, size = 16.dp)
        }
        T(page.href, 12.5f, P.muted, mono = true)
    }
}

@Composable
fun RequestCardView(thread: String, card: RequestCard, online: Boolean, ready: Boolean) {
    val core = LocalModel.current.core
    val taps = online && !card.busy && ready
    AskCard(P.info, "message-circle-question-mark", card.title) {
        CardNote(card.asks)
        if (card.text.isNotEmpty()) T(card.text, 15f, P.muted2, modifier = CardText)
        card.conversation?.let { hint ->
            Row(CardText, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Column(Modifier.weight(1f)) {
                    T("Include the conversation", 15f)
                    T(hint, 13f, P.muted)
                }
                Box(Modifier.waiting(ready)) {
                    Toggle(card.withConversation, "Include the conversation", !card.busy && ready) { core.includeConversation(card.id, it) }
                }
            }
        }
        for (row in card.rows) Column(CardText) {
            T(row.label, 13f, P.muted)
            T(row.text, 15f)
        }
        card.outline?.let { Outline(thread, card, it) }
        card.limit?.let { T(it, 14f, P.muted, modifier = CardText) }
        card.error?.let { T(it, 14f, P.error, modifier = CardText) }
        CardActions(online) {
            Btn(card.decline, Modifier.weight(1f), enabled = taps) { core.answerRequest(thread, card.id, false) }
            if (card.canSend) {
                Btn("Send", Modifier.weight(1f), tone = Tone.Primary, enabled = taps) {
                    core.answerRequest(thread, card.id, true)
                }
            }
        }
    }
}

// What a report says of the conversation, unfolded to read all of it.
@Composable
private fun Outline(thread: String, card: RequestCard, summary: String) {
    val model = LocalModel.current
    var open by remember(card.id) { mutableStateOf(false) }
    Row(
        CardText.fillMaxWidth().heightIn(min = 44.dp).tap(label = if (open) "Fold the outline" else "Show the outline") { open = !open },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Icon("chevron-right", P.muted, Modifier.rotate(if (open) 90f else 0f), size = 16.dp)
        T(summary, 13f, P.muted)
    }
    if (!open) return
    // Read again at each change: it shows what would be sent now.
    val entries = remember(model.revision, card.id) { model.core.requestOutline(thread, card.id) }
    ApprovedCode {
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            for (entry in entries) {
                T(entry.line, 12.5f, P.muted, mono = true)
                entry.text?.let { T(it, 12.5f, mono = true) }
            }
        }
    }
}
