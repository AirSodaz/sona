package com.sona.android.app.feature.settings.sync

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Build
import androidx.camera.core.ImageProxy
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.core.graphics.createBitmap
import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.EncodeHintType
import com.google.zxing.LuminanceSource
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.RGBLuminanceSource
import com.google.zxing.common.BitMatrix
import com.google.zxing.common.GlobalHistogramBinarizer
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import com.google.zxing.qrcode.QRCodeWriter
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel

internal val qrDecodeHints: Map<DecodeHintType, Any> = mapOf(
    DecodeHintType.TRY_HARDER to true,
    DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE),
    DecodeHintType.ALSO_INVERTED to true,
)

private const val RGB_BLACK = 0xFF000000.toInt()
private const val RGB_WHITE = 0xFFFFFFFF.toInt()

internal fun encodeQrMatrix(
    content: String,
    margin: Int = 4,
    errorCorrectionLevel: ErrorCorrectionLevel = ErrorCorrectionLevel.L,
): BitMatrix? {
    if (content.isBlank()) return null
    val hints = mapOf(
        EncodeHintType.MARGIN to margin,
        EncodeHintType.ERROR_CORRECTION to errorCorrectionLevel,
    )
    return runCatching {
        QRCodeWriter().encode(content, BarcodeFormat.QR_CODE, 0, 0, hints)
    }.getOrNull()
}

internal fun renderQrPixels(
    matrix: BitMatrix,
    minSizePx: Int = 512,
): Pair<Int, IntArray> {
    val matrixSize = maxOf(matrix.width, matrix.height).coerceAtLeast(1)
    val scale = maxOf(4, (minSizePx + matrixSize - 1) / matrixSize)
    val sizePx = matrixSize * scale
    val pixels = IntArray(sizePx * sizePx) { RGB_WHITE }
    for (my in 0 until matrix.height) {
        val baseY = my * scale
        for (mx in 0 until matrix.width) {
            if (!matrix.get(mx, my)) continue
            val baseX = mx * scale
            for (dy in 0 until scale) {
                val rowStart = (baseY + dy) * sizePx + baseX
                for (dx in 0 until scale) {
                    pixels[rowStart + dx] = RGB_BLACK
                }
            }
        }
    }
    return sizePx to pixels
}

internal fun generateQrImageBitmap(
    content: String,
    minSizePx: Int = 512,
): ImageBitmap? {
    val matrix = encodeQrMatrix(content) ?: return null
    val (sizePx, pixels) = renderQrPixels(matrix, minSizePx)
    val bitmap = createBitmap(sizePx, sizePx)
    bitmap.setPixels(pixels, 0, sizePx, 0, 0, sizePx, sizePx)
    return bitmap.asImageBitmap()
}

internal fun decodeLuminanceSource(
    source: LuminanceSource,
    reader: QRCodeReader = QRCodeReader(),
    tryInverted: Boolean = true,
): String? {
    tryDecode(BinaryBitmap(HybridBinarizer(source)), reader)?.let { return it }
    tryDecode(BinaryBitmap(GlobalHistogramBinarizer(source)), reader)?.let { return it }
    if (tryInverted) {
        val inverted = source.invert()
        tryDecode(BinaryBitmap(HybridBinarizer(inverted)), reader)?.let { return it }
        tryDecode(BinaryBitmap(GlobalHistogramBinarizer(inverted)), reader)?.let { return it }
    }
    return null
}

private fun tryDecode(binaryBitmap: BinaryBitmap, reader: QRCodeReader): String? =
    try {
        reader.decode(binaryBitmap, qrDecodeHints).text?.takeIf { it.isNotBlank() }
    } catch (_: Exception) {
        null
    } finally {
        reader.reset()
    }

internal fun decodeQrFromArgbPixels(
    pixels: IntArray,
    width: Int,
    height: Int,
    reader: QRCodeReader = QRCodeReader(),
): String? {
    if (width <= 0 || height <= 0 || pixels.size < width * height) return null
    val composited = compositeAlphaOnWhite(pixels, width * height)

    decodeLuminanceSource(RGBLuminanceSource(width, height, composited), reader)?.let { return it }

    val margin = maxOf(32, minOf(width, height) / 10)
    val (paddedW, paddedH, padded) = padWhiteArgb(composited, width, height, margin)
    decodeLuminanceSource(RGBLuminanceSource(paddedW, paddedH, padded), reader)?.let { return it }

    if (minOf(width, height) < 720 && maxOf(width, height) <= 1280) {
        val (upW, upH, upscaled) = upscaleNearestArgb(composited, width, height, scale = 2)
        val (upPadW, upPadH, upPadded) = padWhiteArgb(upscaled, upW, upH, margin = 48)
        decodeLuminanceSource(RGBLuminanceSource(upPadW, upPadH, upPadded), reader)?.let { return it }
    }

    if (maxOf(width, height) > 1280) {
        val (downW, downH, downscaled) = downscaleBoxArgb(composited, width, height, maxDimensionPx = 1280)
        decodeLuminanceSource(RGBLuminanceSource(downW, downH, downscaled), reader)?.let { return it }
    }

    for (fraction in floatArrayOf(0.65f, 0.45f)) {
        val (cropW, cropH, cropped) = cropCenterSquareArgb(composited, width, height, fraction)
        if (cropW < 32 || cropH < 32) continue
        val (cPadW, cPadH, cPadded) = padWhiteArgb(cropped, cropW, cropH, margin = 32)
        decodeLuminanceSource(RGBLuminanceSource(cPadW, cPadH, cPadded), reader)?.let { return it }
        if (maxOf(cPadW, cPadH) > 1280) {
            val (cDownW, cDownH, cDown) = downscaleBoxArgb(cPadded, cPadW, cPadH, maxDimensionPx = 1280)
            decodeLuminanceSource(RGBLuminanceSource(cDownW, cDownH, cDown), reader)?.let { return it }
        }
    }

    return null
}

