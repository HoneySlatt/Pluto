package app.pluto.mobile

// The scanner of pairing codes: when it asks Android for the camera, when the
// camera runs, and what becomes of the codes it reads. The camera runs only
// while the scanner is on screen and has read no pairing code yet. Everything
// here runs on the main thread; `Lens.kt` is Android's side.

interface Camera {
    // Whether the phone has one.
    fun present(): Boolean

    // Gives each code it sees until `stop`, the same one again for as long as
    // it sees it. `failed` when the camera does not open, or gives up.
    fun start(read: (String) -> Unit, failed: () -> Unit)

    fun stop()
}

// What the scanner shows.
sealed interface Scan {
    // Android's question is up.
    data object Asking : Scan

    // Android keeps the camera from Pluto.
    data object Refused : Scan

    // The phone has none, or it does not open.
    data object NoCamera : Scan

    // The camera's picture, and why the last code read is not one to pair with.
    data class Looking(val wrong: String? = null) : Scan
}

// `ask` puts Android's question, answered through `answered`. `accept` takes
// what a code says: null once it is one to pair with, else why it is not.
class Scanner(
    private val camera: Camera,
    private val ask: () -> Unit,
    private val accept: (String) -> String?,
    private val show: (Scan) -> Unit,
) {
    private var visible = false
    private var asked = false
    private var asking = false
    private var looking = false
    private var done = false

    // The scanner is on screen, and may use the camera or not: Android's
    // settings change that while it is away.
    fun shown(allowed: Boolean) {
        visible = true
        when {
            !camera.present() -> show(Scan.NoCamera)
            allowed -> look()
            asking -> {}
            // Once by itself; then `askAgain`, or it would come back for ever.
            asked -> show(Scan.Refused)
            else -> askAgain()
        }
    }

    fun hidden() {
        visible = false
        stop()
    }

    fun askAgain() {
        if (asking || done) return
        asked = true
        asking = true
        show(Scan.Asking)
        ask()
    }

    fun answered(allowed: Boolean) {
        asking = false
        if (!allowed) show(Scan.Refused) else if (visible) look()
    }

    fun close() {
        done = true
        stop()
    }

    private fun look() {
        if (looking || done) return
        looking = true
        show(Scan.Looking())
        camera.start(::read, ::failed)
    }

    private fun failed() {
        if (!looking) return
        stop()
        show(Scan.NoCamera)
    }

    private fun read(text: String) {
        // A picture that was on its way when the camera stopped.
        if (!looking) return
        val wrong = accept(text)
        if (wrong == null) close() else show(Scan.Looking(wrong))
    }

    private fun stop() {
        if (!looking) return
        looking = false
        camera.stop()
    }
}
