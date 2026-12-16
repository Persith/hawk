package local.hawk.files

import android.content.Context
import android.content.pm.ApplicationInfo
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Canvas
import android.media.MediaMetadataRetriever
import android.media.MediaScannerConnection
import android.media.ThumbnailUtils
import android.os.Build
import android.os.CancellationSignal
import android.provider.MediaStore
import android.util.Size
import android.webkit.MimeTypeMap
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.RandomAccessFile
import java.security.MessageDigest
import java.util.Locale
import java.util.concurrent.atomic.AtomicBoolean

object FileOperations {

    const val ROOT_PATH = "/storage/emulated/0"
    private const val MAX_SEARCH_RESULTS = 2000

    fun validatePath(rawPath: String?): File {
        if (rawPath.isNullOrBlank()) {
            throw IllegalArgumentException("Caminho não informado")
        }
        val clean = rawPath.trim()
        if (clean.contains("..") || clean.contains('\u0000')) {
            throw IllegalArgumentException("Caminho inválido")
        }
        val root = File(ROOT_PATH).canonicalFile
        val file = File(clean)
        val canonical = try {
            file.canonicalFile
        } catch (_: Exception) {
            file.absoluteFile
        }
        if (!canonical.path.startsWith(root.path)) {
            throw IllegalArgumentException("Acesso permitido somente dentro de $ROOT_PATH")
        }
        return file
    }

