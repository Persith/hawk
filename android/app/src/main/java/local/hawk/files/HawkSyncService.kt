package local.hawk.files

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat

class HawkSyncService : Service() {

    companion object {
        private const val CHANNEL_ID = "hawk_sync_channel"
        private const val ACCESS_CHANNEL_ID = "hawk_access_request_channel"
        private const val STANDBY_STOPPED_CHANNEL_ID = "hawk_standby_stopped_channel"
        private const val NOTIFICATION_ID = 53317
        const val ACCESS_NOTIFICATION_ID = 53319
        private const val STANDBY_STOPPED_NOTIFICATION_ID = 53320

        const val ACTION_START = "local.hawk.files.ACTION_START_SYNC"
        const val ACTION_START_STANDBY = "local.hawk.files.ACTION_START_STANDBY"
        const val ACTION_DISCONNECT = "local.hawk.files.ACTION_DISCONNECT_SYNC"

        const val ACTION_ACCESS_ALLOW = "local.hawk.files.ACTION_ACCESS_ALLOW"
        const val ACTION_ACCESS_DENY = "local.hawk.files.ACTION_ACCESS_DENY"
        const val EXTRA_PC_LABEL = "extra_pc_label"
        const val EXTRA_REQ_ID = "extra_req_id"

        fun start(context: Context, pcLabel: String) {
            val intent = Intent(context, HawkSyncService::class.java).apply {
                action = ACTION_START
                putExtra(EXTRA_PC_LABEL, pcLabel)
            }
            startServiceCompat(context, intent)
        }

        fun startStandby(context: Context) {
            val intent = Intent(context, HawkSyncService::class.java).apply {
                action = ACTION_START_STANDBY
            }
            startServiceCompat(context, intent)
        }

        private fun startServiceCompat(context: Context, intent: Intent) {
            try {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                    context.startForegroundService(intent)
                } else {
                    context.startService(intent)
                }
            } catch (_: Exception) {}
        }

        fun stop(context: Context) {
            try {
                context.stopService(Intent(context, HawkSyncService::class.java))
            } catch (_: Exception) {}
        }

        fun showAccessRequestNotification(
            context: Context,
            reqId: String,
            pcName: String,
            peerIp: String
        ) {
            val mgr = context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager
                ?: return
            ensureAccessChannel(mgr)

            val openIntent = Intent(context, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_NEW_TASK
            }
            val openPending = PendingIntent.getActivity(
                context,
                10,
                openIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            )

            val allowIntent = Intent(context, MainActivity::class.java).apply {
                action = ACTION_ACCESS_ALLOW
                putExtra(EXTRA_REQ_ID, reqId)
                flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_NEW_TASK
            }
            val allowPending = PendingIntent.getActivity(
                context,
                11,
                allowIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            )

            val denyIntent = Intent(context, MainActivity::class.java).apply {
                action = ACTION_ACCESS_DENY
                putExtra(EXTRA_REQ_ID, reqId)
                flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_NEW_TASK
            }
            val denyPending = PendingIntent.getActivity(
                context,
                12,
                denyIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            )

            val originLabel = if (peerIp.isNotBlank()) " ($peerIp)" else ""
            val body = "O computador $pcName$originLabel quer acessar os arquivos deste celular."

            val notif = NotificationCompat.Builder(context, ACCESS_CHANNEL_ID)
                .setSmallIcon(android.R.drawable.stat_sys_upload_done)
                .setContentTitle("Permitir acesso aos arquivos?")
                .setContentText(body)
                .setStyle(NotificationCompat.BigTextStyle().bigText(body))
                .setPriority(NotificationCompat.PRIORITY_HIGH)
                .setCategory(NotificationCompat.CATEGORY_CALL)
                .setAutoCancel(true)
                .setContentIntent(openPending)
                .addAction(0, "Permitir", allowPending)
                .addAction(0, "Recusar", denyPending)
                .build()

            try {
                mgr.notify(ACCESS_NOTIFICATION_ID, notif)
            } catch (_: Exception) {}
        }

        fun cancelAccessRequestNotification(context: Context) {
            val mgr = context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager
            mgr?.cancel(ACCESS_NOTIFICATION_ID)
        }

        fun showStandbyStoppedNotification(context: Context) {
            val mgr = context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager
                ?: return
            ensureStandbyStoppedChannel(mgr)

            val openIntent = Intent(context, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_NEW_TASK
            }
            val openPending = PendingIntent.getActivity(
                context,
                13,
                openIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            )

            val notif = NotificationCompat.Builder(context, STANDBY_STOPPED_CHANNEL_ID)
                .setSmallIcon(android.R.drawable.stat_sys_upload_done)
                .setContentTitle("Hawk Arquivos parou de esperar o PC")
                .setContentText("Para poupar a bateria. Abra o app quando quiser conectar de novo.")
                .setPriority(NotificationCompat.PRIORITY_LOW)
                .setAutoCancel(true)
                .setContentIntent(openPending)
                .build()

            try {
                mgr.notify(STANDBY_STOPPED_NOTIFICATION_ID, notif)
            } catch (_: Exception) {}
        }

