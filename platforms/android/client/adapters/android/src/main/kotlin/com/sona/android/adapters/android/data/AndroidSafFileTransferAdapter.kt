package com.sona.android.adapters.android.data

import android.content.ContentResolver
import android.content.Context
import android.net.Uri
import com.sona.android.application.data.ArchiveWriter
import com.sona.android.application.data.LibraryFileTransferPort
import com.sona.android.application.library.HistoryMediaSource
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import kotlin.coroutines.coroutineContext
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext

class AndroidSafFileTransferAdapter private constructor(
    private val context: Context,
) : LibraryFileTransferPort {
    private val importDir = File(context.cacheDir, "backup-imports")
    private val exportDir = File(context.cacheDir, "exports")

    override suspend fun stageImport(sourceUri: String): String = withContext(Dispatchers.IO) {
        val uri = requireContentUri(sourceUri)
        importDir.mkdirs()
        val destination = File.createTempFile("sona-backup-", ".tar.bz2", importDir)
        try {
            context.contentResolver.openInputStream(uri)?.use { input ->
                destination.outputStream().use { output ->
                    copyWithCancellation(input, output)
                }
            } ?: throw IOException("Unable to open backup source.")
            destination.absolutePath
        } catch (error: Throwable) {
            destination.delete()
            throw error
        }
    }

    override suspend fun publishExport(stagedPath: String, destinationUri: String) =
        withContext(Dispatchers.IO) {
            val source = managedFile(stagedPath)
            require(source.isFile) { "Export staging file does not exist." }
            val uri = requireContentUri(destinationUri)
            openTruncatedOutputStream(uri)?.use { output ->
                source.inputStream().use { input ->
                    copyWithCancellation(input, output)
                }
            } ?: throw IOException("Unable to open export destination.")
            Unit
        }

    override suspend fun publishAudio(source: HistoryMediaSource, destinationUri: String) =
        withContext(Dispatchers.IO) {
            val file = File(source.nativePath).canonicalFile
            val history = File(context.filesDir, "history").canonicalFile
            require(isFileWithinRoot(file, history) && file.isFile && file.length() > 0L)
            file.inputStream().use { input ->
                openTruncatedOutputStream(requireContentUri(destinationUri))?.use { output ->
                    copyWithCancellation(input, output)
                } ?: throw IOException("Unable to open audio destination.")
            }
        }

    override suspend fun publishArchive(destinationUri: String, write: suspend (ArchiveWriter) -> Unit) =
        withContext(Dispatchers.IO) {
            val archive = managedFile(createExportStagingPath("transcripts.zip"))
            try {
                ZipOutputStream(archive.outputStream().buffered()).use { output ->
                    write { name, path ->
                        val source = managedFile(path)
                        require(isFileWithinRoot(source, exportDir.canonicalFile))
                        appendTranscript(output, name, source)
                    }
                }
                coroutineContext.ensureActive()
                publishExport(archive.absolutePath, destinationUri)
            } finally {
                archive.delete()
            }
        }

    override suspend fun createExportStagingPath(fileName: String): String =
        withContext(Dispatchers.IO) {
            exportDir.mkdirs()
            val safeName = fileName.substringAfterLast('/').substringAfterLast('\\')
                .replace(Regex("[^A-Za-z0-9._-]"), "_")
                .take(120)
                .ifBlank { "sona-export" }
            File(exportDir, "${System.nanoTime()}-$safeName").absolutePath
        }

    override suspend fun cleanup(path: String) = withContext(Dispatchers.IO) {
        managedFile(path).delete()
        Unit
    }

    override suspend fun publishText(text: String, destinationUri: String) = withContext(Dispatchers.IO) {
        val uri = requireContentUri(destinationUri)
        openTruncatedOutputStream(uri)?.bufferedWriter(Charsets.UTF_8)?.use {
            it.write(text)
        } ?: throw IOException("Unable to open text export destination.")
    }

    private fun openTruncatedOutputStream(uri: Uri): OutputStream? = try {
        context.contentResolver.openOutputStream(uri, "wt")
    } catch (_: IllegalArgumentException) {
        context.contentResolver.openOutputStream(uri, "w")
    }

    private fun managedFile(path: String): File {
        val file = File(path).canonicalFile
        val allowed = listOf(importDir.canonicalFile, exportDir.canonicalFile)
            .any { root -> isFileWithinRoot(file, root) }
        require(allowed) { "File is outside Sona transfer staging." }
        return file
    }

    private fun requireContentUri(value: String): Uri = Uri.parse(value).also {
        require(it.scheme == ContentResolver.SCHEME_CONTENT) { "SAF URI must use content://." }
    }

    companion object {
        fun create(context: Context): AndroidSafFileTransferAdapter =
            AndroidSafFileTransferAdapter(context.applicationContext)
    }
}

internal suspend fun appendTranscript(output: ZipOutputStream, name: String, source: File) {
    require(name.isNotBlank() && name !in setOf(".", "..") && '/' !in name && '\\' !in name)
    output.putNextEntry(ZipEntry(name))
    source.inputStream().use { input -> copyWithCancellation(input, output) }
    output.closeEntry()
}

private suspend fun copyWithCancellation(input: InputStream, output: OutputStream) {
    val buffer = ByteArray(64 * 1024)
    while (true) {
        coroutineContext.ensureActive()
        val read = input.read(buffer)
        if (read < 0) break
        if (read > 0) {
            output.write(buffer, 0, read)
        }
    }
}
