package app.pluto.mobile

// The wait before the core tries a lost server again (`retries.rs`). The
// handler's clock stops while the phone sleeps: alone, five minutes would
// last hours in a pocket. A long wait also sets an alarm, whose clock goes
// on; the first of the two ends the wait. The alarm is inexact and never
// wakes the phone: past its time, it rings the next time the phone is awake.

import android.app.AlarmManager
import android.content.Context
import android.os.Handler
import android.os.Looper
import android.os.SystemClock

class RetryTimer(context: Context, private val over: () -> Unit) {
    private val alarms = context.getSystemService(AlarmManager::class.java)
    private val main = Handler(Looper.getMainLooper())
    private val end = Runnable { finish() }
    private val alarm = AlarmManager.OnAlarmListener { finish() }

    // Waits `delay` milliseconds, in place of the wait before.
    fun plan(delay: Long) {
        cancel()
        main.postDelayed(end, delay)
        if (delay >= LONG) {
            alarms.set(AlarmManager.ELAPSED_REALTIME, SystemClock.elapsedRealtime() + delay, "pluto-retry", alarm, main)
        }
    }

    private fun finish() {
        cancel()
        over()
    }

    private fun cancel() {
        main.removeCallbacks(end)
        alarms.cancel(alarm)
    }

    private companion object {
        // Android rounds a nearer alarm up.
        const val LONG = 10_000L
    }
}
