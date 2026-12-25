package dev.day0.day0_mobile

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import androidx.core.content.FileProvider
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.io.BufferedReader
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.io.InputStreamReader
import java.nio.charset.CharacterCodingException
import java.nio.charset.CodingErrorAction
import java.util.Locale
import java.util.UUID

class MainActivity : FlutterActivity() {
    companion object {
        private const val CHANNEL_NAME = "dev.day0.mobile/platform"
        private const val REQ_EXPORT_BACKUP = 41001
        private const val REQ_PICK_BACKUP = 41002
        private const val REQ_PICK_BACKUP_FOLDER = 41003
        private const val MAX_BACKUP_BYTES = 50L * 1024L * 1024L
        private const val SHARE_CACHE_MAX_AGE_MS = 60L * 60L * 1000L
        private const val MAX_PERSISTED_URI_PERMISSIONS = 32
    }

    private class FileTooLargeException : IOException("Backup file exceeds 50 MB limit")

    private class CountingInputStream(
        private val delegate: InputStream,
        private val maxBytes: Long,
    ) : InputStream() {
        private var totalRead: Long = 0L

        override fun read(): Int {
            val b = delegate.read()
            if (b >= 0) {
                totalRead += 1L
                if (totalRead > maxBytes) throw FileTooLargeException()
            }
            return b
        }

        override fun read(b: ByteArray, off: Int, len: Int): Int {
            val n = delegate.read(b, off, len)
            if (n > 0) {
                totalRead += n.toLong()
                if (totalRead > maxBytes) throw FileTooLargeException()
            }
            return n
        }

        override fun close() {
            delegate.close()
        }
    }

