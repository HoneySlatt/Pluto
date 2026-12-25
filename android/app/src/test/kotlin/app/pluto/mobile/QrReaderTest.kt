package app.pluto.mobile

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.Random
import kotlin.math.cos
import kotlin.math.sin

// Pictures as a phone's camera takes them of codes that the desktop's own
// generator drew: `frozen/src/ui/qr_code.rs` checks the files it reads here.
class QrReaderTest {
    private class Code(name: String) {
        private val rows = QrReaderTest::class.java.getResource("/$name.txt")!!.readText().trim().lines()

        // The margin that the desktop draws around the modules.
        val across = rows.size + 2 * MARGIN

        fun dark(x: Int, y: Int) = rows.getOrNull(y - MARGIN)?.getOrNull(x - MARGIN) == '#'
    }

    private class Picture(val width: Int, val height: Int, val stride: Int, val luminance: ByteArray) {
        fun read() = QrReader().read(luminance, stride, width, height)

        fun changed(change: (Int, Int, Int) -> Int): Picture {
            val copy = luminance.copyOf()
            for (y in 0 until height) for (x in 0 until width) {
                val at = y * stride + x
                copy[at] = change(x, y, luminance[at].toInt() and 0xff).coerceIn(0, 255).toByte()
            }
            return Picture(width, height, stride, copy)
        }

        fun inverted() = changed { _, _, light -> 255 - light }

        // The mean of the pixels within `radius`.
        fun blurred(radius: Int): Picture = changed { x, y, _ ->
            var sum = 0
            var count = 0
            for (v in maxOf(0, y - radius)..minOf(height - 1, y + radius)) {
                for (u in maxOf(0, x - radius)..minOf(width - 1, x + radius)) {
                    sum += luminance[v * stride + u].toInt() and 0xff
                    count++
                }
            }
            sum / count
        }

        fun noisy(most: Int): Picture {
            val random = Random(7)
            return changed { _, _, light -> light + random.nextInt(2 * most + 1) - most }
        }
    }

    // `code` in the middle of a dark screen, `module` pixels to a module,
    // turned by `turn` degrees and seen from the side by `slant`: its far
    // edge is that much smaller. Each pixel is the mean of 16 points of it.
    private fun picture(
        code: Code,
        module: Double,
        turn: Double = 0.0,
        slant: Double = 0.0,
        width: Int = 1280,
        height: Int = 720,
    ): Picture {
        val stride = width + 32
        // A camera leaves out the end of the last row's padding.
        val luminance = ByteArray(stride * (height - 1) + width) { 90 }
        val (sine, cosine) = sin(Math.toRadians(turn)) to cos(Math.toRadians(turn))
        val side = code.across * module
        for (y in 0 until height) for (x in 0 until width) {
            var light = 0
            for (part in 0 until 16) {
                val u = x + (part % 4 + .5) / 4 - width / 2.0
                val v = y + (part / 4 + .5) / 4 - height / 2.0
                val depth = 1 + slant * u / side
                val column = ((u * cosine + v * sine) / depth / module + code.across / 2.0)
                val row = ((v * cosine - u * sine) / depth / module + code.across / 2.0)
                val within = column >= 0 && row >= 0 && column < code.across && row < code.across
                light += if (!within) 40 else if (code.dark(column.toInt(), row.toInt())) 25 else 230
            }
            luminance[y * stride + x] = (light / 16).toByte()
        }
        return Picture(width, height, stride, luminance)
    }

    private val pairing = Code("pairing-code")
    private val largest = Code("largest-code")

    @Test
    fun theDesktopsCodeIsReadAsItDrewIt() {
        assertEquals(LINK, picture(pairing, 8.0).read())
        assertEquals(LONG, picture(largest, 8.0).read())
    }