internal fun decodeQrFromYuvLuminance(
    yData: ByteArray,
    width: Int,
    height: Int,
    reader: QRCodeReader = QRCodeReader(),
): String? {
    if (width <= 0 || height <= 0 || yData.size < width * height) return null
    val fullSource = PlanarYUVLuminanceSource(yData, width, height, 0, 0, width, height, false)
    tryDecode(BinaryBitmap(HybridBinarizer(fullSource)), reader)?.let { return it }
    tryDecode(BinaryBitmap(GlobalHistogramBinarizer(fullSource)), reader)?.let { return it }

    val cropSide = (minOf(width, height) * 0.7f).toInt()
    if (cropSide >= 64) {
        val left = (width - cropSide) / 2
        val top = (height - cropSide) / 2
        val centerSource = PlanarYUVLuminanceSource(
            yData,
            width,
            height,
            left,
            top,
            cropSide,
            cropSide,
            false,
        )
        tryDecode(BinaryBitmap(HybridBinarizer(centerSource)), reader)?.let { return it }
        tryDecode(BinaryBitmap(GlobalHistogramBinarizer(centerSource)), reader)?.let { return it }
        tryDecode(BinaryBitmap(HybridBinarizer(centerSource.invert())), reader)?.let { return it }
    }

    tryDecode(BinaryBitmap(HybridBinarizer(fullSource.invert())), reader)?.let { return it }
    return null
}

internal fun decodeQrFromImageProxy(
    imageProxy: ImageProxy,
    reader: QRCodeReader,
): String? {
    val plane = imageProxy.planes.firstOrNull() ?: return null
    val width = imageProxy.width
    val height = imageProxy.height
    if (width <= 0 || height <= 0) return null

    val buffer = plane.buffer
    buffer.rewind()
    val data = ByteArray(buffer.remaining())
    buffer.get(data)
    val rowStride = plane.rowStride
    val pixelStride = plane.pixelStride

    val yData = if (pixelStride == 1 && rowStride == width && data.size >= width * height) {
        data
    } else {
        ByteArray(width * height).also { compact ->
            for (row in 0 until height) {
                val srcRowStart = row * rowStride
                if (pixelStride == 1) {
                    val copyLen = minOf(width, data.size - srcRowStart)
                    if (copyLen > 0) {
                        System.arraycopy(data, srcRowStart, compact, row * width, copyLen)
                    }
                } else {
                    val dstRowStart = row * width
                    for (col in 0 until width) {
                        val idx = srcRowStart + col * pixelStride
                        if (idx >= data.size) break
                        compact[dstRowStart + col] = data[idx]
                    }
                }
            }
        }
    }

    return decodeQrFromYuvLuminance(yData, width, height, reader)
}

internal fun decodeSampledBitmap(
    context: Context,
    uri: Uri,
    maxDimensionPx: Int = 2560,
): Bitmap? {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
        val decoded = runCatching {
            ImageDecoder.decodeBitmap(ImageDecoder.createSource(context.contentResolver, uri)) { decoder, info, _ ->
                val maxDim = maxOf(info.size.width, info.size.height)
                if (maxDim > maxDimensionPx && maxDim > 0) {
                    val scale = maxDimensionPx.toFloat() / maxDim.toFloat()
                    decoder.setTargetSize(
                        (info.size.width * scale).toInt().coerceAtLeast(1),
                        (info.size.height * scale).toInt().coerceAtLeast(1),
                    )
                }
                decoder.isMutableRequired = false
                decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
            }
        }.getOrNull()
        if (decoded != null) return decoded
    }
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    context.contentResolver.openInputStream(uri)?.use { input ->
        BitmapFactory.decodeStream(input, null, bounds)
    } ?: return null
    if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
    var sampleSize = 1
    while (
        bounds.outWidth / sampleSize > maxDimensionPx ||
        bounds.outHeight / sampleSize > maxDimensionPx
    ) {
        sampleSize *= 2
    }
    val decodeOpts = BitmapFactory.Options().apply {
        inSampleSize = sampleSize
        inPreferredConfig = Bitmap.Config.ARGB_8888
    }
    return context.contentResolver.openInputStream(uri)?.use { input ->
        BitmapFactory.decodeStream(input, null, decodeOpts)
    }
}