        fun cancelStandbyStoppedNotification(context: Context) {
            val mgr = context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager
            mgr?.cancel(STANDBY_STOPPED_NOTIFICATION_ID)
        }

        private fun ensureAccessChannel(mgr: NotificationManager) {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                val channel = NotificationChannel(
                    ACCESS_CHANNEL_ID,
                    "Pedidos de acesso",
                    NotificationManager.IMPORTANCE_HIGH
                ).apply {
                    description = "Notificações quando um computador pede acesso aos arquivos"
                }
                mgr.createNotificationChannel(channel)
            }
        }

        private fun ensureStandbyStoppedChannel(mgr: NotificationManager) {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                val channel = NotificationChannel(
                    STANDBY_STOPPED_CHANNEL_ID,
                    "Economia de bateria",
                    NotificationManager.IMPORTANCE_LOW
                ).apply {
                    description = "Avisa quando o servidor para após 30 segundos sem conexão"
                    setShowBadge(false)
                }
                mgr.createNotificationChannel(channel)
            }
        }
    }

    private var wifiLock: WifiManager.WifiLock? = null

    override fun onCreate() {
        super.onCreate()
        createNotificationChannel()
        acquireWifiLock()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_DISCONNECT) {
            HawkConnectionManager.disconnect(applicationContext, sendBye = true)
            stopSelf()
            return START_NOT_STICKY
        }

        val isStandby = intent?.action == ACTION_START_STANDBY
        val pcLabel = intent?.getStringExtra(EXTRA_PC_LABEL)
            ?: "${HawkConnectionManager.currentHost}:${HawkConnectionManager.currentPort}"
        val notification = buildNotification(isStandby, pcLabel)

        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                startForeground(
                    NOTIFICATION_ID,
                    notification,
                    ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
                )
            } else {
                startForeground(NOTIFICATION_ID, notification)
            }
        } catch (_: Exception) {}

        return if (isStandby || !HawkConnectionManager.hasActiveSession()) {
            START_NOT_STICKY
        } else {
            START_STICKY
        }
    }

    override fun onTaskRemoved(rootIntent: Intent?) {
        if (!HawkConnectionManager.hasActiveSession()) {
            HawkConnectionManager.stopServerCompletely(applicationContext)
            stopSelf()
        }
        super.onTaskRemoved(rootIntent)
    }

    override fun onDestroy() {
        releaseWifiLock()
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun createNotificationChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val mgr = getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager
            val channel = NotificationChannel(
                CHANNEL_ID,
                "Conexão Hawk Arquivos",
                NotificationManager.IMPORTANCE_LOW
            ).apply {
                description = "Mantém o servidor e a conexão Wi-Fi ativos com o Hawk no computador"
                setShowBadge(false)
            }
            mgr?.createNotificationChannel(channel)
            if (mgr != null) {
                ensureAccessChannel(mgr)
                ensureStandbyStoppedChannel(mgr)
            }
        }
    }

    private fun buildNotification(isStandby: Boolean, pcLabel: String): Notification {
        val openIntent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val openPending = PendingIntent.getActivity(
            this,
            1,
            openIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        val builder = NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.stat_sys_upload_done)
            .setContentIntent(openPending)
            .setOngoing(true)
            .setOnlyAlertOnce(true)

        if (isStandby) {
            return builder
                .setContentTitle("Hawk Arquivos esperando o PC")
                .setContentText("Para em 30 segundos se o PC não conectar")
                .build()
        }

        val disconnectIntent = Intent(this, HawkSyncService::class.java).apply {
            action = ACTION_DISCONNECT
        }
        val disconnectPending = PendingIntent.getService(
            this,
            2,
            disconnectIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        return builder
            .setContentTitle("Hawk Arquivos conectado a $pcLabel")
            .setContentText("Gerenciamento de arquivos via Wi-Fi ativo em segundo plano")
            .addAction(
                android.R.drawable.ic_menu_close_clear_cancel,
                "Desconectar",
                disconnectPending
            )
            .build()
    }

    @Suppress("DEPRECATION")
    private fun acquireWifiLock() {
        try {
            val wm = applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
            val lockMode = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                WifiManager.WIFI_MODE_FULL_LOW_LATENCY
            } else {
                WifiManager.WIFI_MODE_FULL_HIGH_PERF
            }
            wifiLock = wm?.createWifiLock(lockMode, "HawkArquivos::WifiLock")?.apply {
                setReferenceCounted(false)
                acquire()
            }
        } catch (_: Exception) {}
    }

    private fun releaseWifiLock() {
        try {
            if (wifiLock?.isHeld == true) {
                wifiLock?.release()
            }
        } catch (_: Exception) {}
        wifiLock = null
    }
}
