package local.hawk.files

import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.wifi.WifiInfo
import android.net.wifi.WifiManager
import android.os.BatteryManager
import android.os.Build
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.StatFs
import android.provider.Settings
import fi.iki.elonen.NanoHTTPD
import fi.iki.elonen.NanoWSD
import org.json.JSONObject
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.InputStream
import java.io.PipedInputStream
import java.io.PipedOutputStream
import java.nio.charset.StandardCharsets
import java.security.SecureRandom
import java.util.Locale
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.ScheduledExecutorService
import java.util.concurrent.ScheduledFuture
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream

object HawkConnectionManager {

    private const val PREFS_NAME = "hawk_prefs"
    private const val KEY_MODE = "connection_mode"
    private const val KEY_DEVICE_ID = "hawk_device_id"
    private const val BUFFER_SIZE = 64 * 1024
    const val DEFAULT_PORT = 53318
    private const val PORT_START = 53318
    private const val PORT_END = 53327
    private const val ACCESS_REQUEST_TIMEOUT_MS = 60_000L
    private const val UNCONSUMED_TOKEN_TTL_MS = 15_000L
    private const val PING_INTERVAL_MS = 5_000L
    private const val IDLE_TIMEOUT_MS = 40_000L
    private const val SOCKET_SO_TIMEOUT_MS = 70_000
    private const val MAX_REQUEST_BODY_BYTES = 16 * 1024

    enum class State {
        STOPPED,
        LISTENING,
        CONNECTED
    }

    data class TransferItem(
        val id: String,
        val name: String,
        val isUploadToPc: Boolean,
        val totalBytes: Long,
        @Volatile var doneBytes: Long
    )

    data class AccessRequest(
        val reqId: String,
        val pcId: String,
        val pcName: String,
        val peerIp: String,
        val latch: CountDownLatch,
        @Volatile var allowed: Boolean = false
    )

    private sealed class PendingDownload {
        data class Bytes(
            val data: ByteArray,
            val mime: String,
            val fileName: String
        ) : PendingDownload()

        data class FileXfer(
            val file: File,
            val mime: String,
            val fileName: String
        ) : PendingDownload()

        data class ApkXfer(
            val resolved: FileOperations.ResolvedApk,
            val outName: String,
            val hasSplits: Boolean
        ) : PendingDownload()
    }

    private data class PendingUpload(
        val id: String,
        val targetFile: File,
        val expectedSize: Long
    )

    interface Listener {
        fun onStateChanged(state: State, host: String, port: Int, error: String?)
        fun onTransfersChanged(list: List<TransferItem>)
        fun onModeChanged(mode: String)
        fun onLocalStatsUpdated(battery: Int, charging: Boolean, freeBytes: Long, totalBytes: Long)
        fun onPcHello(pcId: String, pcName: String)
        fun onAccessRequestShown(request: AccessRequest)
        fun onAccessRequestDismissed(reqId: String)
    }

    private val mainHandler = Handler(Looper.getMainLooper())
    private val workerPool = Executors.newCachedThreadPool()
    private val scheduler: ScheduledExecutorService = Executors.newSingleThreadScheduledExecutor()

    private val wsSendLock = Any()
    private val authLock = Any()
    private val accessLock = Any()
    private val standbyLock = Any()
    private var appContext: Context? = null
    private var localServer: HawkLocalServer? = null
    private var statusTask: ScheduledFuture<*>? = null
    private var pingTask: ScheduledFuture<*>? = null
    private var tokenExpiryTask: ScheduledFuture<*>? = null
    private var standbyTimeoutTask: ScheduledFuture<*>? = null

    private var activeWs: NanoWSD.WebSocket? = null
    private val lastWsRxMs = AtomicLong(0L)
    private val serverGen = AtomicLong(0L)
    private var activeAccessRequest: AccessRequest? = null

    @Volatile
    var isAppInForeground: Boolean = false

    @Volatile
    var state: State = State.STOPPED
        private set

    @Volatile
    var currentHost: String = ""
        private set

    @Volatile
    var currentPort: Int = PORT_START
        private set

    @Volatile
    var connectedPcId: String = ""
        private set

    @Volatile
    var connectedPcName: String = ""
        private set

    @Volatile
    private var activeSessionToken: String = ""

    @Volatile
    private var pendingAllowedPcId: String = ""

    @Volatile
    private var pendingAllowedPcName: String = ""

    @Volatile
    var listener: Listener? = null

    private val pendingDownloads = ConcurrentHashMap<String, PendingDownload>()
    private val pendingUploads = ConcurrentHashMap<String, PendingUpload>()
    private val activeTransfers = ConcurrentHashMap<String, TransferItem>()
    private val activeTransferCount = AtomicInteger(0)
    private var transferWakeLock: PowerManager.WakeLock? = null
    private val scanCancelFlag = AtomicBoolean(false)

    fun getOrCreateDeviceId(context: Context): String {
        val prefs = context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val existing = prefs.getString(KEY_DEVICE_ID, null)
        if (!existing.isNullOrBlank()) return existing
        val created = UUID.randomUUID().toString()
        prefs.edit().putString(KEY_DEVICE_ID, created).apply()
        return created
    }

    private fun constantTimeEquals(a: String, b: String): Boolean {
        if (a.length != b.length) return false
        var diff = 0
        for (i in a.indices) {
            diff = diff or (a[i].code xor b[i].code)
        }
        return diff == 0
    }

    fun getDeviceDisplayName(context: Context): String {
        val cr = context.contentResolver
        try {
            val globalName = Settings.Global.getString(cr, "device_name")
            if (!globalName.isNullOrBlank()) return globalName.trim()
        } catch (_: Exception) {}
        try {
            val btName = Settings.Secure.getString(cr, "bluetooth_name")
            if (!btName.isNullOrBlank()) return btName.trim()
        } catch (_: Exception) {}
        return Build.MODEL ?: "Android"
    }