    // What `SIDE` in `qr_code.rs` counts on: 40 cm away from the smallest
    // screen, in a picture 1920 pixels wide.
    @Test
    fun aCodeIsReadAtArmsLength() {
        assertEquals(LINK, picture(pairing, 3.7, width = 1920, height = 1080).read())
        assertEquals(LONG, picture(largest, 3.2, width = 1920, height = 1080).read())
        // The same a little out of focus, in poor light and held as it comes:
        // most single pictures do, and the camera gives many a second.
        val turns = listOf(0.0, 2.0, 5.0, 11.0, 30.0, 45.0, 90.0, 200.0)
        for ((code, module, text) in listOf(Triple(pairing, 3.7, LINK), Triple(largest, 3.2, LONG))) {
            val seen = turns.mapNotNull { picture(code, module, it, width = 640, height = 480).blurred(1).noisy(8).read() }
            assertTrue("${seen.size}", seen.size >= 7 && seen.all { it == text })
        }
        // Too far: nothing, rather than something else.
        assertNull(picture(pairing, 1.0).read())
    }

    @Test
    fun aTiltedCodeIsRead() {
        for (turn in listOf(7.0, 30.0, 45.0, 90.0, 135.0, 180.0, 270.0, 340.0)) {
            assertEquals("$turn", LINK, picture(pairing, 6.0, turn = turn).read())
        }
        for (slant in listOf(.1, .2, -.2)) {
            assertEquals("$slant", LINK, picture(pairing, 8.0, slant = slant).read())
        }
        assertEquals(LINK, picture(pairing, 7.0, turn = 20.0, slant = .15).blurred(1).read())
    }

    @Test
    fun aBlurredCodeIsRead() {
        // Up to more than a module's width.
        for (radius in 1..4) assertEquals("$radius", LINK, picture(pairing, 8.0).blurred(radius).read())
    }

    // `t3 pair` in a dark terminal.
    @Test
    fun anInvertedCodeIsRead() {
        assertEquals(LINK, picture(pairing, 6.0).inverted().read())
        assertEquals(LINK, picture(pairing, 6.0, turn = 30.0).blurred(1).inverted().read())
    }

    // A code half out of the picture says nothing; one that a finger or a
    // glare hides a little is still whole.
    @Test
    fun aCutCodeIsNotReadAsAnother() {
        val whole = picture(pairing, 8.0)
        val half = whole.changed { x, _, light -> if (x < whole.width / 2) 40 else light }
        assertNull(half.read())
        val left = (whole.width - pairing.across * 8) / 2
        val corner = whole.changed { x, _, light -> if (x < left + (MARGIN + 7) * 8) 40 else light }
        assertNull(corner.read())
        val glare = whole.changed { x, y, light ->
            if (x in 660..700 && y in 380..420) 255 else light
        }
        assertEquals(LINK, glare.read())
    }

    @Test
    fun whatHoldsNoCodeGivesNone() {
        val random = Random(3)
        val noise = ByteArray(640 * 480).also(random::nextBytes)
        assertNull(QrReader().read(noise, 640, 640, 480))
        assertNull(QrReader().read(ByteArray(640 * 480), 640, 640, 480))
        assertNull(QrReader().read(ByteArray(1), 1, 1, 1))
        // Sizes that do not go together.
        assertNull(QrReader().read(ByteArray(0), 0, 0, 0))
        assertNull(QrReader().read(ByteArray(100), 640, 640, 480))
        assertNull(QrReader().read(ByteArray(640 * 480), 320, 640, 480))
        assertNull(QrReader().read(ByteArray(8), Int.MAX_VALUE, Int.MAX_VALUE, Int.MAX_VALUE))
    }

    // Codes damaged at random are read as they were or not at all, and never
    // throw.
    @Test
    fun aDamagedCodeNeverMisleads() {
        val whole = picture(pairing, 4.0, width = 320, height = 240)
        assertNotNull(whole.read())
        var read = 0
        for (seed in 0 until 60) {
            val random = Random(seed.toLong())
            val patches = List(1 + seed / 4) { Triple(random.nextInt(320), random.nextInt(240), random.nextInt(256)) }
            val damaged = whole.changed { x, y, light ->
                patches.lastOrNull { (u, v, _) -> x in u..u + 24 && y in v..v + 24 }?.third ?: light
            }
            damaged.read()?.let {
                assertEquals(LINK, it)
                read++
            }
        }
        assertTrue("$read", read in 1..59)
    }

    private companion object {
        const val MARGIN = 4
        const val LINK = "http://192.168.1.4:3773/pair#token=PAIRCODE7Q2X"
        val LONG = "https://" + "a".repeat(63) + ".example.org/pair#token=PAIRCODE7Q2X"
    }
}