    fun guessMime(file: File): String {
        if (file.isDirectory) return "inode/directory"
        val ext = file.extension.lowercase(Locale.ROOT)
        if (ext.isEmpty()) return "application/octet-stream"
        MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext)?.let { return it }
        return when (ext) {
            "opus", "ogg" -> "audio/ogg"
            "mkv" -> "video/x-matroska"
            "webp" -> "image/webp"
            "apk" -> "application/vnd.android.package-archive"
            else -> "application/octet-stream"
        }
    }

    fun fileToJson(file: File): JSONObject {
        val obj = JSONObject()
        obj.put("name", file.name)
        obj.put("path", file.absolutePath.replace('\\', '/'))
        obj.put("dir", file.isDirectory)
        obj.put("size", if (file.isDirectory) 0L else file.length())
        obj.put("mtime", file.lastModified())
        obj.put("mime", guessMime(file))
        return obj
    }

    fun cmdList(args: JSONObject): JSONArray {
        val path = args.optString("path", ROOT_PATH)
        val dir = validatePath(path)
        if (!dir.exists()) {
            throw IllegalArgumentException("Pasta não encontrada")
        }
        if (!dir.isDirectory) {
            throw IllegalArgumentException("O caminho informado não é uma pasta")
        }
        val children = dir.listFiles() ?: emptyArray()
        val sorted = children.sortedWith(
            compareBy<File> { !it.isDirectory }
                .thenBy { it.name.lowercase(Locale.ROOT) }
        )
        val arr = JSONArray()
        for (child in sorted) {
            arr.put(fileToJson(child))
        }
        return arr
    }

    fun cmdSearch(args: JSONObject): Any {
        val rootPath = args.optString("root", ROOT_PATH).ifBlank { ROOT_PATH }
        val rootDir = validatePath(rootPath)
        val query = args.optString("query", "").trim().lowercase(Locale.ROOT)
        if (query.isEmpty()) {
            return JSONArray()
        }

        val kindsSet = mutableSetOf<String>()
        args.optJSONArray("kinds")?.let { ka ->
            for (i in 0 until ka.length()) {
                val k = ka.optString(i, "").trim().lowercase(Locale.ROOT)
                if (k.isNotEmpty()) kindsSet.add(k)
            }
        }

        val isExtQuery = query.startsWith(".") && query.length > 1
        val targetExt = if (isExtQuery) query.substring(1) else ""

        val matched = mutableListOf<File>()
        var truncated = false
        val stack = ArrayDeque<File>()
        stack.add(rootDir)

        while (stack.isNotEmpty()) {
            val current = stack.removeLast()
            val list = current.listFiles() ?: continue
            for (f in list) {
                if (f.name.startsWith(".")) continue
                if (f.isDirectory) {
                    stack.add(f)
                }

                val nameLower = f.name.lowercase(Locale.ROOT)
                val nameMatch = if (isExtQuery) {
                    !f.isDirectory && f.extension.lowercase(Locale.ROOT) == targetExt
                } else {
                    nameLower.contains(query)
                }

                if (nameMatch && matchesKindFilter(f, kindsSet)) {
                    matched.add(f)
                    if (matched.size >= MAX_SEARCH_RESULTS) {
                        truncated = true
                        break
                    }
                }
            }
            if (truncated) break
        }

        matched.sortWith(
            compareBy<File> { !it.isDirectory }
                .thenBy { it.name.lowercase(Locale.ROOT) }
        )

        val arr = JSONArray()
        for (f in matched) {
            arr.put(fileToJson(f))
        }

        return if (truncated) {
            val wrapper = JSONObject()
            wrapper.put("items", arr)
            wrapper.put("truncated", true)
            wrapper
        } else {
            arr
        }
    }

    private fun matchesKindFilter(file: File, kinds: Set<String>): Boolean {
        if (kinds.isEmpty()) return true
        if (file.isDirectory) return false
        val mime = guessMime(file)
        val category = when {
            mime.startsWith("image/") -> "image"
            mime.startsWith("video/") -> "video"
            mime.startsWith("audio/") -> "audio"
            else -> "document"
        }
        return kinds.contains(category)
    }

    fun cmdMedia(context: Context, args: JSONObject): JSONObject {
        val kind = args.optString("kind", "image").lowercase(Locale.ROOT)
        val query = args.optString("query", "").trim().lowercase(Locale.ROOT)
        val offset = args.optInt("offset", 0).coerceAtLeast(0)
        val limit = args.optInt("limit", 80).coerceIn(1, 500)

        val collectionUri = when (kind) {
            "image" -> MediaStore.Images.Media.EXTERNAL_CONTENT_URI
            "video" -> MediaStore.Video.Media.EXTERNAL_CONTENT_URI
            "audio" -> MediaStore.Audio.Media.EXTERNAL_CONTENT_URI
            else -> throw IllegalArgumentException("Tipo de mídia inválido: $kind")
        }

        val projection = mutableListOf(
            MediaStore.MediaColumns.DATA,
            MediaStore.MediaColumns.DISPLAY_NAME,
            MediaStore.MediaColumns.SIZE,
            MediaStore.MediaColumns.DATE_MODIFIED,
            MediaStore.MediaColumns.MIME_TYPE,
            MediaStore.MediaColumns.WIDTH,
            MediaStore.MediaColumns.HEIGHT
        )
        if (kind == "video" || kind == "audio") {
            projection.add(MediaStore.MediaColumns.DURATION)
        }

        val allItems = mutableListOf<JSONObject>()
        val resolver = context.contentResolver

        resolver.query(
            collectionUri,
            projection.toTypedArray(),
            null,
            null,
            "${MediaStore.MediaColumns.DATE_MODIFIED} DESC"
        )?.use { cursor ->
            val dataIdx = cursor.getColumnIndex(MediaStore.MediaColumns.DATA)
            val nameIdx = cursor.getColumnIndex(MediaStore.MediaColumns.DISPLAY_NAME)
            val sizeIdx = cursor.getColumnIndex(MediaStore.MediaColumns.SIZE)
            val dateIdx = cursor.getColumnIndex(MediaStore.MediaColumns.DATE_MODIFIED)
            val mimeIdx = cursor.getColumnIndex(MediaStore.MediaColumns.MIME_TYPE)
            val widthIdx = cursor.getColumnIndex(MediaStore.MediaColumns.WIDTH)
            val heightIdx = cursor.getColumnIndex(MediaStore.MediaColumns.HEIGHT)
            val durIdx = cursor.getColumnIndex(MediaStore.MediaColumns.DURATION)

            while (cursor.moveToNext()) {
                val path = if (dataIdx >= 0) cursor.getString(dataIdx) else null
                if (path.isNullOrBlank() || !path.startsWith(ROOT_PATH)) continue
                val file = File(path)
                if (!file.exists()) continue

                val name = (if (nameIdx >= 0) cursor.getString(nameIdx) else null) ?: file.name
                if (query.isNotEmpty() && !name.lowercase(Locale.ROOT).contains(query)) {
                    continue
                }

                val size = if (sizeIdx >= 0) cursor.getLong(sizeIdx) else file.length()
                val mtimeSec = if (dateIdx >= 0) cursor.getLong(dateIdx) else (file.lastModified() / 1000L)
                val mtimeMs = if (mtimeSec > 10_000_000_000L) mtimeSec else mtimeSec * 1000L
                val mime = (if (mimeIdx >= 0) cursor.getString(mimeIdx) else null) ?: guessMime(file)
                val width = if (widthIdx >= 0) cursor.getInt(widthIdx) else 0
                val height = if (heightIdx >= 0) cursor.getInt(heightIdx) else 0
                val duration = if (durIdx >= 0) cursor.getLong(durIdx) else 0L

                val obj = JSONObject()
                obj.put("name", name)
                obj.put("path", path.replace('\\', '/'))
                obj.put("dir", false)
                obj.put("size", size)
                obj.put("mtime", mtimeMs)
                obj.put("mime", mime)
                obj.put("width", width)
                obj.put("height", height)
                if (kind == "video" || kind == "audio") {
                    obj.put("duration", duration)
                }
                allItems.add(obj)
            }
        }

        val sortField = args.optString("sort", "mtime").lowercase(Locale.ROOT)
        val sortDir = args.optString("dir", "desc").lowercase(Locale.ROOT)
        val comparator = when (sortField) {
            "name" -> compareBy<JSONObject> { it.optString("name", "").lowercase(Locale.ROOT) }
            "size" -> compareBy<JSONObject> { it.optLong("size", 0L) }
            else -> compareBy<JSONObject> { it.optLong("mtime", 0L) }
        }
        allItems.sortWith(if (sortDir == "asc") comparator else comparator.reversed())

        val total = allItems.size
        val page = JSONArray()
        val end = (offset + limit).coerceAtMost(total)
        for (i in offset until end) {
            page.put(allItems[i])
        }

        return JSONObject().apply {
            put("items", page)
            put("total", total)
        }
    }

    private fun whatsappBaseDirs(appId: String): List<File> {
        return when (appId) {
            "whatsapp_business", "w4b" -> listOf(
                File("$ROOT_PATH/Android/media/com.whatsapp.w4b/WhatsApp Business/Media"),
                File("$ROOT_PATH/WhatsApp Business/Media")
            )
            else -> listOf(
                File("$ROOT_PATH/Android/media/com.whatsapp/WhatsApp/Media"),
                File("$ROOT_PATH/WhatsApp/Media")
            )
        }
    }

    fun cmdApps(): JSONArray {
        val waPresent = whatsappBaseDirs("whatsapp").any { it.exists() && it.isDirectory }
        val w4bPresent = whatsappBaseDirs("whatsapp_business").any { it.exists() && it.isDirectory }

        val arr = JSONArray()
        arr.put(JSONObject().apply {
            put("id", "whatsapp")
            put("name", "WhatsApp")
            put("present", waPresent)
        })
        arr.put(JSONObject().apply {
            put("id", "whatsapp_business")
            put("name", "WhatsApp Business")
            put("present", w4bPresent)
        })
        return arr
    }

    fun cmdAppMedia(args: JSONObject): JSONObject {
        val app = args.optString("app", "whatsapp").lowercase(Locale.ROOT)
        val kind = args.optString("kind", "image").lowercase(Locale.ROOT)
        val filter = args.optString("filter", "all").lowercase(Locale.ROOT) // all | received | sent
        val sortField = args.optString("sort", "mtime").lowercase(Locale.ROOT)
        val sortDir = args.optString("dir", "desc").lowercase(Locale.ROOT)
        val query = args.optString("query", "").trim().lowercase(Locale.ROOT)
        val offset = args.optInt("offset", 0).coerceAtLeast(0)
        val limit = args.optInt("limit", 80).coerceIn(1, 500)

        val prefix = if (app == "whatsapp_business" || app == "w4b") "WhatsApp Business" else "WhatsApp"
        val subfolders = when (kind) {
            "image" -> listOf("$prefix Images", "WhatsApp Images")
            "video" -> listOf("$prefix Video", "WhatsApp Video")
            "audio" -> listOf("$prefix Audio", "$prefix Voice Notes", "WhatsApp Audio", "WhatsApp Voice Notes")
            "sticker" -> listOf("$prefix Stickers", "WhatsApp Stickers")
            "document" -> listOf("$prefix Documents", "WhatsApp Documents")
            else -> throw IllegalArgumentException("Categoria inválida: $kind")
        }.distinct()

        val seenPaths = HashSet<String>()
        val collected = mutableListOf<File>()

        for (base in whatsappBaseDirs(app)) {
            if (!base.exists() || !base.isDirectory) continue
            for (sub in subfolders) {
                val target = File(base, sub)
                if (target.exists() && target.isDirectory) {
                    collectWhatsAppFiles(target, query, filter, seenPaths, collected)
                }
            }
        }

        val comparator = when (sortField) {
            "name" -> compareBy<File> { it.name.lowercase(Locale.ROOT) }
            "size" -> compareBy<File> { it.length() }
            else -> compareBy<File> { it.lastModified() }
        }
        collected.sortWith(if (sortDir == "asc") comparator else comparator.reversed())

        val total = collected.size
        val page = JSONArray()
        val end = (offset + limit).coerceAtMost(total)
        for (i in offset until end) {
            page.put(fileToJson(collected[i]))
        }

        return JSONObject().apply {
            put("items", page)
            put("total", total)
        }
    }

    private fun collectWhatsAppFiles(
        root: File,
        query: String,
        filter: String,
        seen: HashSet<String>,
        out: MutableList<File>
    ) {
        val stack = ArrayDeque<File>()
        stack.add(root)
        while (stack.isNotEmpty()) {
            val dir = stack.removeLast()
            val files = dir.listFiles() ?: continue
            for (f in files) {
                val name = f.name
                if (name.startsWith(".") || name.equals(".Statuses", ignoreCase = true) || name.equals("Private", ignoreCase = true)) {
                    continue
                }
                if (f.isDirectory) {
                    stack.add(f)
                } else if (f.isFile) {
                    val normPath = f.absolutePath.replace('\\', '/')
                    val isSent = normPath.contains("/Sent/", ignoreCase = true)
                    if (filter == "sent" && !isSent) continue
                    if (filter == "received" && isSent) continue
                    if (query.isNotEmpty() && !name.lowercase(Locale.ROOT).contains(query)) {
                        continue
                    }
                    if (seen.add(normPath)) {
                        out.add(f)
                    }
                }
            }
        }
    }

    fun cmdMkdir(args: JSONObject): JSONObject {
        val path = args.optString("path", "")
        val dir = validatePath(path)
        if (!dir.exists() && !dir.mkdirs()) {
            throw IllegalStateException("Não foi possível criar a pasta")
        }
        return JSONObject().apply {
            put("path", dir.absolutePath.replace('\\', '/'))
        }
    }

    fun cmdRename(context: Context, args: JSONObject): JSONObject {
        val path = args.optString("path", "")
        val newName = args.optString("name", "").trim()
        if (newName.isEmpty() || newName.contains('/') || newName.contains('\\') || newName == "." || newName == "..") {
            throw IllegalArgumentException("Nome inválido")
        }
        val src = validatePath(path)
        if (!src.exists()) {
            throw IllegalArgumentException("Arquivo ou pasta não encontrado")
        }
        val parent = src.parentFile ?: throw IllegalArgumentException("Não é possível renomear a raiz")
        val dst = validatePath(File(parent, newName).absolutePath)
        if (dst.exists() && !src.absolutePath.equals(dst.absolutePath, ignoreCase = false)) {
            throw IllegalStateException("Já existe um item com esse nome")
        }
        if (!src.renameTo(dst)) {
            throw IllegalStateException("Falha ao renomear item")
        }
        scanMediaPaths(context, listOf(src.absolutePath, dst.absolutePath))
        return JSONObject().apply {
            put("path", dst.absolutePath.replace('\\', '/'))
        }
    }

    fun cmdDelete(context: Context, args: JSONObject): JSONObject {
        val pathsArr = args.optJSONArray("paths") ?: throw IllegalArgumentException("Lista de caminhos ausente")
        var deletedCount = 0
        val failedArr = JSONArray()
        val toScan = mutableListOf<String>()

        for (i in 0 until pathsArr.length()) {
            val raw = pathsArr.optString(i, "")
            try {
                val target = validatePath(raw)
                if (target.absolutePath.replace('\\', '/') == ROOT_PATH) {
                    throw IllegalArgumentException("Não é permitido excluir a pasta raiz")
                }
                if (!target.exists()) {
                    deletedCount++
                    continue
                }
                if (deleteRecursively(target)) {
                    deletedCount++
                    toScan.add(target.absolutePath)
                } else {
                    failedArr.put(JSONObject().apply {
                        put("path", raw)
                        put("error", "Não foi possível excluir")
                    })
                }
            } catch (e: Exception) {
                failedArr.put(JSONObject().apply {
                    put("path", raw)
                    put("error", e.message ?: "Erro ao excluir")
                })
            }
        }

        if (toScan.isNotEmpty()) {
            scanMediaPaths(context, toScan)
        }

        return JSONObject().apply {
            put("deleted", deletedCount)
            put("failed", failedArr)
        }
    }

    private fun deleteRecursively(file: File): Boolean {
        if (file.isDirectory) {
            file.listFiles()?.forEach { child ->
                if (!deleteRecursively(child)) return false
            }
        }
        return file.delete()
    }

    fun cmdMoveOrCopy(context: Context, args: JSONObject, isMove: Boolean): JSONObject {
        val pathsArr = args.optJSONArray("paths") ?: throw IllegalArgumentException("Lista de caminhos ausente")
        val destRaw = args.optString("dest", "")
        val destDir = validatePath(destRaw)
        if (!destDir.exists() && !destDir.mkdirs()) {
            throw IllegalStateException("Pasta de destino não pôde ser criada")
        }
        if (!destDir.isDirectory) {
            throw IllegalArgumentException("O destino não é uma pasta")
        }

        var doneCount = 0
        val failedArr = JSONArray()
        val toScan = mutableListOf<String>()

        for (i in 0 until pathsArr.length()) {
            val raw = pathsArr.optString(i, "")
            try {
                val src = validatePath(raw)
                if (!src.exists()) {
                    throw IllegalArgumentException("Origem não existe")
                }
                if (src.isDirectory && destDir.canonicalPath.startsWith(src.canonicalPath)) {
                    throw IllegalArgumentException("Não é possível mover ou copiar uma pasta para dentro dela mesma")
                }

                val dst = uniqueDestinationFile(destDir, src.name)
                if (isMove) {
                    if (!src.renameTo(dst)) {
                        copyRecursively(src, dst)
                        deleteRecursively(src)
                    }
                    toScan.add(src.absolutePath)
                    toScan.add(dst.absolutePath)
                } else {
                    copyRecursively(src, dst)
                    toScan.add(dst.absolutePath)
                }
                doneCount++
            } catch (e: Exception) {
                failedArr.put(JSONObject().apply {
                    put("path", raw)
                    put("error", e.message ?: "Falha na operação")
                })
            }
        }

        if (toScan.isNotEmpty()) {
            scanMediaPaths(context, toScan)
        }

        return JSONObject().apply {
            put("done", doneCount)
            put("failed", failedArr)
        }
    }

    private fun copyRecursively(src: File, dst: File) {
        if (src.isDirectory) {
            if (!dst.exists() && !dst.mkdirs()) {
                throw IllegalStateException("Falha ao criar pasta ${dst.name}")
            }
            src.listFiles()?.forEach { child ->
                copyRecursively(child, File(dst, child.name))
            }
        } else {
            dst.parentFile?.mkdirs()
            FileInputStream(src).use { input ->
                FileOutputStream(dst).use { output ->
                    val buf = ByteArray(64 * 1024)
                    while (true) {
                        val read = input.read(buf)
                        if (read <= 0) break
                        output.write(buf, 0, read)
                    }
                    output.flush()
                }
            }
        }
    }

    fun uniqueDestinationFile(destDir: File, desiredName: String): File {
        val cleanName = desiredName.trim().ifEmpty { "arquivo" }
        val first = File(destDir, cleanName)
        if (!first.exists()) return first

        val dotIdx = cleanName.lastIndexOf('.')
        val stem = if (dotIdx > 0) cleanName.substring(0, dotIdx) else cleanName
        val ext = if (dotIdx > 0 && dotIdx < cleanName.length - 1) cleanName.substring(dotIdx + 1) else ""

        for (i in 2..9999) {
            val candidateName = if (ext.isEmpty()) "$stem ($i)" else "$stem ($i).$ext"
            val candidate = File(destDir, candidateName)
            if (!candidate.exists()) return candidate
        }
        return File(destDir, "${stem}_${System.currentTimeMillis()}")
    }

    fun generateThumbnailBytes(file: File, targetSize: Int): ByteArray {
        val mime = guessMime(file)
        val bitmap: Bitmap? = when {
            mime.startsWith("video/") -> createVideoThumbnail(file, targetSize)
            mime.startsWith("image/") -> createImageThumbnail(file, targetSize)
            else -> null
        }

        val bmp = bitmap ?: throw IllegalStateException("Não foi possível gerar miniatura")
        return try {
            val out = ByteArrayOutputStream()
            val fmt = if (file.extension.equals("webp", ignoreCase = true) || file.extension.equals("png", ignoreCase = true)) {
                Bitmap.CompressFormat.PNG
            } else {
                Bitmap.CompressFormat.JPEG
            }
            bmp.compress(fmt, 82, out)
            out.toByteArray()
        } finally {
            bmp.recycle()
        }
    }

    private fun createImageThumbnail(file: File, targetSize: Int): Bitmap? {
        return try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                ThumbnailUtils.createImageThumbnail(file, Size(targetSize, targetSize), CancellationSignal())
            } else {
                val opts = android.graphics.BitmapFactory.Options().apply {
                    inJustDecodeBounds = true
                }
                android.graphics.BitmapFactory.decodeFile(file.absolutePath, opts)
                var sample = 1
                while (opts.outWidth / sample > targetSize * 2 || opts.outHeight / sample > targetSize * 2) {
                    sample *= 2
                }
                val decodeOpts = android.graphics.BitmapFactory.Options().apply {
                    inSampleSize = sample
                }
                val raw = android.graphics.BitmapFactory.decodeFile(file.absolutePath, decodeOpts) ?: return null
                ThumbnailUtils.extractThumbnail(raw, targetSize, targetSize)
            }
        } catch (_: Exception) {
            null
        }
    }

    private fun createVideoThumbnail(file: File, targetSize: Int): Bitmap? {
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                return ThumbnailUtils.createVideoThumbnail(file, Size(targetSize, targetSize), CancellationSignal())
            }
        } catch (_: Exception) {}

        val retriever = MediaMetadataRetriever()
        return try {
            retriever.setDataSource(file.absolutePath)
            retriever.getFrameAtTime(0)
        } catch (_: Exception) {
            null
        } finally {
            try {
                retriever.release()
            } catch (_: Exception) {}
        }
    }

    fun scanMediaPaths(context: Context, paths: List<String>) {
        if (paths.isEmpty()) return
        try {
            MediaScannerConnection.scanFile(context.applicationContext, paths.toTypedArray(), null, null)
        } catch (_: Exception) {}
    }

    private fun isRestrictedAndroidDir(file: File): Boolean {
        val p = file.absolutePath.replace('\\', '/')
        return p.equals("$ROOT_PATH/Android/data", ignoreCase = true) ||
            p.equals("$ROOT_PATH/Android/obb", ignoreCase = true)
    }

    fun cmdListTree(args: JSONObject): JSONArray {
        val pathsArr = args.optJSONArray("paths") ?: throw IllegalArgumentException("Lista de caminhos ausente")
        val out = JSONArray()
        for (i in 0 until pathsArr.length()) {
            val raw = pathsArr.optString(i, "")
            val target = validatePath(raw)
            if (!target.exists()) continue
            if (target.isFile) {
                out.put(JSONObject().apply {
                    put("path", target.absolutePath.replace('\\', '/'))
                    put("rel", target.name)
                    put("size", target.length())
                    put("mtime", target.lastModified())
                })
            } else if (target.isDirectory) {
                val baseLen = target.absolutePath.length
                val rootName = target.name
                val stack = ArrayDeque<File>()
                stack.add(target)
                while (stack.isNotEmpty()) {
                    val dir = stack.removeLast()
                    val children = dir.listFiles() ?: continue
                    for (c in children) {
                        if (c.isDirectory) {
                            stack.add(c)
                        } else if (c.isFile) {
                            val suffix = c.absolutePath.substring(baseLen).replace('\\', '/').trimStart('/')
                            val rel = if (suffix.isEmpty()) c.name else "$rootName/$suffix"
                            out.put(JSONObject().apply {
                                put("path", c.absolutePath.replace('\\', '/'))
                                put("rel", rel)
                                put("size", c.length())
                                put("mtime", c.lastModified())
                            })
                        }
                    }
                }
            }
        }
        return out
    }

    fun cmdLargeFiles(args: JSONObject): JSONArray {
        val minSize = args.optLong("minSize", 100L * 1024L * 1024L).coerceAtLeast(1L)
        val limit = args.optInt("limit", 500).coerceIn(1, 2000)
        val rootDir = File(ROOT_PATH)
        val matches = mutableListOf<File>()
        val stack = ArrayDeque<File>()
        stack.add(rootDir)

        while (stack.isNotEmpty()) {
            val dir = stack.removeLast()
            if (isRestrictedAndroidDir(dir)) continue
            val children = dir.listFiles() ?: continue
            for (f in children) {
                if (f.isDirectory) {
                    if (!isRestrictedAndroidDir(f)) {
                        stack.add(f)
                    }
                } else if (f.isFile) {
                    if (f.length() >= minSize) {
                        matches.add(f)
                    }
                }
            }
        }

        matches.sortByDescending { it.length() }
        val arr = JSONArray()
        val count = matches.size.coerceAtMost(limit)
        for (i in 0 until count) {
            arr.put(fileToJson(matches[i]))
        }
        return arr
    }

    fun cmdDuplicates(
        args: JSONObject,
        cancelFlag: AtomicBoolean,
        onProgress: (done: Int, total: Int, label: String) -> Unit
    ): JSONObject {
        val minSize = args.optLong("minSize", 10L * 1024L).coerceAtLeast(10L * 1024L)
        val bySize = HashMap<Long, MutableList<File>>()
        val stack = ArrayDeque<File>()
        stack.add(File(ROOT_PATH))
        var scannedCount = 0

        onProgress(0, 0, "Listando arquivos…")

        while (stack.isNotEmpty()) {
            if (cancelFlag.get()) throw IllegalStateException("Varredura cancelada")
            val dir = stack.removeLast()
            if (isRestrictedAndroidDir(dir) || dir.name.equals(".thumbnails", ignoreCase = true)) {
                continue
            }
            val children = dir.listFiles() ?: continue
            for (f in children) {
                if (f.isDirectory) {
                    if (!isRestrictedAndroidDir(f) && !f.name.equals(".thumbnails", ignoreCase = true)) {
                        stack.add(f)
                    }
                } else if (f.isFile) {
                    val len = f.length()
                    if (len >= minSize) {
                        bySize.getOrPut(len) { mutableListOf() }.add(f)
                        scannedCount++
                        if (scannedCount % 400 == 0) {
                            onProgress(scannedCount, 0, "Listando arquivos ($scannedCount)…")
                        }
                    }
                }
            }
        }

        val sizeCandidates = bySize.values.filter { it.size >= 2 }
        val totalPartial = sizeCandidates.sumOf { it.size }
        var partialDone = 0
        val byPartial = HashMap<String, MutableList<File>>()

        for (group in sizeCandidates) {
            if (cancelFlag.get()) throw IllegalStateException("Varredura cancelada")
            for (f in group) {
                if (cancelFlag.get()) throw IllegalStateException("Varredura cancelada")
                val ph = computePartialSha1(f)
                if (ph != null) {
                    byPartial.getOrPut("${f.length()}:$ph") { mutableListOf() }.add(f)
                }
                partialDone++
                if (partialDone % 20 == 0 || partialDone == totalPartial) {
                    onProgress(partialDone, totalPartial, "Comparando assinaturas parciais…")
                }
            }
        }

        val fullCandidates = byPartial.values.filter { it.size >= 2 }
        val totalFull = fullCandidates.sumOf { it.size }
        var fullDone = 0
        val byFull = HashMap<String, MutableList<File>>()

        for (group in fullCandidates) {
            if (cancelFlag.get()) throw IllegalStateException("Varredura cancelada")
            for (f in group) {
                if (cancelFlag.get()) throw IllegalStateException("Varredura cancelada")
                val fh = computeFullSha1(f, cancelFlag)
                if (fh != null) {
                    byFull.getOrPut("${f.length()}:$fh") { mutableListOf() }.add(f)
                }
                fullDone++
                if (fullDone % 5 == 0 || fullDone == totalFull) {
                    onProgress(fullDone, totalFull, "Verificando SHA-1 completo…")
                }
            }
        }

        val dupGroups = byFull.entries
            .filter { it.value.size >= 2 }
            .sortedByDescending { entry ->
                val sz = entry.value.firstOrNull()?.length() ?: 0L
                (entry.value.size - 1) * sz
            }

        val groupsArr = JSONArray()
        for ((key, files) in dupGroups) {
            val parts = key.split(':', limit = 2)
            val sz = parts.getOrNull(0)?.toLongOrNull() ?: 0L
            val hash = parts.getOrNull(1) ?: ""
            val filesArr = JSONArray()
            for (f in files) {
                filesArr.put(fileToJson(f))
            }
            groupsArr.put(JSONObject().apply {
                put("hash", hash)
                put("size", sz)
                put("files", filesArr)
            })
        }

        return JSONObject().put("groups", groupsArr)
    }

    private fun computePartialSha1(file: File): String? {
        val len = file.length()
        return try {
            val md = MessageDigest.getInstance("SHA-1")
            RandomAccessFile(file, "r").use { raf ->
                val chunk = 64 * 1024
                if (len <= chunk * 2L) {
                    val buf = ByteArray(len.toInt())
                    raf.readFully(buf)
                    md.update(buf)
                } else {
                    val head = ByteArray(chunk)
                    raf.readFully(head)
                    md.update(head)
                    raf.seek(len - chunk)
                    val tail = ByteArray(chunk)
                    raf.readFully(tail)
                    md.update(tail)
                }
            }
            md.digest().joinToString("") { "%02x".format(it) }
        } catch (_: Exception) {
            null
        }
    }

    private fun computeFullSha1(file: File, cancelFlag: AtomicBoolean): String? {
        return try {
            val md = MessageDigest.getInstance("SHA-1")
            FileInputStream(file).use { input ->
                val buf = ByteArray(64 * 1024)
                while (true) {
                    if (cancelFlag.get()) return null
                    val r = input.read(buf)
                    if (r <= 0) break
                    md.update(buf, 0, r)
                }
            }
            md.digest().joinToString("") { "%02x".format(it) }
        } catch (_: Exception) {
            null
        }
    }

    private val PROTECTED_SYSTEM_FOLDERS = setOf(
        "dcim", "download", "downloads", "pictures", "music", "movies",
        "documents", "alarms", "notifications", "ringtones", "podcasts",
        "audiobooks", "android", "recordings"
    )

    fun cmdJunk(): JSONObject {
        val root = File(ROOT_PATH)
        val items = JSONArray()
        var totalSize = 0L
        val stack = ArrayDeque<File>()
        stack.add(root)

        val tempExts = setOf("tmp", "temp", "part", "crdownload")

        while (stack.isNotEmpty()) {
            val dir = stack.removeLast()
            if (isRestrictedAndroidDir(dir)) continue
            val children = dir.listFiles() ?: continue

            if (dir != root && children.isEmpty() && !PROTECTED_SYSTEM_FOLDERS.contains(dir.name.lowercase(Locale.ROOT))) {
                items.put(JSONObject().apply {
                    put("name", dir.name)
                    put("path", dir.absolutePath.replace('\\', '/'))
                    put("kind", "emptyDir")
                    put("size", 0L)
                    put("mtime", dir.lastModified())
                })
                continue
            }

            for (f in children) {
                if (f.isDirectory) {
                    if (f.name.equals(".thumbnails", ignoreCase = true)) {
                        val sz = computeDirSize(f)
                        totalSize += sz
                        items.put(JSONObject().apply {
                            put("name", "${f.parentFile?.name ?: ""}/${f.name}".trimStart('/'))
                            put("path", f.absolutePath.replace('\\', '/'))
                            put("kind", "thumbnails")
                            put("size", sz)
                            put("mtime", f.lastModified())
                        })
                    } else if (!isRestrictedAndroidDir(f)) {
                        stack.add(f)
                    }
                } else if (f.isFile) {
                    val ext = f.extension.lowercase(Locale.ROOT)
                    if (tempExts.contains(ext)) {
                        val sz = f.length()
                        totalSize += sz
                        items.put(JSONObject().apply {
                            put("name", f.name)
                            put("path", f.absolutePath.replace('\\', '/'))
                            put("kind", "temp")
                            put("size", sz)
                            put("mtime", f.lastModified())
                        })
                    }
                }
            }
        }

        return JSONObject().apply {
            put("items", items)
            put("totalSize", totalSize)
        }
    }

    private fun computeDirSize(dir: File): Long {
        var total = 0L
        val stack = ArrayDeque<File>()
        stack.add(dir)
        while (stack.isNotEmpty()) {
            val cur = stack.removeLast()
            val files = cur.listFiles() ?: continue
            for (f in files) {
                if (f.isDirectory) stack.add(f)
                else if (f.isFile) total += f.length()
            }
        }
        return total
    }

    fun cmdCleanJunk(context: Context, args: JSONObject): JSONObject {
        val pathsArr = args.optJSONArray("paths") ?: throw IllegalArgumentException("Lista de caminhos ausente")
        var deletedCount = 0
        var freedBytes = 0L
        val failedArr = JSONArray()
        val toScan = mutableListOf<String>()

        for (i in 0 until pathsArr.length()) {
            val raw = pathsArr.optString(i, "")
            try {
                val target = validatePath(raw)
                if (!target.exists()) {
                    deletedCount++
                    continue
                }
                val sz = if (target.isDirectory) computeDirSize(target) else target.length()
                if (deleteRecursively(target)) {
                    deletedCount++
                    freedBytes += sz
                    toScan.add(target.absolutePath)
                } else {
                    failedArr.put(JSONObject().apply {
                        put("path", raw)
                        put("error", "Não foi possível remover")
                    })
                }
            } catch (e: Exception) {
                failedArr.put(JSONObject().apply {
                    put("path", raw)
                    put("error", e.message ?: "Erro ao remover")
                })
            }
        }

        if (toScan.isNotEmpty()) {
            scanMediaPaths(context, toScan)
        }

        return JSONObject().apply {
            put("deleted", deletedCount)
            put("freedBytes", freedBytes)
            put("failed", failedArr)
        }
    }

    fun cmdInstalledApps(context: Context, args: JSONObject): JSONArray {
        val includeSystem = args.optBoolean("system", false)
        val pm = context.packageManager
        val packages: List<PackageInfo> = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            pm.getInstalledPackages(PackageManager.PackageInfoFlags.of(0L))
        } else {
            @Suppress("DEPRECATION")
            pm.getInstalledPackages(0)
        }

        val list = mutableListOf<JSONObject>()
        for (pkg in packages) {
            val appInfo = pkg.applicationInfo ?: continue
            val isSystem = (appInfo.flags and ApplicationInfo.FLAG_SYSTEM) != 0
            if (!includeSystem && isSystem) continue

            val label = pm.getApplicationLabel(appInfo).toString().ifBlank { pkg.packageName }
            val versionName = pkg.versionName ?: "1.0"
            val versionCode = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                pkg.longVersionCode
            } else {
                @Suppress("DEPRECATION")
                pkg.versionCode.toLong()
            }

            var totalBytes = try {
                File(appInfo.sourceDir).length()
            } catch (_: Exception) {
                0L
            }
            val splits = appInfo.splitSourceDirs
            if (splits != null) {
                for (sp in splits) {
                    totalBytes += try {
                        File(sp).length()
                    } catch (_: Exception) {
                        0L
                    }
                }
            }

            list.add(JSONObject().apply {
                put("package", pkg.packageName)
                put("name", label)
                put("version", versionName)
                put("versionCode", versionCode)
                put("size", totalBytes)
                put("system", isSystem)
                put("splitCount", splits?.size ?: 0)
            })
        }

        list.sortBy { it.optString("name", "").lowercase(Locale.ROOT) }
        val out = JSONArray()
        for (item in list) out.put(item)
        return out
    }

    fun generateAppIconBytes(context: Context, packageName: String): ByteArray {
        val pm = context.packageManager
        val drawable = pm.getApplicationIcon(packageName)
        val size = 72
        val bmp = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
        return try {
            val canvas = Canvas(bmp)
            drawable.setBounds(0, 0, size, size)
            drawable.draw(canvas)
            val out = ByteArrayOutputStream()
            bmp.compress(Bitmap.CompressFormat.PNG, 95, out)
            out.toByteArray()
        } finally {
            bmp.recycle()
        }
    }

    data class ResolvedApk(
        val appName: String,
        val version: String,
        val baseApk: File,
        val splitApks: List<File>
    )

    fun resolveApkInfo(context: Context, packageName: String): ResolvedApk {
        val pm = context.packageManager
        val pkgInfo = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            pm.getPackageInfo(packageName, PackageManager.PackageInfoFlags.of(0L))
        } else {
            @Suppress("DEPRECATION")
            pm.getPackageInfo(packageName, 0)
        }
        val appInfo = pkgInfo.applicationInfo
            ?: throw IllegalArgumentException("Aplicativo não encontrado: $packageName")
        val label = pm.getApplicationLabel(appInfo).toString().ifBlank { packageName }
        val version = pkgInfo.versionName ?: "1.0"
        val base = File(appInfo.sourceDir)
        if (!base.exists()) {
            throw IllegalStateException("APK base não acessível")
        }
        val splits = appInfo.splitSourceDirs?.map { File(it) }?.filter { it.exists() } ?: emptyList()
        return ResolvedApk(label, version, base, splits)
    }
}
