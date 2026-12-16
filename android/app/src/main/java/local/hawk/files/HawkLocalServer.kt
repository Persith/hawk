package local.hawk.files

import fi.iki.elonen.NanoHTTPD
import fi.iki.elonen.NanoWSD
import java.io.ByteArrayInputStream
import java.io.FilterInputStream
import java.io.IOException
import java.io.InputStream

/**
 * Embedded NanoHTTPD + NanoWSD server running on the phone (ports 53318..53327).
 * Accepts manual-IP access requests on POST /hawk/request and serves a single PC session at a time.
 */
class HawkLocalServer(port: Int) : NanoWSD(port) {

    override fun serve(session: IHTTPSession): Response {
        val path = session.uri ?: "/"

        // Intercept /ws before NanoWSD upgrades the socket so unauthorized or duplicate PCs get 401/409
        if (path == "/ws") {
            if (!HawkConnectionManager.authorizeSessionRequest(session)) {
                return emptyStatus(401, "Unauthorized")
            }
            if (HawkConnectionManager.hasActiveSession()) {
                return emptyStatus(409, "Conflict")
            }
            return super.serve(session)
        }

        if (session.method == Method.POST && path == "/hawk/request") {
            return HawkConnectionManager.handleAccessRequest(session)
        }

        if (path.startsWith("/xfer/")) {
            if (!HawkConnectionManager.authorizeSessionRequest(session)) {
                return emptyStatus(401, "Unauthorized")
            }
            val xferId = path.removePrefix("/xfer/").trim('/')
            if (xferId.isEmpty() || xferId.contains('/')) {
                return emptyStatus(400, "Bad Request")
            }
            return when (session.method) {
                Method.GET -> HawkConnectionManager.handleServeXfer(xferId, session)
                Method.POST -> HawkConnectionManager.handleReceiveXfer(xferId, session)
                else -> emptyStatus(405, "Method Not Allowed")
            }
        }

        return emptyStatus(404, "Not Found")
    }

    override fun openWebSocket(handshake: IHTTPSession): WebSocket {
        val peerIp = handshake.remoteIpAddress?.takeIf { it.isNotBlank() }
            ?: handshake.headers["remote-addr"]
            ?: ""
        return SessionWebSocket(handshake, peerIp)
    }

    private inner class SessionWebSocket(
        handshake: IHTTPSession,
        private val peerIp: String
    ) : WebSocket(handshake) {

        override fun onOpen() {
            if (!HawkConnectionManager.onWebSocketOpened(this, peerIp)) {
                try {
                    close(WebSocketFrame.CloseCode.PolicyViolation, "Outro PC conectado", false)
                } catch (_: Exception) {}
            }
        }

        override fun onMessage(message: WebSocketFrame) {
            HawkConnectionManager.onWebSocketMessage(this, message.textPayload ?: "")
        }

        override fun onPong(pong: WebSocketFrame) {
            HawkConnectionManager.onWebSocketPong(this)
        }

        override fun onClose(
            code: WebSocketFrame.CloseCode,
            reason: String,
            initiatedByRemote: Boolean
        ) {
            HawkConnectionManager.onWebSocketClosed(this)
        }

        override fun onException(exception: IOException) {
            HawkConnectionManager.onWebSocketClosed(this)
        }
    }

    companion object {
        fun status(code: Int, desc: String): Response.IStatus = object : Response.IStatus {
            override fun getRequestStatus(): Int = code
            override fun getDescription(): String = "$code $desc"
        }

        fun emptyStatus(code: Int, desc: String): Response {
            return NanoHTTPD.newFixedLengthResponse(
                status(code, desc),
                "text/plain",
                ByteArrayInputStream(ByteArray(0)),
                0L
            )
        }
    }
}

/** Bounded InputStream used for HTTP Range responses and transfer progress reporting. */
class BoundedProgressInputStream(
    inner: InputStream,
    private val maxBytes: Long,
    private val onProgress: (Long) -> Unit,
    private val onDone: () -> Unit
) : FilterInputStream(inner) {

    private var readTotal = 0L
    private var lastNotifyMs = 0L
    private var finished = false

    override fun read(): Int {
        if (readTotal >= maxBytes) {
            markFinished()
            return -1
        }
        val b = super.read()
        if (b < 0) {
            markFinished()
            return -1
        }
        readTotal += 1
        maybeNotify()
        return b
    }

    override fun read(b: ByteArray, off: Int, len: Int): Int {
        if (readTotal >= maxBytes) {
            markFinished()
            return -1
        }
        val toRead = minOf(len.toLong(), maxBytes - readTotal).toInt()
        val n = super.read(b, off, toRead)
        if (n <= 0) {
            markFinished()
            return -1
        }
        readTotal += n
        maybeNotify()
        return n
    }

    override fun close() {
        markFinished()
        super.close()
    }

    private fun maybeNotify() {
        val now = System.currentTimeMillis()
        if (now - lastNotifyMs >= 150) {
            lastNotifyMs = now
            onProgress(readTotal)
        }
    }

    private fun markFinished() {
        if (!finished) {
            finished = true
            onProgress(readTotal)
            onDone()
        }
    }
}