    fun getSavedMode(context: Context): String {
        val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        return prefs.getString(KEY_MODE, "foreground") ?: "foreground"
    }

    fun setMode(context: Context, mode: String, notifyPc: Boolean = true) {
        val appCtx = context.applicationContext
        val normalized = if (mode == "background") "background" else "foreground"
        appCtx.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .edit()
            .putString(KEY_MODE, normalized)
            .apply()

        if (state == State.CONNECTED) {
            if (normalized == "background") {
                val label = connectedPcName.ifBlank { currentHost }
                HawkSyncService.start(appCtx, label)
            } else {
                cancelStandbyTimeout()
                HawkSyncService.stop(appCtx)
            }
            if (notifyPc) {
                sendStatusEvent(appCtx)
            }
        } else if (normalized == "foreground") {
            cancelStandbyTimeout()
        }

        mainHandler.post {
            listener?.onModeChanged(normalized)
        }
    }

    fun hasActiveSession(): Boolean = synchronized(authLock) { activeWs != null }

    fun getPendingAccessRequest(): AccessRequest? = synchronized(accessLock) { activeAccessRequest }

    fun onAppForeground(context: Context) {
        val ctx = context.applicationContext
        isAppInForeground = true
        cancelStandbyTimeout()
        HawkSyncService.cancelStandbyStoppedNotification(ctx)
        if (!hasActiveSession()) {
            HawkSyncService.stop(ctx)
        }
    }

    fun enterBackgroundStandby(context: Context) {
        val ctx = context.applicationContext
        val hasServer = synchronized(authLock) {
            appContext = ctx
            localServer != null
        }
        if (hasActiveSession() || isAppInForeground || getSavedMode(ctx) != "background" || !hasServer) {
            return
        }
        HawkSyncService.startStandby(ctx)
        startStandbyTimeout(ctx)
    }

    fun startStandbyTimeout(context: Context) {
        val ctx = context.applicationContext
        synchronized(standbyLock) {
            standbyTimeoutTask?.cancel(false)
            standbyTimeoutTask = scheduler.schedule({
                val shouldStop = synchronized(standbyLock) {
                    standbyTimeoutTask = null
                    !hasActiveSession() &&
                        !isAppInForeground &&
                        getSavedMode(ctx) == "background" &&
                        synchronized(authLock) { localServer != null }
                }
                if (shouldStop) {
                    // Notify first: with the task already removed, Android kills the process as soon as the service stops
                    HawkSyncService.showStandbyStoppedNotification(ctx)
                    stopServerInternal(ctx, sendBye = false)
                }
            }, 30, TimeUnit.SECONDS)
        }
    }

    fun cancelStandbyTimeout() {
        synchronized(standbyLock) {
            standbyTimeoutTask?.cancel(false)
            standbyTimeoutTask = null
        }
    }

    fun ensureServerRunning(context: Context) {
        val ctx = context.applicationContext
        if (isAppInForeground) {
            cancelStandbyTimeout()
            HawkSyncService.cancelStandbyStoppedNotification(ctx)
        }
        val alreadyBound = synchronized(authLock) {
            appContext = ctx
            localServer != null
        }
        if (alreadyBound) {
            val next = if (hasActiveSession()) State.CONNECTED else State.LISTENING
            if (state != next) {
                updateState(next, null)
            }
            return
        }

        val gen = serverGen.incrementAndGet()
        workerPool.execute {
            val srv = bindLocalServer()
            if (srv == null) {
                if (serverGen.get() == gen) {
                    updateState(
                        State.STOPPED,
                        "Não foi possível abrir a porta local (53318–53327) no celular."
                    )
                }
                return@execute
            }

            val shouldStop = synchronized(authLock) {
                if (serverGen.get() != gen || localServer != null) {
                    true
                } else {
                    localServer = srv
                    currentPort = srv.listeningPort
                    false
                }
            }
            if (shouldStop) {
                try {
                    srv.stop()
                } catch (_: Exception) {}
                return@execute
            }

            updateState(if (hasActiveSession()) State.CONNECTED else State.LISTENING, null)
        }
    }

    fun stopServerCompletely(context: Context) {
        val ctx = context.applicationContext
        workerPool.execute {
            stopServerInternal(ctx, sendBye = true)
        }
    }

    fun disconnect(context: Context, sendBye: Boolean = true) {
        val ctx = context.applicationContext
        workerPool.execute {
            closeSessionKeepServer(ctx, sendBye = sendBye)
        }
    }

    fun resolveAccessRequest(reqId: String, allow: Boolean) {
        val target = synchronized(accessLock) {
            val req = activeAccessRequest
            if (req != null && (reqId.isBlank() || req.reqId == reqId)) {
                req
            } else {
                null
            }
        } ?: return
        target.allowed = allow
        target.latch.countDown()
    }