    private var pendingResult: MethodChannel.Result? = null
    private var pendingExportContent: String? = null

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, CHANNEL_NAME)
            .setMethodCallHandler { call, result ->
                handleMethodCall(call, result)
            }
    }

    override fun onDestroy() {
        val pending = pendingResult
        pendingResult = null
        pendingExportContent = null
        try {
            pending?.error("ACTIVITY_DESTROYED", "Activity destroyed", null)
        } catch (_: Exception) {
        }
        super.onDestroy()
    }

    private fun replyOnMain(block: () -> Unit) {
        runOnUiThread {
            if (isFinishing || isDestroyed) return@runOnUiThread
            try {
                block()
            } catch (_: Exception) {
            }
        }
    }

    private fun handleMethodCall(call: MethodCall, result: MethodChannel.Result) {
        when (call.method) {
            "getAppVersion" -> handleGetAppVersion(result)
            "openUrl" -> handleOpenUrl(call, result)
            "exportBackupFile" -> handleExportBackupFile(call, result)
            "pickBackupFile" -> handlePickBackupFile(result)
            "shareBackupFile" -> handleShareBackupFile(call, result)
            "pickBackupFolder" -> handlePickBackupFolder(result)
            "writeBackupToFolder" -> handleWriteBackupToFolder(call, result)
            else -> result.notImplemented()
        }
    }

    private fun handleGetAppVersion(result: MethodChannel.Result) {
        try {
            val pkgInfo = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                packageManager.getPackageInfo(packageName, PackageManager.PackageInfoFlags.of(0))
            } else {
                @Suppress("DEPRECATION")
                packageManager.getPackageInfo(packageName, 0)
            }
            val versionName = pkgInfo.versionName?.trim()
            result.success(if (versionName.isNullOrEmpty()) "1.0.0" else versionName)
        } catch (e: Exception) {
            result.error("VERSION_ERROR", e.message ?: "Unable to read app version", null)
        }
    }

    private fun handleOpenUrl(call: MethodCall, result: MethodChannel.Result) {
        val rawUrl = (call.argument<String>("url") ?: "").trim()
        if (rawUrl.isEmpty()) {
            result.success(false)
            return
        }
        val uri = try {
            Uri.parse(rawUrl)
        } catch (_: Exception) {
            result.success(false)
            return
        }
        val scheme = uri.scheme?.lowercase(Locale.US)
        if ((scheme != "https" && scheme != "http") || uri.host.isNullOrBlank()) {
            result.success(false)
            return
        }
        try {
            val intent = Intent(Intent.ACTION_VIEW, uri).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            startActivity(intent)
            result.success(true)
        } catch (_: ActivityNotFoundException) {
            result.success(false)
        } catch (_: Exception) {
            result.success(false)
        }
    }

    private fun handleExportBackupFile(call: MethodCall, result: MethodChannel.Result) {
        if (pendingResult != null) {
            result.error("BUSY", "Another file operation is already in progress", null)
            return
        }
        val filename = sanitizeFilename(
            call.argument<String>("filename"),
            fallback = "day0-backup.day0backup",
        )
        val content = call.argument<String>("content") ?: ""
        val mimeType = (call.argument<String>("mimeType") ?: "application/octet-stream")
            .trim()
            .ifEmpty { "application/octet-stream" }

        val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = mimeType
            putExtra(Intent.EXTRA_TITLE, filename)
        }
        pendingResult = result
        pendingExportContent = content
        try {
            @Suppress("DEPRECATION")
            startActivityForResult(intent, REQ_EXPORT_BACKUP)
        } catch (e: Exception) {
            pendingResult = null
            pendingExportContent = null
            result.error("EXPORT_LAUNCH_FAILED", e.message ?: "Unable to launch file picker", null)
        }
    }

    private fun handlePickBackupFile(result: MethodChannel.Result) {
        if (pendingResult != null) {
            result.error("BUSY", "Another file operation is already in progress", null)
            return
        }
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = "*/*"
        }
        pendingResult = result
        try {
            @Suppress("DEPRECATION")
            startActivityForResult(intent, REQ_PICK_BACKUP)
        } catch (e: Exception) {
            pendingResult = null
            result.error("PICK_LAUNCH_FAILED", e.message ?: "Unable to launch file picker", null)
        }
    }

    private fun handlePickBackupFolder(result: MethodChannel.Result) {
        if (pendingResult != null) {
            result.error("BUSY", "Another file operation is already in progress", null)
            return
        }
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).apply {
            addFlags(
                Intent.FLAG_GRANT_READ_URI_PERMISSION or
                    Intent.FLAG_GRANT_WRITE_URI_PERMISSION or
                    Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION or
                    Intent.FLAG_GRANT_PREFIX_URI_PERMISSION,
            )
        }
        pendingResult = result
        try {
            @Suppress("DEPRECATION")
            startActivityForResult(intent, REQ_PICK_BACKUP_FOLDER)
        } catch (e: Exception) {
            pendingResult = null
            result.error(
                "PICK_FOLDER_LAUNCH_FAILED",
                e.message ?: "Unable to launch folder picker",
                null,
            )
        }
    }

    private fun handleWriteBackupToFolder(call: MethodCall, result: MethodChannel.Result) {
        val rawTreeUri = (call.argument<String>("treeUri") ?: "").trim()
        if (!rawTreeUri.startsWith("content://")) {
            result.error("INVALID_URI", "Invalid backup folder URI", null)
            return
        }
        val safeName = sanitizeFilename(
            call.argument<String>("filename"),
            fallback = "day0-backup.day0backup",
        )
        val content = call.argument<String>("content") ?: ""
        val mimeType = (call.argument<String>("mimeType") ?: "application/octet-stream")
            .trim()
            .ifEmpty { "application/octet-stream" }

        Thread {
            var createdUri: Uri? = null
            try {
                val tree = Uri.parse(rawTreeUri)
                val docId = DocumentsContract.getTreeDocumentId(tree)
                val parentDocUri = DocumentsContract.buildDocumentUriUsingTree(tree, docId)
                val docUri = DocumentsContract.createDocument(
                    contentResolver,
                    parentDocUri,
                    mimeType,
                    safeName,
                ) ?: throw IOException("Unable to create document in selected folder")
                createdUri = docUri

                val bytes = content.toByteArray(Charsets.UTF_8)
                val outStream = try {
                    contentResolver.openOutputStream(docUri, "wt")
                } catch (se: SecurityException) {
                    throw se
                } catch (_: Exception) {
                    null
                } ?: contentResolver.openOutputStream(docUri)
                    ?: throw IOException("Unable to open destination stream")
                outStream.use { stream ->
                    stream.write(bytes)
                    stream.flush()
                }
                replyOnMain { result.success(true) }
            } catch (_: SecurityException) {
                createdUri?.let { orphan ->
                    try {
                        DocumentsContract.deleteDocument(contentResolver, orphan)
                    } catch (_: Exception) {
                    }
                }
                replyOnMain {
                    result.error("PERMISSION_LOST", "Folder permission revoked", null)
                }
            } catch (_: OutOfMemoryError) {
                createdUri?.let { orphan ->
                    try {
                        DocumentsContract.deleteDocument(contentResolver, orphan)
                    } catch (_: Exception) {
                    }
                }
                replyOnMain {
                    result.error("TOO_LARGE", "File too large for memory", null)
                }
            } catch (e: Exception) {
                createdUri?.let { orphan ->
                    try {
                        DocumentsContract.deleteDocument(contentResolver, orphan)
                    } catch (_: Exception) {
                    }
                }
                replyOnMain {
                    result.error(
                        "FOLDER_WRITE_FAILED",
                        e.message ?: "Failed to write backup to folder",
                        null,
                    )
                }
            }
        }.start()
    }

    private fun handleShareBackupFile(call: MethodCall, result: MethodChannel.Result) {
        val safeName = sanitizeFilename(
            call.argument<String>("filename"),
            fallback = "day0-backup.day0backup",
        )
        val content = call.argument<String>("content") ?: ""
        val mimeType = (call.argument<String>("mimeType") ?: "application/octet-stream")
            .trim()
            .ifEmpty { "application/octet-stream" }

        Thread {
            var callDir: File? = null
            try {
                val shareRoot = File(cacheDir, "share")
                if (shareRoot.exists()) {
                    pruneStaleShareCache(shareRoot)
                }
                val dir = File(shareRoot, UUID.randomUUID().toString())
                if (!dir.exists() && !dir.mkdirs()) {
                    throw IOException("Unable to create share cache directory")
                }
                callDir = dir
                val outFile = File(dir, safeName)
                if (outFile.canonicalFile.parentFile != dir.canonicalFile) {
                    throw SecurityException("Invalid share filename")
                }
                outFile.writeBytes(content.toByteArray(Charsets.UTF_8))
                val uri = FileProvider.getUriForFile(this, "$packageName.fileprovider", outFile)
                replyOnMain {
                    try {
                        val sendIntent = Intent(Intent.ACTION_SEND).apply {
                            type = mimeType
                            putExtra(Intent.EXTRA_STREAM, uri)
                            putExtra(Intent.EXTRA_TITLE, safeName)
                            clipData = ClipData.newRawUri(safeName, uri)
                            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                        }
                        val chooser = Intent.createChooser(sendIntent, null).apply {
                            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                        }
                        startActivity(chooser)
                        result.success(true)
                    } catch (e: Exception) {
                        try {
                            dir.deleteRecursively()
                        } catch (_: Exception) {
                        }
                        result.error("SHARE_LAUNCH_FAILED", e.message ?: "Unable to share file", null)
                    }
                }
            } catch (_: OutOfMemoryError) {
                try {
                    callDir?.deleteRecursively()
                } catch (_: Exception) {
                }
                replyOnMain {
                    result.error("TOO_LARGE", "File too large for memory", null)
                }
            } catch (e: Exception) {
                try {
                    callDir?.deleteRecursively()
                } catch (_: Exception) {
                }
                replyOnMain {
                    result.error("SHARE_WRITE_FAILED", e.message ?: "Unable to prepare share file", null)
                }
            }
        }.start()
    }

    private fun pruneStaleShareCache(shareRoot: File) {
        try {
            val children = shareRoot.listFiles() ?: return
            val cutoffMs = System.currentTimeMillis() - SHARE_CACHE_MAX_AGE_MS
            for (child in children) {
                try {
                    val lastMod = child.lastModified()
                    if (lastMod > 0L && lastMod < cutoffMs) {
                        child.deleteRecursively()
                    }
                } catch (_: Exception) {
                }
            }
        } catch (_: Exception) {
        }
    }

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        when (requestCode) {
            REQ_EXPORT_BACKUP -> {
                val res = pendingResult
                val content = pendingExportContent
                pendingResult = null
                pendingExportContent = null
                if (res == null) return
                val uri = if (resultCode == Activity.RESULT_OK) data?.data else null
                if (uri == null) {
                    res.success(false)
                    return
                }
                writeBackupUriAsync(uri, content ?: "", res)
            }
            REQ_PICK_BACKUP -> {
                val res = pendingResult
                pendingResult = null
                if (res == null) return
                val uri = if (resultCode == Activity.RESULT_OK) data?.data else null
                if (uri == null) {
                    res.success(null)
                    return
                }
                readBackupUriAsync(uri, res)
            }
            REQ_PICK_BACKUP_FOLDER -> {
                val res = pendingResult
                pendingResult = null
                if (res == null) return
                val uri = if (resultCode == Activity.RESULT_OK) data?.data else null
                if (uri == null) {
                    res.success(null)
                    return
                }
                if (uri.scheme != "content") {
                    res.error("PERMISSION_LOST", "Invalid folder URI", null)
                    return
                }
                val grantFlags = (data?.flags ?: 0) and (
                    Intent.FLAG_GRANT_READ_URI_PERMISSION or
                        Intent.FLAG_GRANT_WRITE_URI_PERMISSION
                )
                if ((grantFlags and Intent.FLAG_GRANT_WRITE_URI_PERMISSION) == 0) {
                    res.error("PERMISSION_LOST", "Selected folder is read-only", null)
                    return
                }
                try {
                    contentResolver.takePersistableUriPermission(uri, grantFlags)
                } catch (_: Exception) {
                    res.error("PERMISSION_LOST", "Unable to persist folder write permission", null)
                    return
                }
                Thread {
                    pruneExcessPersistedTreePermissions(uri)
                    val label = resolveTreeFolderLabel(uri)
                    replyOnMain {
                        res.success(
                            mapOf(
                                "uri" to uri.toString(),
                                "label" to label,
                            ),
                        )
                    }
                }.start()
            }
            else -> {
                @Suppress("DEPRECATION")
                super.onActivityResult(requestCode, resultCode, data)
            }
        }
    }

    private fun writeBackupUriAsync(
        uri: Uri,
        content: String,
        result: MethodChannel.Result,
    ) {
        Thread {
            try {
                val bytes = content.toByteArray(Charsets.UTF_8)
                val outStream = try {
                    contentResolver.openOutputStream(uri, "wt")
                } catch (_: Exception) {
                    null
                } ?: contentResolver.openOutputStream(uri)
                    ?: throw IOException("Unable to open destination stream")
                outStream.use { stream ->
                    stream.write(bytes)
                    stream.flush()
                }
                replyOnMain { result.success(true) }
            } catch (_: OutOfMemoryError) {
                replyOnMain {
                    result.error("TOO_LARGE", "File too large for memory", null)
                }
            } catch (e: Exception) {
                replyOnMain {
                    result.error("EXPORT_WRITE_FAILED", e.message ?: "Failed to write backup", null)
                }
            }
        }.start()
    }

    private fun readBackupUriAsync(uri: Uri, result: MethodChannel.Result) {
        Thread {
            try {
                var displayName: String? = null
                var knownSize: Long? = null
                contentResolver.query(
                    uri,
                    arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE),
                    null,
                    null,
                    null,
                )?.use { cursor ->
                    if (cursor.moveToFirst()) {
                        val nameIdx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                        if (nameIdx >= 0 && !cursor.isNull(nameIdx)) {
                            displayName = cursor.getString(nameIdx)
                        }
                        val sizeIdx = cursor.getColumnIndex(OpenableColumns.SIZE)
                        if (sizeIdx >= 0 && !cursor.isNull(sizeIdx)) {
                            knownSize = cursor.getLong(sizeIdx)
                        }
                    }
                }
                val fileSize = knownSize
                if (fileSize != null && fileSize > MAX_BACKUP_BYTES) {
                    replyOnMain {
                        result.error("TOO_LARGE", "Backup file exceeds 50 MB limit", null)
                    }
                    return@Thread
                }

                val inStream = contentResolver.openInputStream(uri)
                    ?: throw IOException("Unable to open selected file")
                val decoder = Charsets.UTF_8.newDecoder()
                    .onMalformedInput(CodingErrorAction.REPORT)
                    .onUnmappableCharacter(CodingErrorAction.REPORT)
                val initialCapacity = if (fileSize != null && fileSize in 1L..(256L * 1024L)) {
                    fileSize.toInt()
                } else {
                    8192
                }
                val sb = StringBuilder(initialCapacity)
                val charBuf = CharArray(16 * 1024)
                inStream.use { rawStream ->
                    val counted = CountingInputStream(rawStream, MAX_BACKUP_BYTES)
                    BufferedReader(InputStreamReader(counted, decoder), 16 * 1024).use { reader ->
                        while (true) {
                            val n = reader.read(charBuf)
                            if (n < 0) break
                            sb.append(charBuf, 0, n)
                        }
                    }
                }
                val text = sb.toString()

                val resolvedName = displayName?.trim()?.takeIf { it.isNotEmpty() }
                    ?: uri.lastPathSegment?.substringAfterLast('/')?.takeIf { it.isNotEmpty() }
                    ?: "backup.day0backup"

                replyOnMain {
                    result.success(
                        mapOf(
                            "name" to resolvedName,
                            "content" to text,
                        ),
                    )
                }
            } catch (_: FileTooLargeException) {
                replyOnMain {
                    result.error("TOO_LARGE", "Backup file exceeds 50 MB limit", null)
                }
            } catch (_: CharacterCodingException) {
                replyOnMain {
                    result.error("INVALID_UTF8", "Selected file is not valid UTF-8 text", null)
                }
            } catch (_: OutOfMemoryError) {
                replyOnMain {
                    result.error("TOO_LARGE", "File too large for memory", null)
                }
            } catch (e: Exception) {
                replyOnMain {
                    result.error("PICK_READ_FAILED", e.message ?: "Failed to read backup", null)
                }
            }
        }.start()
    }

    private fun pruneExcessPersistedTreePermissions(currentUri: Uri) {
        try {
            val persisted = contentResolver.persistedUriPermissions
            if (persisted.size <= MAX_PERSISTED_URI_PERMISSIONS) return
            var excess = persisted.size - MAX_PERSISTED_URI_PERMISSIONS
            val candidates = persisted
                .filter { perm ->
                    perm.uri != currentUri && DocumentsContract.isTreeUri(perm.uri)
                }
                .sortedBy { it.persistedTime }
            for (perm in candidates) {
                if (excess <= 0) break
                var releaseFlags = 0
                if (perm.isReadPermission) {
                    releaseFlags = releaseFlags or Intent.FLAG_GRANT_READ_URI_PERMISSION
                }
                if (perm.isWritePermission) {
                    releaseFlags = releaseFlags or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
                }
                if (releaseFlags == 0) continue
                try {
                    contentResolver.releasePersistableUriPermission(perm.uri, releaseFlags)
                    excess -= 1
                } catch (_: Exception) {
                }
            }
        } catch (_: Exception) {
        }
    }

    private fun resolveTreeFolderLabel(uri: Uri): String {
        try {
            val docId = DocumentsContract.getTreeDocumentId(uri)
            val docUri = DocumentsContract.buildDocumentUriUsingTree(uri, docId)
            contentResolver.query(
                docUri,
                arrayOf(DocumentsContract.Document.COLUMN_DISPLAY_NAME),
                null,
                null,
                null,
            )?.use { cursor ->
                if (cursor.moveToFirst()) {
                    val nameIdx = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_DISPLAY_NAME)
                    if (nameIdx >= 0 && !cursor.isNull(nameIdx)) {
                        val displayName = cursor.getString(nameIdx)?.trim()
                        if (!displayName.isNullOrEmpty()) {
                            return displayName
                        }
                    }
                }
            }
        } catch (_: Exception) {
        }
        return deriveTreeFolderLabel(uri)
    }

    private fun deriveTreeFolderLabel(uri: Uri): String {
        try {
            val docId = DocumentsContract.getTreeDocumentId(uri).trim()
            if (docId.isNotEmpty()) {
                val colonIdx = docId.indexOf(':')
                if (colonIdx >= 0) {
                    val volume = docId.substring(0, colonIdx).trim()
                    val relPath = docId.substring(colonIdx + 1).trim().trim('/')
                    if (relPath.isNotEmpty()) return relPath
                    if (volume.equals("primary", ignoreCase = true)) {
                        return "Internal Storage"
                    }
                    if (volume.equals("home", ignoreCase = true)) {
                        return "Documents"
                    }
                    if (volume.isNotEmpty()) return volume
                } else {
                    val trimmed = docId.trim('/')
                    if (trimmed.isNotEmpty()) return trimmed
                }
            }
        } catch (_: Exception) {
        }
        val seg = uri.lastPathSegment
            ?.substringAfterLast(':')
            ?.trim('/')
            ?.takeIf { it.isNotEmpty() }
            ?: uri.lastPathSegment
                ?.substringAfterLast('/')
                ?.trim()
                ?.takeIf { it.isNotEmpty() }
        return seg ?: "Backup Folder"
    }

    private fun sanitizeFilename(raw: String?, fallback: String): String {
        var cleaned = (raw ?: "").replace(Regex("[\\\\/:*?\"<>|\\p{Cntrl}]"), "_")
        while (true) {
            val next = cleaned.trim().trimStart('.').trim()
            if (next == cleaned) break
            cleaned = next
        }
        if (cleaned.isEmpty() || cleaned == "." || cleaned == "..") {
            return fallback
        }
        val bounded = cleaned.take(128).trim()
        return if (bounded.isEmpty() || bounded == "." || bounded == "..") {
            fallback
        } else {
            bounded
        }
    }
}
