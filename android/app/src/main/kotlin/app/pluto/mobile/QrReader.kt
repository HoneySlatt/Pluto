package app.pluto.mobile

// Reads a QR code off a camera's picture with ZXing. Nothing of the picture
// is kept, and what the code says goes to the caller alone.

import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.LuminanceSource
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.ReaderException
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader

class QrReader {
    private val reader = QRCodeReader()

    // More rows of the picture searched, for a code that is small in it.
    private val hints = mapOf(DecodeHintType.TRY_HARDER to true)

    // What the code in the picture says, in any direction; null without one
    // that reads. `luminance` is a byte of brightness for each pixel, in rows
    // that start `stride` bytes apart: a camera pads them, but for the last.
    fun read(luminance: ByteArray, stride: Int, width: Int, height: Int): String? {
        if (width <= 0 || height <= 0 || stride < width) return null
        if (luminance.size.toLong() < stride.toLong() * (height - 1) + width) return null
        val picture = PlanarYUVLuminanceSource(luminance, stride, height, 0, 0, width, height, false)
        // `t3 pair` prints its code light on dark in a dark terminal.
        return decode(picture) ?: decode(picture.invert())
    }

    private fun decode(picture: LuminanceSource): String? = try {
        reader.decode(BinaryBitmap(HybridBinarizer(picture)), hints).text
    } catch (_: ReaderException) {
        null
    } catch (_: RuntimeException) {
        // ZXing indexes past its arrays on some pictures that only look like
        // a code: they hold none either.
        null
    }
}
