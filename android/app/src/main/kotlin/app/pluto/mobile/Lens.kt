package app.pluto.mobile

// The phone's camera, through CameraX: its picture for the screen, and each
// picture's brightness for the QR reader. A picture stays in memory for as
// long as it is read, then the next one takes its place.

import android.content.Context
import android.content.pm.PackageManager
import android.util.Size
import androidx.camera.core.CameraSelector
import androidx.camera.core.CameraState
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.core.SurfaceRequest
import androidx.camera.core.resolutionselector.AspectRatioStrategy
import androidx.camera.core.resolutionselector.ResolutionSelector
import androidx.camera.core.resolutionselector.ResolutionStrategy
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.core.content.ContextCompat
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LiveData
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

// `picture` is told where the camera wants to draw; null once it stopped.
class Lens(
    private val context: Context,
    private val owner: LifecycleOwner,
    private val picture: (SurfaceRequest?) -> Unit,
) : Camera {
    private val main = ContextCompat.getMainExecutor(context)

    // Counts the starts and the stops: what an earlier start still sends is
    // for nobody.
    private var turn = 0
    private var provider: ProcessCameraProvider? = null
    private var worker: ExecutorService? = null
    private var state: LiveData<CameraState>? = null

    override fun present() = context.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY)

    override fun start(read: (String) -> Unit, failed: () -> Unit) {
        val mine = ++turn
        val coming = ProcessCameraProvider.getInstance(context)
        coming.addListener({
            if (mine == turn) runCatching { open(coming.get(), mine, read, failed) }.onFailure { failed() }
        }, main)
    }

    override fun stop() {
        turn++
        state?.removeObservers(owner)
        state = null
        provider?.unbindAll()
        provider = null
        worker?.shutdown()
        worker = null
        picture(null)
    }

    private fun open(camera: ProcessCameraProvider, mine: Int, read: (String) -> Unit, failed: () -> Unit) {
        provider = camera
        val worker = Executors.newSingleThreadExecutor().also { worker = it }
        // 1920x1080: a pairing code 5 cm wide has 3 to 4 pixels to a module
        // at 40 cm, which `QrReader` needs (QrReaderTest.kt).
        val sizes = ResolutionSelector.Builder()
            .setAspectRatioStrategy(AspectRatioStrategy.RATIO_16_9_FALLBACK_AUTO_STRATEGY)
            .setResolutionStrategy(
                ResolutionStrategy(Size(1920, 1080), ResolutionStrategy.FALLBACK_RULE_CLOSEST_LOWER_THEN_HIGHER),
            )
            .build()
        val preview = Preview.Builder().setResolutionSelector(sizes).build()
        preview.setSurfaceProvider { request -> if (mine == turn) picture(request) else request.willNotProvideSurface() }
        // The latest picture only: reading one takes longer than the next
        // takes to come.
        val analysis = ImageAnalysis.Builder()
            .setResolutionSelector(sizes)
            .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
            .build()
        val frames = Frames()
        analysis.setAnalyzer(worker) { frame ->
            val text = frame.use(frames::read)
            if (text != null) main.execute { if (mine == turn) read(text) }
        }
        val back = CameraSelector.DEFAULT_BACK_CAMERA
        // Any other: a tablet with one in front, one on a cable.
        val lens = if (camera.hasCamera(back)) back else CameraSelector.Builder().build()
        val state = camera.bindToLifecycle(owner, lens, preview, analysis).cameraInfo.cameraState
        this.state = state
        // CameraX tries again by itself after the errors that pass, such as
        // another app that holds the camera.
        state.observe(owner) { if (it.error?.type == CameraState.ErrorType.CRITICAL) failed() }
    }

    // One buffer for all the pictures, on the worker's thread alone.
    private class Frames {
        private val reader = QrReader()
        private var luminance = ByteArray(0)

        fun read(frame: ImageProxy): String? {
            // The brightness, whose pixels are one byte each in this format.
            val plane = frame.planes[0]
            val size = plane.buffer.remaining()
            if (luminance.size != size) luminance = ByteArray(size)
            plane.buffer.get(luminance)
            return reader.read(luminance, plane.rowStride, frame.width, frame.height)
        }
    }
}