    fun handleAccessRequest(session: NanoHTTPD.IHTTPSession): NanoHTTPD.Response {
        val ctx = appContext ?: return HawkLocalServer.emptyStatus(503, "Service Unavailable")
        if (hasActiveSession()) {
            return HawkLocalServer.emptyStatus(409, "Conflict")
        }

        val bodyText = readLimitedBody(session)
        val json = try {
            if (bodyText.isBlank()) JSONObject() else JSONObject(bodyText)
        } catch (_: Exception) {
            JSONObject()
        }
        val pcId = json.optString("pcId", "").trim().take(64)
        val pcName = json.optString("pcName", "").trim().take(40).ifBlank { "Computador" }
        val peerIp = session.remoteIpAddress?.takeIf { it.isNotBlank() }
            ?: session.headers["remote-addr"]
            ?: ""

        val req = AccessRequest(
            reqId = UUID.randomUUID().toString(),
            pcId = pcId,
            pcName = pcName,
            peerIp = peerIp,
            latch = CountDownLatch(1)
        )

        synchronized(accessLock) {
            if (hasActiveSession() || activeAccessRequest != null) {
                return HawkLocalServer.emptyStatus(409, "Conflict")
            }
            activeAccessRequest = req
        }

        mainHandler.post {
            listener?.onAccessRequestShown(req)
        }
        if (!isAppInForeground) {
            HawkSyncService.showAccessRequestNotification(ctx, req.reqId, pcName, peerIp)
        }

        val answered = try {
            req.latch.await(ACCESS_REQUEST_TIMEOUT_MS, TimeUnit.MILLISECONDS)
        } catch (_: InterruptedException) {
            false
        }

        synchronized(accessLock) {
            if (activeAccessRequest === req) {
                activeAccessRequest = null
            }
        }
        HawkSyncService.cancelAccessRequestNotification(ctx)
        mainHandler.post {
            listener?.onAccessRequestDismissed(req.reqId)
        }

        if (!answered) {
            return HawkLocalServer.emptyStatus(408, "Request Timeout")
        }
        if (!req.allowed) {
            return HawkLocalServer.emptyStatus(403, "Forbidden")
        }

        val issuedToken: String
        synchronized(authLock) {
            if (activeWs != null) {
                return HawkLocalServer.emptyStatus(409, "Conflict")
            }
            issuedToken = generateHexToken(32)
            activeSessionToken = issuedToken
            pendingAllowedPcId = pcId
            pendingAllowedPcName = pcName
        }

        // Expire unconsumed token if PC canceled before opening /ws
        tokenExpiryTask?.cancel(false)
        tokenExpiryTask = scheduler.schedule({
            synchronized(authLock) {
                if (activeWs == null && activeSessionToken == issuedToken) {
                    activeSessionToken = ""
                    pendingAllowedPcId = ""
                    pendingAllowedPcName = ""
                }
            }
        }, UNCONSUMED_TOKEN_TTL_MS, TimeUnit.MILLISECONDS)

        val deviceId = getOrCreateDeviceId(ctx)
        val model = "${Build.MANUFACTURER.replaceFirstChar { it.uppercase() }} ${Build.MODEL}".trim()
        val body = JSONObject().apply {
            put("app", "hawk-files")
            put("token", issuedToken)
            put("deviceId", deviceId)
            put("name", getDeviceDisplayName(ctx))
            put("model", model)
        }.toString()

        return NanoHTTPD.newFixedLengthResponse(
            NanoHTTPD.Response.Status.OK,
            "application/json",
            body
        )
    }

    private fun readLimitedBody(session: NanoHTTPD.IHTTPSession): String {
        val contentLen = session.headers["content-length"]?.toIntOrNull() ?: return ""
        if (contentLen <= 0 || contentLen > MAX_REQUEST_BODY_BYTES) return ""
        val input = session.inputStream ?: return ""
        val out = ByteArrayOutputStream(contentLen)
        val buf = ByteArray(1024)
        var remaining = contentLen
        while (remaining > 0) {
            val r = input.read(buf, 0, minOf(buf.size, remaining))
            if (r <= 0) break
            out.write(buf, 0, r)
            remaining -= r
        }
        return String(out.toByteArray(), StandardCharsets.UTF_8)
    }

    private fun bindLocalServer(): HawkLocalServer? {
        for (port in PORT_START..PORT_END) {
            val srv = HawkLocalServer(port)
            try {
                srv.start(SOCKET_SO_TIMEOUT_MS, true)
                return srv
            } catch (_: Exception) {
                try {
                    srv.stop()
                } catch (_: Exception) {}
            }
        }
        return null
    }

    private fun closeSessionKeepServer(ctx: Context, sendBye: Boolean) {
        statusTask?.cancel(false)
        statusTask = null
        pingTask?.cancel(false)
        pingTask = null
        tokenExpiryTask?.cancel(false)
        tokenExpiryTask = null
        scanCancelFlag.set(true)

        val wsToClose: NanoWSD.WebSocket?
        val hasServer: Boolean
        synchronized(authLock) {
            wsToClose = activeWs
            activeWs = null
            activeSessionToken = ""
            pendingAllowedPcId = ""
            pendingAllowedPcName = ""
            hasServer = localServer != null
        }
        connectedPcId = ""
        connectedPcName = ""
        currentHost = ""

        closeWebSocketQuietly(wsToClose, sendBye)
        clearRuntimeTransfers(ctx)

        if (!isAppInForeground && getSavedMode(ctx) == "background" && hasServer) {
            HawkSyncService.startStandby(ctx)
            startStandbyTimeout(ctx)
        } else {
            cancelStandbyTimeout()
            HawkSyncService.stop(ctx)
        }

        val next = if (hasServer) State.LISTENING else State.STOPPED
        updateState(next, null)
    }

    private fun stopServerInternal(ctx: Context, sendBye: Boolean) {
        cancelStandbyTimeout()
        serverGen.incrementAndGet()
        statusTask?.cancel(false)
        statusTask = null
        pingTask?.cancel(false)
        pingTask = null
        tokenExpiryTask?.cancel(false)
        tokenExpiryTask = null
        scanCancelFlag.set(true)

        val reqPending = synchronized(accessLock) {
            val r = activeAccessRequest
            activeAccessRequest = null
            r
        }
        if (reqPending != null) {
            reqPending.allowed = false
            reqPending.latch.countDown()
        }
        HawkSyncService.cancelAccessRequestNotification(ctx)

        val wsToClose: NanoWSD.WebSocket?
        val srvToStop: HawkLocalServer?
        synchronized(authLock) {
            wsToClose = activeWs
            activeWs = null
            srvToStop = localServer
            localServer = null
            activeSessionToken = ""
            pendingAllowedPcId = ""
            pendingAllowedPcName = ""
        }
        connectedPcId = ""
        connectedPcName = ""
        currentHost = ""
        currentPort = PORT_START

        closeWebSocketQuietly(wsToClose, sendBye)
        if (srvToStop != null) {
            try {
                srvToStop.stop()
            } catch (_: Exception) {}
        }

        clearRuntimeTransfers(ctx)
        HawkSyncService.stop(ctx)
        updateState(State.STOPPED, null)
    }

