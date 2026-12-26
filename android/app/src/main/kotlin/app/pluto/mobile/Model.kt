package app.pluto.mobile

// The interface's handle on the core: the Rust session (frozen/crates/pluto-ffi)
// tells it something changed, and every screen reading `revision` reads
// its data again. Changes coalesce to one per frame on the main thread.

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.text.format.DateFormat
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import app.pluto.core.Core
import app.pluto.core.Listener
import java.util.concurrent.atomic.AtomicBoolean

class Model(context: Context) {
    private val app = context.applicationContext

    var revision by mutableIntStateOf(0)
        private set

    private val main = Handler(Looper.getMainLooper())
    private val posted = AtomicBoolean(false)

    init {
        // The core's TLS (rustls) reads the system's root certificates from
        // SSL_CERT_DIR: Android's own stores, for https servers.
        val roots = listOf("/apex/com.android.conscrypt/cacerts", "/system/etc/security/cacerts")
            .filter { java.io.File(it).isDirectory }
        if (roots.isNotEmpty()) android.system.Os.setenv("SSL_CERT_DIR", roots.joinToString(":"), true)
    }

    val core: Core = Core(
        context.filesDir.absolutePath,
        DateFormat.is24HourFormat(context),
        object : Listener {
            override fun changed() {
                if (posted.compareAndSet(false, true)) {
                    main.post {
                        posted.set(false)
                        revision++
                        // Away from the screen, a thread's news become
                        // notifications (empty in the foreground).
                        Notifications.post(app, core.takeNotices())
                        core.takeRetryWait()?.let { retry.plan(it.toLong()) }
                        core.takeNoticeTimer()?.let { timer ->
                            val delay = timer.delay
                            if (delay == null) ends.cancel() else ends.plan(delay.toLong())
                        }
                    }
                }
            }
        },
    )

    private val retry = CoreTimer(app, "pluto-retry", wakes = false) { core.tryAgain() }

    // A thread whose end waited a little to be told. It is posted here, not at
    // the next change: the phone may sleep again as soon as its alarm is over.
    private val ends = CoreTimer(app, "pluto-notice", wakes = true) {
        core.tellEnds()
        Notifications.post(app, core.takeNotices())
    }
    val network = NetworkWatch(SystemNetwork(app)) { core.setNetwork(it) }

    val secret = Secret(context)
    val nav = Nav(this)
    val notices = TopNotices()

    // The composers' texts by key (`chat`, `code` or a thread id). The core
    // keeps them on the disk: a second after the last key, when a message
    // leaves, and when the app does, for Android may stop it from then on.
    val texts = mutableStateMapOf<String, String>().apply { putAll(core.keptTexts()) }
    private val keep = Runnable { core.keepTexts(texts.toMap()) }

    fun type(key: String, text: String) {
        texts[key] = text
        main.removeCallbacks(keep)
        main.postDelayed(keep, 1_000)
    }

    fun sent(key: String) {
        texts.remove(key)
        keepTexts()
    }

    fun keepTexts() {
        main.removeCallbacks(keep)
        keep.run()
    }

    // The thread a message was just sent to, and which message of this run
    // of the app it was: its timeline goes to the end.
    var follow by mutableStateOf<Pair<String, Int>?>(null)
        private set

    fun follow(thread: String) {
        follow = thread to (follow?.second ?: 0) + 1
    }

    // The image shown full screen, over everything.
    var viewer by mutableStateOf<Viewed?>(null)
}

// An image to show full screen: its bitmap, and its bytes as they came
// (saving keeps them as they are) with its name.
class Viewed(
    val bitmap: androidx.compose.ui.graphics.ImageBitmap,
    val bytes: ByteArray,
    val name: String,
)
