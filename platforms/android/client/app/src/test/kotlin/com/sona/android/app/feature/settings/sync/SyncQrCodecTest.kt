package com.sona.android.app.feature.settings.sync

import com.google.zxing.BarcodeFormat
import com.google.zxing.EncodeHintType
import com.google.zxing.qrcode.QRCodeWriter
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SyncQrCodecTest {
    private val realisticToken = buildString {
        append("sonasync://v3?data=")
        val alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"
        repeat(880) { idx ->
            append(alphabet[(idx * 7 + 13) % alphabet.length])
        }
    }

    @Test
    fun `round trips realistic v3 pairing token via SyncQrCodec`() {
        val matrix = encodeQrMatrix(realisticToken)
        assertNotNull(matrix)
        val (sizePx, pixels) = renderQrPixels(matrix!!, minSizePx = 512)
        assertTrue(sizePx >= 512)

        assertEquals(realisticToken, decodeQrFromArgbPixels(pixels, sizePx, sizePx))
    }

    @Test
    fun `decodes tightly cropped QR with zero quiet zone`() {
        val matrix = encodeQrMatrix(realisticToken, margin = 0, errorCorrectionLevel = ErrorCorrectionLevel.M)!!
        val (sizePx, pixels) = renderQrPixels(matrix, minSizePx = 320)

        assertEquals(realisticToken, decodeQrFromArgbPixels(pixels, sizePx, sizePx))
    }

    @Test
    fun `decodes legacy small 200x200 QR bitmap`() {
        val hints = mapOf(
            EncodeHintType.MARGIN to 2,
            EncodeHintType.ERROR_CORRECTION to ErrorCorrectionLevel.M,
        )
        val matrix = QRCodeWriter().encode(realisticToken, BarcodeFormat.QR_CODE, 200, 200, hints)
        val pixels = IntArray(200 * 200) { idx ->
            val x = idx % 200
            val y = idx / 200
            if (matrix.get(x, y)) 0xFF000000.toInt() else 0xFFFFFFFF.toInt()
        }

        assertEquals(realisticToken, decodeQrFromArgbPixels(pixels, 200, 200))
    }

    @Test
    fun `decodes QR embedded inside large 2560x1440 screenshot`() {
        val matrix = encodeQrMatrix(realisticToken, margin = 4, errorCorrectionLevel = ErrorCorrectionLevel.L)!!
        val (qrSize, qrPixels) = renderQrPixels(matrix, minSizePx = 420)
        val screenW = 2560
        val screenH = 1440
        val screen = IntArray(screenW * screenH) { 0xFF202226.toInt() }

        val startX = (screenW - qrSize) / 2
        val startY = (screenH - qrSize) / 2
        for (row in 0 until qrSize) {
            System.arraycopy(qrPixels, row * qrSize, screen, (startY + row) * screenW + startX, qrSize)
        }

        assertEquals(realisticToken, decodeQrFromArgbPixels(screen, screenW, screenH))
    }

    @Test
    fun `decodes transparent-background QR PNG pixels`() {
        val matrix = encodeQrMatrix(realisticToken)!!
        val (sizePx, pixels) = renderQrPixels(matrix, minSizePx = 512)
        val transparentPixels = IntArray(pixels.size) { idx ->
            if (pixels[idx] == 0xFFFFFFFF.toInt()) 0x00000000 else pixels[idx]
        }

        assertEquals(realisticToken, decodeQrFromArgbPixels(transparentPixels, sizePx, sizePx))
    }

    @Test
    fun `decodes inverted QR pixels`() {
        val matrix = encodeQrMatrix(realisticToken)!!
        val (sizePx, pixels) = renderQrPixels(matrix, minSizePx = 512)
        val invertedPixels = IntArray(pixels.size) { idx ->
            if (pixels[idx] == 0xFF000000.toInt()) 0xFFFFFFFF.toInt() else 0xFF000000.toInt()
        }

        assertEquals(realisticToken, decodeQrFromArgbPixels(invertedPixels, sizePx, sizePx))
    }

    @Test
    fun `decodes centered dense v3 QR from 1920x1080 YUV luminance buffer with rowStride padding`() {
        val matrix = encodeQrMatrix(realisticToken)!!
        val (qrSize, qrPixels) = renderQrPixels(matrix, minSizePx = 540)
        val frameW = 1920
        val frameH = 1080
        val rowStride = 2048
        val rawPlane = ByteArray(rowStride * frameH) { 0x40.toByte() }

        val startX = (frameW - qrSize) / 2
        val startY = (frameH - qrSize) / 2
        for (row in 0 until qrSize) {
            val dstRow = (startY + row) * rowStride + startX
            for (col in 0 until qrSize) {
                val argb = qrPixels[row * qrSize + col]
                val lum = if (argb == 0xFF000000.toInt()) 0x10 else 0xEB
                rawPlane[dstRow + col] = lum.toByte()
            }
        }

        val compactY = ByteArray(frameW * frameH)
        for (row in 0 until frameH) {
            System.arraycopy(rawPlane, row * rowStride, compactY, row * frameW, frameW)
        }

        assertEquals(realisticToken, decodeQrFromYuvLuminance(compactY, frameW, frameH))
    }
}