internal fun decodeQrCodeFromBitmap(bitmap: Bitmap): String? = runCatching {
    val softwareBitmap = if (bitmap.config == Bitmap.Config.ARGB_8888) {
        bitmap
    } else {
        bitmap.copy(Bitmap.Config.ARGB_8888, false)
    }
    try {
        val width = softwareBitmap.width
        val height = softwareBitmap.height
        val pixels = IntArray(width * height)
        softwareBitmap.getPixels(pixels, 0, width, 0, 0, width, height)
        decodeQrFromArgbPixels(pixels, width, height)
    } finally {
        if (softwareBitmap !== bitmap && !softwareBitmap.isRecycled) {
            softwareBitmap.recycle()
        }
    }
}.getOrNull()

private fun compositeAlphaOnWhite(pixels: IntArray, count: Int): IntArray {
    var hasAlpha = false
    for (i in 0 until count) {
        if ((pixels[i] ushr 24) != 0xFF) {
            hasAlpha = true
            break
        }
    }
    if (!hasAlpha) return pixels
    val out = IntArray(count)
    for (i in 0 until count) {
        val argb = pixels[i]
        val a = (argb ushr 24) and 0xFF
        if (a == 0xFF) {
            out[i] = argb
        } else if (a == 0) {
            out[i] = RGB_WHITE
        } else {
            val invA = 255 - a
            val r = (((argb ushr 16) and 0xFF) * a + 255 * invA) / 255
            val g = (((argb ushr 8) and 0xFF) * a + 255 * invA) / 255
            val b = ((argb and 0xFF) * a + 255 * invA) / 255
            out[i] = (0xFF shl 24) or (r shl 16) or (g shl 8) or b
        }
    }
    return out
}

private fun padWhiteArgb(
    pixels: IntArray,
    width: Int,
    height: Int,
    margin: Int,
): Triple<Int, Int, IntArray> {
    val outW = width + margin * 2
    val outH = height + margin * 2
    val out = IntArray(outW * outH) { RGB_WHITE }
    for (row in 0 until height) {
        System.arraycopy(pixels, row * width, out, (row + margin) * outW + margin, width)
    }
    return Triple(outW, outH, out)
}

private fun upscaleNearestArgb(
    pixels: IntArray,
    width: Int,
    height: Int,
    scale: Int,
): Triple<Int, Int, IntArray> {
    val outW = width * scale
    val outH = height * scale
    val out = IntArray(outW * outH)
    for (y in 0 until height) {
        val srcRow = y * width
        for (x in 0 until width) {
            val px = pixels[srcRow + x]
            val dstX = x * scale
            val dstY = y * scale
            for (dy in 0 until scale) {
                val rowStart = (dstY + dy) * outW + dstX
                for (dx in 0 until scale) {
                    out[rowStart + dx] = px
                }
            }
        }
    }
    return Triple(outW, outH, out)
}

private fun downscaleBoxArgb(
    pixels: IntArray,
    width: Int,
    height: Int,
    maxDimensionPx: Int,
): Triple<Int, Int, IntArray> {
    val maxDim = maxOf(width, height)
    if (maxDim <= maxDimensionPx) return Triple(width, height, pixels)
    val ratio = maxDimensionPx.toFloat() / maxDim.toFloat()
    val outW = (width * ratio).toInt().coerceAtLeast(1)
    val outH = (height * ratio).toInt().coerceAtLeast(1)
    val out = IntArray(outW * outH)
    for (dy in 0 until outH) {
        val y0 = (dy * height) / outH
        val y1 = (((dy + 1) * height) / outH).coerceAtLeast(y0 + 1).coerceAtMost(height)
        for (dx in 0 until outW) {
            val x0 = (dx * width) / outW
            val x1 = (((dx + 1) * width) / outW).coerceAtLeast(x0 + 1).coerceAtMost(width)
            var sumR = 0
            var sumG = 0
            var sumB = 0
            var count = 0
            for (sy in y0 until y1) {
                val rowStart = sy * width
                for (sx in x0 until x1) {
                    val argb = pixels[rowStart + sx]
                    sumR += (argb ushr 16) and 0xFF
                    sumG += (argb ushr 8) and 0xFF
                    sumB += argb and 0xFF
                    count += 1
                }
            }
            val r = sumR / count
            val g = sumG / count
            val b = sumB / count
            out[dy * outW + dx] = (0xFF shl 24) or (r shl 16) or (g shl 8) or b
        }
    }
    return Triple(outW, outH, out)
}

private fun cropCenterSquareArgb(
    pixels: IntArray,
    width: Int,
    height: Int,
    fraction: Float,
): Triple<Int, Int, IntArray> {
    val side = (minOf(width, height) * fraction).toInt().coerceAtLeast(1)
    val startX = ((width - side) / 2).coerceAtLeast(0)
    val startY = ((height - side) / 2).coerceAtLeast(0)
    val out = IntArray(side * side)
    for (row in 0 until side) {
        System.arraycopy(pixels, (startY + row) * width + startX, out, row * side, side)
    }
    return Triple(side, side, out)
}
