package app.pluto.mobile

// A wait that the core asks for: before it tries a lost server again
// (`retries.rs`), or tells that a thread finished (`notices.rs`). The
// handler's clock stops while the phone sleeps: alone, five minutes would
// last hours in a pocket. A long wait, or one that wakes the phone, also sets
// an alarm, whose clock goes on; the first of the two ends the wait. The alarm
// is inexact.

import android.app.AlarmManager
import android.content.Context
import android.os.Handler
import android.os.Looper
import android.os.SystemClock

// `name` is what the system calls the alarm. One that `wakes` the phone is for
// what its owner is to hear; another rings the next time the phone is awake.
class CoreTimer(
    context: Context,
    private val name: String,
    private val wakes: Boolean,
    private val over: () -> Unit,
) {
    private val alarms = context.getSystemService(AlarmManager::class.java)
    private val main = Handler(Looper.getMainLooper())
    private val end = Runnable { finish() }
    private val alarm = AlarmManager.OnAlarmListener { finish() }

    // Waits `delay` milliseconds, in place of the wait before.
    fun plan(delay: Long) {
        cancel()
        main.postDelayed(end, delay)
        if (wakes || delay >= LONG) {
            val clock = if (wakes) AlarmManager.ELAPSED_REALTIME_WAKEUP else AlarmManager.ELAPSED_REALTIME
            alarms.set(clock, SystemClock.elapsedRealtime() + delay, name, alarm, main)
        }
    }

    fun cancel() {
        main.removeCallbacks(end)
        alarms.cancel(alarm)
    }

    private fun finish() {
        cancel()
        over()
    }

    private companion object {
        // Android rounds a nearer alarm up: what can wait for the phone to
        // wake does without one.
        const val LONG = 10_000L
    }
}
