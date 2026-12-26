package app.pluto.mobile.ui

// What waits for you, over Chat and Code (the core's `waiting.rs`): an approval, a question, a
// secret, a limit, one row each, above the draft and the drawer's lists. A tap opens it where it is
// asked. Nothing waits: it takes no room.

import androidx.compose.foundation.background
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import app.pluto.core.WaitKind
import app.pluto.core.WaitingRow
import app.pluto.mobile.LocalModel
import kotlinx.coroutines.delay

// The rows as they are at `revision`. While there is one, `shown` with the app on screen, the time
// since goes on.
@Composable
fun rememberWaiting(revision: Int, shown: Boolean = true): List<WaitingRow> {
    val core = LocalModel.current.core
    var minute by remember { mutableIntStateOf(0) }
    val rows = remember(revision, minute) { core.waiting() }
    val owner = LocalLifecycleOwner.current
    val ticks = shown && rows.isNotEmpty()
    LaunchedEffect(ticks, owner) {
        if (ticks) owner.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                delay(30_000)
                minute++
            }
        }
    }
    return rows
}

@Composable
fun WaitingTitle(count: Int) {
    T(
        if (count == 1) "1 thing waits for you" else "$count things wait for you",
        15f,
        P.muted,
        FontWeight.Medium,
        Modifier.padding(start = 22.dp, end = 22.dp, top = 16.dp, bottom = 8.dp),
    )
}

@Composable
fun Waiting(row: WaitingRow) {
    val model = LocalModel.current
    val tone = when (row.kind) {
        WaitKind.APPROVAL -> P.warning
        WaitKind.ANSWER -> P.info
        WaitKind.LIMIT -> P.muted
    }
    val interaction = remember { MutableInteractionSource() }
    Row(
        Modifier
            .fillMaxWidth()
            .pressRow(interaction)
            .tap(interaction = interaction) {
                // Open already, it goes to its end, where it is asked.
                model.follow(row.thread)
                model.nav.openThread(row.thread)
            }
            .padding(start = 22.dp, end = 22.dp, top = 12.dp, bottom = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        // The words say it all.
        Box(Modifier.size(48.dp).clearAndSetSemantics {}) {
            Box(
                Modifier.size(48.dp).clip(CircleShape).background(tone.copy(alpha = .1f)),
                contentAlignment = Alignment.Center,
            ) {
                val project = row.project
                if (project != null) ProjectBadge(project, BadgeAttention) else Icon("message-square", tone)
            }
            Box(
                Modifier
                    .align(Alignment.BottomEnd)
                    .size(18.dp)
                    .clip(CircleShape)
                    .background(P.sidebar)
                    .padding(2.dp)
                    .clip(CircleShape)
                    .background(tone),
                contentAlignment = Alignment.Center,
            ) { T(if (row.kind == WaitKind.ANSWER) "?" else "!", 11f, P.accentFg, FontWeight.Bold, line = 1f, align = TextAlign.Center) }
        }
        Column(Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                T(row.asks, 17f, weight = FontWeight.Medium, line = 1.35f, lines = 2, modifier = Modifier.weight(1f))
                T(row.since, 13f, tone, FontWeight.Medium, lines = 1)
            }
            val subagent = row.subagent
            T(
                if (subagent != null) "${row.title} · $subagent" else row.title,
                15f,
                P.muted2,
                lines = 1,
                modifier = Modifier.padding(top = 2.dp),
            )
        }
    }
}