    private fun closeWebSocketQuietly(ws: NanoWSD.WebSocket?, sendBye: Boolean) {
        if (ws == null) return
        if (sendBye && state == State.CONNECTED) {
            try {
                synchronized(wsSendLock) {
                    ws.send(JSONObject().put("event", "bye").toString())
                }
            } catch (_: Exception) {}
        }
        try {
            ws.close(NanoWSD.WebSocketFrame.CloseCode.NormalClosure, "Disconnected", false)
        } catch (_: Exception) {}
    }

    private fun clearRuntimeTransfers(ctx: Context) {
        pendingDownloads.clear()
        pendingUploads.clear()
        activeTransfers.clear()
        activeTransferCount.set(0)
        releaseTransferWakeLock()
        notifyTransfers()
        HawkSyncService.cancelAccessRequestNotification(ctx)
    }

    private fun extractSessionToken(session: NanoHTTPD.IHTTPSession): String {
        val queryTok = session.parameters["t"]?.firstOrNull()?.trim()
        if (!queryTok.isNullOrEmpty()) return queryTok
        return session.headers["x-hawk-token"]?.trim().orEmpty()
    }

    fun authorizeSessionRequest(session: NanoHTTPD.IHTTPSession): Boolean {
        val candidate = extractSessionToken(session)
        if (candidate.isEmpty()) return false
        val expected = synchronized(authLock) { activeSessionToken }
        return expected.isNotEmpty() && constantTimeEquals(expected, candidate)
    }

    fun onWebSocketOpened(ws: NanoWSD.WebSocket, peerIp: String): Boolean {
        val ctx = appContext ?: return false
        synchronized(authLock) {
            if (activeWs != null) {
                return false
            }
            activeWs = ws
            connectedPcId = pendingAllowedPcId
            connectedPcName = pendingAllowedPcName.ifBlank { "Computador" }
        }

        cancelStandbyTimeout()
        tokenExpiryTask?.cancel(false)
        tokenExpiryTask = null
        lastWsRxMs.set(System.currentTimeMillis())
        currentHost = peerIp
        HawkSyncService.cancelAccessRequestNotification(ctx)
        HawkSyncService.cancelStandbyStoppedNotification(ctx)
        updateState(State.CONNECTED, null)

        sendHelloEvent(ctx)
        sendStatusEvent(ctx)
        startPeriodicStatusAndKeepalive(ctx, ws)

        if (getSavedMode(ctx) == "background") {
            HawkSyncService.start(ctx, connectedPcName.ifBlank { currentHost })
        }
        return true
    }

    fun onWebSocketPong(ws: NanoWSD.WebSocket) {
        if (ws === activeWs) {
            lastWsRxMs.set(System.currentTimeMillis())
        }
    }

    fun onWebSocketMessage(ws: NanoWSD.WebSocket, text: String) {
        val ctx = appContext ?: return
        if (ws !== activeWs) return
        lastWsRxMs.set(System.currentTimeMillis())
        workerPool.execute {
            handleIncomingMessage(ctx, ws, text)
        }
    }

    fun onWebSocketClosed(ws: NanoWSD.WebSocket) {
        val ctx = appContext ?: return
        val wasActive = synchronized(authLock) { activeWs === ws }
        if (wasActive) {
            closeSessionKeepServer(ctx, sendBye = false)
        }
    }

    private fun startPeriodicStatusAndKeepalive(ctx: Context, ws: NanoWSD.WebSocket) {
        statusTask?.cancel(false)
        statusTask = scheduler.scheduleAtFixedRate({
            if (state == State.CONNECTED && activeWs === ws) {
                sendStatusEvent(ctx)
            }
        }, 30, 30, TimeUnit.SECONDS)

        pingTask?.cancel(false)
        pingTask = scheduler.scheduleAtFixedRate({
            if (activeWs !== ws) return@scheduleAtFixedRate
            val idle = System.currentTimeMillis() - lastWsRxMs.get()
            if (idle > IDLE_TIMEOUT_MS) {
                closeSessionKeepServer(ctx, sendBye = false)
                return@scheduleAtFixedRate
            }
            try {
                synchronized(wsSendLock) {
                    ws.ping(byteArrayOf(1, 2, 3, 4))
                }
            } catch (_: Exception) {
                closeSessionKeepServer(ctx, sendBye = false)
            }
        }, PING_INTERVAL_MS, PING_INTERVAL_MS, TimeUnit.MILLISECONDS)
    }

    private fun wsSend(jsonText: String) {
        val ws = synchronized(authLock) { activeWs } ?: return
        try {
            synchronized(wsSendLock) {
                ws.send(jsonText)
            }
        } catch (_: Exception) {}
    }

    private fun updateState(newState: State, error: String?) {
        state = newState
        val h = currentHost
        val p = currentPort
        mainHandler.post {
            listener?.onStateChanged(newState, h, p, error)
        }
    }

    private fun sendHelloEvent(context: Context) {
        val model = "${Build.MANUFACTURER.replaceFirstChar { it.uppercase() }} ${Build.MODEL}".trim()
        val displayName = getDeviceDisplayName(context)
        val deviceId = getOrCreateDeviceId(context)
        val data = JSONObject().apply {
            put("name", displayName)
            put("model", model)
            put("android", Build.VERSION.RELEASE ?: "${Build.VERSION.SDK_INT}")
            put("app", "1.4")
            put("mode", getSavedMode(context))
            put("deviceId", deviceId)
        }
        val payload = JSONObject().apply {
            put("event", "hello")
            put("data", data)
        }
        wsSend(payload.toString())
    }

    fun collectDeviceStatus(context: Context): JSONObject {
        val bm = context.getSystemService(Context.BATTERY_SERVICE) as? BatteryManager
        val batPct = bm?.getIntProperty(BatteryManager.BATTERY_PROPERTY_CAPACITY)?.coerceIn(0, 100) ?: 100
        val batteryIntent = context.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
        val statusInt = batteryIntent?.getIntExtra(BatteryManager.EXTRA_STATUS, -1) ?: -1
        val charging = statusInt == BatteryManager.BATTERY_STATUS_CHARGING ||
            statusInt == BatteryManager.BATTERY_STATUS_FULL

        val storageDir = Environment.getExternalStorageDirectory()
        val stat = StatFs(storageDir.path)
        val totalBytes = stat.totalBytes
        val freeBytes = stat.availableBytes

        mainHandler.post {
            listener?.onLocalStatsUpdated(batPct, charging, freeBytes, totalBytes)
        }

        return JSONObject().apply {
            put("battery", batPct)
            put("charging", charging)
            put("storageTotal", totalBytes)
            put("storageFree", freeBytes)
            put("mode", getSavedMode(context))
            put("name", getDeviceDisplayName(context))
        }
    }

    private fun sendStatusEvent(context: Context) {
        try {
            val data = collectDeviceStatus(context)
            val ev = JSONObject().apply {
                put("event", "status")
                put("data", data)
            }
            wsSend(ev.toString())
        } catch (_: Exception) {}
    }

    private fun handleIncomingMessage(context: Context, ws: NanoWSD.WebSocket, text: String) {
        if (ws !== activeWs) return
        val msg = try {
            JSONObject(text)
        } catch (_: Exception) {
            return
        }

        val ev = msg.optString("event", "")
        if (ev.isNotEmpty()) {
            val data = msg.optJSONObject("data") ?: JSONObject()
            if (ev == "hello") {
                val pcId = data.optString("pcId", "")
                val remotePcName = data.optString("pcName", "Computador").trim().take(40)
                val displayPcName = remotePcName.ifBlank { "Computador" }
                connectedPcId = pcId
                connectedPcName = displayPcName
                if (getSavedMode(context) == "background") {
                    HawkSyncService.start(context, displayPcName.ifBlank { currentHost })
                }
                mainHandler.post {
                    listener?.onPcHello(pcId, displayPcName)
                }
            }
            return
        }

        val id = msg.optLong("id", -1L)
        val cmd = msg.optString("cmd", "")
        val args = msg.optJSONObject("args") ?: JSONObject()

        if (id < 0 || cmd.isEmpty()) return

        try {
            val data: Any = when (cmd) {
                "status" -> collectDeviceStatus(context)
                "list" -> FileOperations.cmdList(args)
                "listTree" -> FileOperations.cmdListTree(args)
                "search" -> FileOperations.cmdSearch(args)
                "largeFiles" -> FileOperations.cmdLargeFiles(args)
                "duplicates" -> {
                    scanCancelFlag.set(false)
                    FileOperations.cmdDuplicates(args, scanCancelFlag) { done, total, label ->
                        sendProgressEvent("duplicates", done, total, label)
                    }
                }
                "cancelScan" -> {
                    scanCancelFlag.set(true)
                    JSONObject().put("canceled", true)
                }
                "junk" -> FileOperations.cmdJunk()
                "cleanJunk" -> FileOperations.cmdCleanJunk(context, args)
                "media" -> FileOperations.cmdMedia(context, args)
                "apps" -> FileOperations.cmdApps()
                "appMedia" -> FileOperations.cmdAppMedia(args)
                "installedApps" -> FileOperations.cmdInstalledApps(context, args)
                "appIcon" -> handleAppIconCommand(context, args)
                "sendApk" -> handleSendApkCommand(context, args)
                "netInfo" -> collectNetInfo(context)
                "mkdir" -> FileOperations.cmdMkdir(args)
                "rename" -> FileOperations.cmdRename(context, args)
                "delete" -> FileOperations.cmdDelete(context, args)
                "move" -> FileOperations.cmdMoveOrCopy(context, args, isMove = true)
                "copy" -> FileOperations.cmdMoveOrCopy(context, args, isMove = false)
                "thumb" -> handleThumbCommand(args)
                "send" -> handleSendCommand(args)
                "receive" -> handleReceiveCommand(args)
                "setMode" -> {
                    val m = args.optString("mode", "foreground")
                    setMode(context, m, notifyPc = false)
                    JSONObject().put("mode", getSavedMode(context))
                }
                else -> throw IllegalArgumentException("Comando desconhecido: $cmd")
            }

            val resp = JSONObject().apply {
                put("id", id)
                put("ok", true)
                put("data", data)
            }
            wsSend(resp.toString())
        } catch (e: Exception) {
            val errResp = JSONObject().apply {
                put("id", id)
                put("ok", false)
                put("error", e.message ?: "Erro ao executar $cmd")
            }
            wsSend(errResp.toString())
        }
    }

    private fun sendProgressEvent(job: String, done: Int, total: Int, label: String) {
        val ev = JSONObject().apply {
            put("event", "progress")
            put("data", JSONObject().apply {
                put("job", job)
                put("done", done)
                put("total", total)
                put("label", label)
            })
        }
        wsSend(ev.toString())
    }

    @Suppress("DEPRECATION")
    private fun collectNetInfo(context: Context): JSONObject {
        var freqMhz = 0
        var linkMbps = 0
        var rssi = 0

        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                val cm = context.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
                val caps = cm?.getNetworkCapabilities(cm.activeNetwork)
                val info = caps?.transportInfo as? WifiInfo
                if (info != null) {
                    freqMhz = info.frequency
                    linkMbps = info.linkSpeed
                    rssi = info.rssi
                }
            }
            if (freqMhz <= 0) {
                val wm = context.applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
                val info = wm?.connectionInfo
                if (info != null) {
                    freqMhz = info.frequency
                    linkMbps = info.linkSpeed
                    rssi = info.rssi
                }
            }
        } catch (_: Exception) {}

        val band = when {
            freqMhz >= 5900 -> "6 GHz"
            freqMhz >= 3000 -> "5 GHz"
            freqMhz > 0 -> "2.4 GHz"
            else -> ""
        }

        return JSONObject().apply {
            put("band", band)
            put("freqMhz", freqMhz)
            put("linkMbps", linkMbps)
            put("rssi", rssi)
        }
    }

    private fun handleThumbCommand(args: JSONObject): JSONObject {
        val path = args.optString("path", "")
        val size = args.optInt("size", 256).coerceIn(64, 1024)
        val xfer = args.optString("xfer", "").ifBlank { UUID.randomUUID().toString().replace("-", "") }

        val file = FileOperations.validatePath(path)
        if (!file.exists() || !file.isFile) {
            throw IllegalArgumentException("Arquivo não encontrado para miniatura")
        }

        val thumbBytes = FileOperations.generateThumbnailBytes(file, size)
        pendingDownloads[xfer] = PendingDownload.Bytes(thumbBytes, "image/jpeg", "thumb.jpg")
        return JSONObject().apply {
            put("xfer", xfer)
            put("size", thumbBytes.size)
        }
    }

    private fun handleAppIconCommand(context: Context, args: JSONObject): JSONObject {
        val pkg = args.optString("package", "")
        val xfer = args.optString("xfer", "").ifBlank { UUID.randomUUID().toString().replace("-", "") }
        val iconBytes = FileOperations.generateAppIconBytes(context, pkg)
        pendingDownloads[xfer] = PendingDownload.Bytes(iconBytes, "image/png", "$pkg.png")
        return JSONObject().apply {
            put("xfer", xfer)
            put("size", iconBytes.size)
        }
    }

    private fun handleSendApkCommand(context: Context, args: JSONObject): JSONObject {
        val pkg = args.optString("package", "")
        val xfer = args.optString("xfer", "").ifBlank { args.optString("xferId", "") }
        if (xfer.isBlank()) throw IllegalArgumentException("Identificador xfer ausente")

        val resolved = FileOperations.resolveApkInfo(context, pkg)
        val hasSplits = resolved.splitApks.isNotEmpty()
        val totalLen = if (!hasSplits) {
            resolved.baseApk.length()
        } else {
            resolved.baseApk.length() + resolved.splitApks.sumOf { it.length() }
        }
        val outName = "${resolved.appName}_${resolved.version}.${if (hasSplits) "apks" else "apk"}"
        pendingDownloads[xfer] = PendingDownload.ApkXfer(resolved, outName, hasSplits)

        return JSONObject().apply {
            put("xfer", xfer)
            put("split", hasSplits)
            put("name", outName)
            put("size", totalLen)
        }
    }

    private fun handleSendCommand(args: JSONObject): JSONObject {
        val path = args.optString("path", "")
        val xfer = args.optString("xfer", "")
        if (xfer.isBlank()) throw IllegalArgumentException("Identificador xfer ausente")

        val file = FileOperations.validatePath(path)
        if (!file.exists() || !file.isFile) {
            throw IllegalArgumentException("Arquivo não encontrado: ${file.name}")
        }

        val mime = FileOperations.guessMime(file)
        pendingDownloads[xfer] = PendingDownload.FileXfer(file, mime, file.name)
        return JSONObject().apply {
            put("xfer", xfer)
            put("size", file.length())
            put("name", file.name)
            put("mime", mime)
        }
    }

    private fun handleReceiveCommand(args: JSONObject): JSONObject {
        val xfer = args.optString("xfer", "")
        val destDirPath = args.optString("dest", FileOperations.ROOT_PATH)
        val desiredName = args.optString("name", "arquivo")
        val expectedSize = args.optLong("size", 0L)

        if (xfer.isBlank()) throw IllegalArgumentException("Identificador xfer ausente")
        val destDir = FileOperations.validatePath(destDirPath)
        if (!destDir.exists() && !destDir.mkdirs()) {
            throw IllegalStateException("Não foi possível criar a pasta de destino")
        }

        val targetFile = FileOperations.uniqueDestinationFile(destDir, desiredName)
        pendingUploads[xfer] = PendingUpload(xfer, targetFile, expectedSize)

        return JSONObject().apply {
            put("xfer", xfer)
            put("path", targetFile.absolutePath.replace('\\', '/'))
            put("name", targetFile.name)
        }
    }

    fun handleServeXfer(xferId: String, session: NanoHTTPD.IHTTPSession): NanoHTTPD.Response {
        val ctx = appContext ?: return HawkLocalServer.emptyStatus(500, "No Context")
        val pending = pendingDownloads[xferId] ?: return HawkLocalServer.emptyStatus(404, "Not Found")

        return when (pending) {
            is PendingDownload.Bytes -> {
                pendingDownloads.remove(xferId)
                NanoHTTPD.newFixedLengthResponse(
                    NanoHTTPD.Response.Status.OK,
                    pending.mime,
                    ByteArrayInputStream(pending.data),
                    pending.data.size.toLong()
                ).apply {
                    addHeader("Content-Disposition", "attachment; filename=\"${sanitizeHeaderName(pending.fileName)}\"")
                }
            }
            is PendingDownload.FileXfer -> {
                serveFileWithRange(ctx, xferId, pending, session)
            }
            is PendingDownload.ApkXfer -> {
                pendingDownloads.remove(xferId)
                serveApkXfer(ctx, xferId, pending)
            }
        }
    }

    private fun serveFileWithRange(
        ctx: Context,
        xferId: String,
        pending: PendingDownload.FileXfer,
        session: NanoHTTPD.IHTTPSession
    ): NanoHTTPD.Response {
        val file = pending.file
        if (!file.exists() || !file.isFile) {
            pendingDownloads.remove(xferId)
            return HawkLocalServer.emptyStatus(404, "Not Found")
        }
        val total = file.length()
        val rangeHdr = session.headers["range"]
        if (rangeHdr.isNullOrBlank()) {
            pendingDownloads.remove(xferId)
        }

        if (!rangeHdr.isNullOrBlank() && total > 0L) {
            val range = parseByteRange(rangeHdr, total)
                ?: return HawkLocalServer.emptyStatus(416, "Range Not Satisfiable").apply {
                    addHeader("Content-Range", "bytes */$total")
                }
            val (start, end) = range
            val chunkLen = end - start + 1
            val fis = FileInputStream(file)
            skipFully(fis, start)
            val bounded = BoundedProgressInputStream(
                inner = fis,
                maxBytes = chunkLen,
                onProgress = {},
                onDone = {}
            )
            return NanoHTTPD.newFixedLengthResponse(
                NanoHTTPD.Response.Status.PARTIAL_CONTENT,
                pending.mime,
                bounded,
                chunkLen
            ).apply {
                addHeader("Accept-Ranges", "bytes")
                addHeader("Content-Range", "bytes $start-$end/$total")
                addHeader("Content-Disposition", "attachment; filename=\"${sanitizeHeaderName(pending.fileName)}\"")
            }
        }

        val item = TransferItem(
            id = xferId,
            name = pending.fileName,
            isUploadToPc = true,
            totalBytes = total,
            doneBytes = 0L
        )
        onTransferStart(ctx, item)

        val fis = FileInputStream(file)
        val tracked = BoundedProgressInputStream(
            inner = fis,
            maxBytes = total,
            onProgress = { done ->
                item.doneBytes = done
                notifyTransfers()
            },
            onDone = {
                onTransferEnd(item.id)
            }
        )

        return NanoHTTPD.newFixedLengthResponse(
            NanoHTTPD.Response.Status.OK,
            pending.mime,
            tracked,
            total
        ).apply {
            addHeader("Accept-Ranges", "bytes")
            addHeader("Content-Disposition", "attachment; filename=\"${sanitizeHeaderName(pending.fileName)}\"")
        }
    }

    private fun serveApkXfer(
        ctx: Context,
        xferId: String,
        pending: PendingDownload.ApkXfer
    ): NanoHTTPD.Response {
        val resolved = pending.resolved
        if (!pending.hasSplits) {
            val total = resolved.baseApk.length()
            val item = TransferItem(xferId, pending.outName, true, total, 0L)
            onTransferStart(ctx, item)
            val tracked = BoundedProgressInputStream(
                inner = FileInputStream(resolved.baseApk),
                maxBytes = total,
                onProgress = { done ->
                    item.doneBytes = done
                    notifyTransfers()
                },
                onDone = { onTransferEnd(item.id) }
            )
            return NanoHTTPD.newFixedLengthResponse(
                NanoHTTPD.Response.Status.OK,
                "application/vnd.android.package-archive",
                tracked,
                total
            ).apply {
                addHeader("Content-Disposition", "attachment; filename=\"${sanitizeHeaderName(pending.outName)}\"")
            }
        }

        val totalEst = resolved.baseApk.length() + resolved.splitApks.sumOf { it.length() }
        val item = TransferItem(xferId, pending.outName, true, totalEst, 0L)
        onTransferStart(ctx, item)

        val pipedIn = PipedInputStream(BUFFER_SIZE)
        val pipedOut = PipedOutputStream(pipedIn)
        workerPool.execute {
            try {
                ZipOutputStream(pipedOut).use { zos ->
                    zos.setLevel(0)
                    val allApks = listOf(resolved.baseApk) + resolved.splitApks
                    var sent = 0L
                    var lastUi = System.currentTimeMillis()
                    val buf = ByteArray(BUFFER_SIZE)
                    for (apkFile in allApks) {
                        zos.putNextEntry(ZipEntry(apkFile.name))
                        FileInputStream(apkFile).use { input ->
                            while (true) {
                                val r = input.read(buf)
                                if (r <= 0) break
                                zos.write(buf, 0, r)
                                sent += r
                                item.doneBytes = sent
                                val now = System.currentTimeMillis()
                                if (now - lastUi >= 150) {
                                    notifyTransfers()
                                    lastUi = now
                                }
                            }
                        }
                        zos.closeEntry()
                    }
                    zos.finish()
                }
            } catch (_: Exception) {
                try {
                    pipedOut.close()
                } catch (_: Exception) {}
            } finally {
                onTransferEnd(item.id)
            }
        }

        return NanoHTTPD.newChunkedResponse(
            NanoHTTPD.Response.Status.OK,
            "application/zip",
            pipedIn
        ).apply {
            addHeader("Content-Disposition", "attachment; filename=\"${sanitizeHeaderName(pending.outName)}\"")
        }
    }

    fun handleReceiveXfer(xferId: String, session: NanoHTTPD.IHTTPSession): NanoHTTPD.Response {
        val ctx = appContext ?: return HawkLocalServer.emptyStatus(500, "No Context")
        val pending = pendingUploads.remove(xferId)
            ?: return HawkLocalServer.emptyStatus(404, "Not Found")

        val contentLength = session.headers["content-length"]?.toLongOrNull()
        if (contentLength == null || contentLength < 0L) {
            return HawkLocalServer.emptyStatus(411, "Length Required")
        }

        val item = TransferItem(
            id = xferId,
            name = pending.targetFile.name,
            isUploadToPc = false,
            totalBytes = if (contentLength > 0L) contentLength else pending.expectedSize,
            doneBytes = 0L
        )
        onTransferStart(ctx, item)

        return try {
            val input = session.inputStream
            FileOutputStream(pending.targetFile).use { output ->
                val buf = ByteArray(BUFFER_SIZE)
                var remaining = contentLength
                var received = 0L
                var lastUi = System.currentTimeMillis()
                while (remaining > 0L) {
                    val toRead = minOf(buf.size.toLong(), remaining).toInt()
                    val r = input.read(buf, 0, toRead)
                    if (r < 0) {
                        throw java.io.EOFException("Fluxo encerrado antes do Content-Length")
                    }
                    if (r == 0) continue
                    output.write(buf, 0, r)
                    remaining -= r
                    received += r
                    item.doneBytes = received
                    val now = System.currentTimeMillis()
                    if (now - lastUi >= 150) {
                        notifyTransfers()
                        lastUi = now
                    }
                }
                output.flush()
            }

            FileOperations.scanMediaPaths(ctx, listOf(pending.targetFile.absolutePath))
            val body = JSONObject().apply {
                put("ok", true)
                put("path", pending.targetFile.absolutePath.replace('\\', '/'))
                put("name", pending.targetFile.name)
            }.toString()
            NanoHTTPD.newFixedLengthResponse(NanoHTTPD.Response.Status.OK, "application/json", body)
        } catch (_: Exception) {
            try {
                if (pending.targetFile.exists()) pending.targetFile.delete()
            } catch (_: Exception) {}
            HawkLocalServer.emptyStatus(500, "Internal Error")
        } finally {
            onTransferEnd(item.id)
        }
    }

    private fun parseByteRange(header: String, total: Long): Pair<Long, Long>? {
        val raw = header.trim()
        if (!raw.startsWith("bytes=")) return null
        val part = raw.removePrefix("bytes=").substringBefore(',').trim()
        val dash = part.indexOf('-')
        if (dash < 0) return null
        val startStr = part.substring(0, dash).trim()
        val endStr = part.substring(dash + 1).trim()
        return if (startStr.isEmpty()) {
            val suffix = endStr.toLongOrNull() ?: return null
            if (suffix <= 0L) return null
            val start = (total - suffix).coerceAtLeast(0L)
            Pair(start, total - 1L)
        } else {
            val start = startStr.toLongOrNull() ?: return null
            if (start < 0L || start >= total) return null
            val end = if (endStr.isEmpty()) total - 1L else (endStr.toLongOrNull() ?: return null).coerceAtMost(total - 1L)
            if (start <= end) Pair(start, end) else null
        }
    }

    private fun skipFully(input: InputStream, bytesToSkip: Long) {
        var remaining = bytesToSkip
        val skipBuf = ByteArray(8192)
        while (remaining > 0L) {
            val skipped = input.skip(remaining)
            if (skipped > 0L) {
                remaining -= skipped
            } else {
                val r = input.read(skipBuf, 0, minOf(skipBuf.size.toLong(), remaining).toInt())
                if (r < 0) break
                remaining -= r
            }
        }
    }

    private fun sanitizeHeaderName(name: String): String {
        return name.replace('"', '_').replace('\r', '_').replace('\n', '_')
    }

    private fun generateHexToken(numBytes: Int): String {
        val b = ByteArray(numBytes)
        SecureRandom().nextBytes(b)
        val sb = StringBuilder(numBytes * 2)
        for (x in b) {
            sb.append(String.format(Locale.ROOT, "%02x", x.toInt() and 0xff))
        }
        return sb.toString()
    }

    private fun onTransferStart(context: Context, item: TransferItem) {
        activeTransfers[item.id] = item
        if (activeTransferCount.incrementAndGet() == 1) {
            acquireTransferWakeLock(context)
        }
        notifyTransfers()
    }

    private fun onTransferEnd(id: String) {
        activeTransfers.remove(id)
        if (activeTransferCount.decrementAndGet() <= 0) {
            activeTransferCount.set(0)
            releaseTransferWakeLock()
        }
        notifyTransfers()
    }

    @Synchronized
    private fun acquireTransferWakeLock(context: Context) {
        try {
            if (transferWakeLock == null) {
                val pm = context.getSystemService(Context.POWER_SERVICE) as? PowerManager
                transferWakeLock = pm?.newWakeLock(
                    PowerManager.PARTIAL_WAKE_LOCK,
                    "HawkArquivos::TransferWakeLock"
                )?.apply {
                    setReferenceCounted(false)
                }
            }
            if (transferWakeLock?.isHeld == false) {
                transferWakeLock?.acquire(60 * 60 * 1000L)
            }
        } catch (_: Exception) {}
    }

    @Synchronized
    private fun releaseTransferWakeLock() {
        try {
            if (transferWakeLock?.isHeld == true) {
                transferWakeLock?.release()
            }
        } catch (_: Exception) {}
    }

    private fun notifyTransfers() {
        val snapshot = activeTransfers.values.toList()
        mainHandler.post {
            listener?.onTransfersChanged(snapshot)
        }
    }
}
