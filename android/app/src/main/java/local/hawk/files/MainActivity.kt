package local.hawk.files

import android.Manifest
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.provider.Settings
import android.view.View
import android.widget.LinearLayout
import android.widget.RadioGroup
import android.widget.TextView
import androidx.activity.OnBackPressedCallback
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import com.google.android.material.button.MaterialButton
import com.google.android.material.dialog.MaterialAlertDialogBuilder
import com.google.android.material.progressindicator.LinearProgressIndicator
import com.google.android.material.radiobutton.MaterialRadioButton
import java.net.Inet4Address
import java.net.NetworkInterface
import java.util.Locale

class MainActivity : AppCompatActivity(), HawkConnectionManager.Listener {

    private lateinit var screenIp: View
    private lateinit var screenPermission: View
    private lateinit var screenConnected: View

    private lateinit var txtIpBadge: TextView
    private lateinit var txtPrimaryIp: TextView
    private lateinit var txtIpInstruction: TextView
    private lateinit var txtOtherIps: TextView
    private lateinit var txtServerStatus: TextView

    private lateinit var txtConnectedPc: TextView
    private lateinit var txtConnectedStats: TextView
    private lateinit var radioGroupMode: RadioGroup
    private lateinit var radioForeground: MaterialRadioButton
    private lateinit var radioBackground: MaterialRadioButton
    private lateinit var transfersContainer: LinearLayout
    private lateinit var txtNoTransfers: TextView

    private var suppressModeCallback = false
    private var mediaPermRequestedThisRun = false
    private var accessDialog: AlertDialog? = null
    private var accessDialogReqId: String? = null
    private var networkCallbackRegistered = false

    private val connectivityManager by lazy {
        getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
    }

    private val networkCallback = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(network: Network) {
            runOnUiThread { refreshIpDisplay() }
        }

        override fun onLost(network: Network) {
            runOnUiThread { refreshIpDisplay() }
        }

        override fun onCapabilitiesChanged(network: Network, networkCapabilities: NetworkCapabilities) {
            runOnUiThread { refreshIpDisplay() }
        }

        override fun onLinkPropertiesChanged(network: Network, linkProperties: android.net.LinkProperties) {
            runOnUiThread { refreshIpDisplay() }
        }
    }

    private val screenOffReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            if (intent?.action == Intent.ACTION_SCREEN_OFF &&
                HawkConnectionManager.getSavedMode(this@MainActivity) == "foreground"
            ) {
                HawkConnectionManager.stopServerCompletely(this@MainActivity)
            }
        }
    }

    private val legacyStorageLauncher = registerForActivityResult(
        ActivityResultContracts.RequestMultiplePermissions()
    ) {
        if (hasAllFilesPermission()) {
            onStorageReady()
        } else {
            refreshVisibleScreen()
        }
    }

    private val mediaPermissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestMultiplePermissions()
    ) {}

    private val notificationPermissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestPermission()
    ) {}

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)
        bindViews()

        registerReceiver(screenOffReceiver, IntentFilter(Intent.ACTION_SCREEN_OFF))

        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                if (HawkConnectionManager.state == HawkConnectionManager.State.CONNECTED) {
                    HawkConnectionManager.disconnect(this@MainActivity, sendBye = true)
                    return
                }
                isEnabled = false
                onBackPressedDispatcher.onBackPressed()
            }
        })

        handleAccessActionIntent(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleAccessActionIntent(intent)
    }

    override fun onStart() {
        super.onStart()
        HawkConnectionManager.onAppForeground(this)
        HawkConnectionManager.listener = this
        syncModeRadio(HawkConnectionManager.getSavedMode(this))
        registerNetworkCallbacks()
    }

    override fun onResume() {
        super.onResume()
        if (!hasAllFilesPermission()) {
            refreshVisibleScreen()
            return
        }
        onStorageReady()
        HawkConnectionManager.getPendingAccessRequest()?.let { pending ->
            showAccessDialog(pending)
        }
    }

    override fun onStop() {
        super.onStop()
        HawkConnectionManager.isAppInForeground = false
        unregisterNetworkCallbacks()
        if (!isChangingConfigurations) {
            val mode = HawkConnectionManager.getSavedMode(this)
            if (mode == "foreground") {
                HawkConnectionManager.stopServerCompletely(this)
            } else if (isFinishing) {
                if (!HawkConnectionManager.hasActiveSession()) {
                    HawkConnectionManager.stopServerCompletely(this)
                }
            } else if (hasAllFilesPermission() &&
                HawkConnectionManager.state == HawkConnectionManager.State.LISTENING
            ) {
                HawkConnectionManager.enterBackgroundStandby(this)
            }
        }
        if (HawkConnectionManager.listener === this) {
            HawkConnectionManager.listener = null
        }
    }

    override fun onDestroy() {
        if (isFinishing &&
            !isChangingConfigurations &&
            !HawkConnectionManager.hasActiveSession() &&
            HawkConnectionManager.state != HawkConnectionManager.State.STOPPED
        ) {
            HawkConnectionManager.stopServerCompletely(this)
        }
        dismissAccessDialog()
        try {
            unregisterReceiver(screenOffReceiver)
        } catch (_: Exception) {}
        super.onDestroy()
    }

    private fun bindViews() {
        screenIp = findViewById(R.id.screen_ip)
        screenPermission = findViewById(R.id.screen_permission)
        screenConnected = findViewById(R.id.screen_connected)

        txtIpBadge = findViewById(R.id.txt_ip_badge)
        txtPrimaryIp = findViewById(R.id.txt_primary_ip)
        txtIpInstruction = findViewById(R.id.txt_ip_instruction)
        txtOtherIps = findViewById(R.id.txt_other_ips)
        txtServerStatus = findViewById(R.id.txt_server_status)

        txtConnectedPc = findViewById(R.id.txt_connected_pc)
        txtConnectedStats = findViewById(R.id.txt_connected_stats)
        radioGroupMode = findViewById(R.id.radio_group_mode)
        radioForeground = findViewById(R.id.radio_mode_foreground)
        radioBackground = findViewById(R.id.radio_mode_background)
        transfersContainer = findViewById(R.id.transfers_container)
        txtNoTransfers = findViewById(R.id.txt_no_transfers)

        findViewById<MaterialButton>(R.id.btn_grant_storage).setOnClickListener {
            requestAllFilesPermission()
        }

        findViewById<MaterialButton>(R.id.btn_disconnect).setOnClickListener {
            HawkConnectionManager.disconnect(this, sendBye = true)
            refreshVisibleScreen()
        }

        radioGroupMode.setOnCheckedChangeListener { _, checkedId ->
            if (suppressModeCallback) return@setOnCheckedChangeListener
            val newMode = if (checkedId == R.id.radio_mode_background) "background" else "foreground"
            if (newMode == "background" && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                if (ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS)
                    != PackageManager.PERMISSION_GRANTED
                ) {
                    notificationPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
                }
            }
            HawkConnectionManager.setMode(this, newMode, notifyPc = true)
        }
    }

    private fun handleAccessActionIntent(intent: Intent?) {
        val action = intent?.action ?: return
        val reqId = intent.getStringExtra(HawkSyncService.EXTRA_REQ_ID).orEmpty()
        when (action) {
            HawkSyncService.ACTION_ACCESS_ALLOW -> {
                intent.action = null
                HawkConnectionManager.resolveAccessRequest(reqId, allow = true)
                dismissAccessDialog()
            }
            HawkSyncService.ACTION_ACCESS_DENY -> {
                intent.action = null
                HawkConnectionManager.resolveAccessRequest(reqId, allow = false)
                dismissAccessDialog()
            }
        }
    }

    private fun onStorageReady() {
        if (!mediaPermRequestedThisRun) {
            mediaPermRequestedThisRun = true
            requestMediaPermissionsIfNeeded()
        }
        HawkSyncService.cancelAccessRequestNotification(this)
        HawkConnectionManager.ensureServerRunning(this)
        refreshVisibleScreen()
    }

    private fun hasAllFilesPermission(): Boolean {
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Environment.isExternalStorageManager()
        } else {
            ContextCompat.checkSelfPermission(
                this,
                Manifest.permission.WRITE_EXTERNAL_STORAGE
            ) == PackageManager.PERMISSION_GRANTED
        }
    }

    private fun requestAllFilesPermission() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            try {
                val intent = Intent(
                    Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                    Uri.parse("package:$packageName")
                )
                startActivity(intent)
            } catch (_: Exception) {
                startActivity(Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION))
            }
        } else {
            legacyStorageLauncher.launch(
                arrayOf(
                    Manifest.permission.READ_EXTERNAL_STORAGE,
                    Manifest.permission.WRITE_EXTERNAL_STORAGE
                )
            )
        }
    }

    private fun requestMediaPermissionsIfNeeded() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            val perms = mutableListOf<String>()
            for (p in listOf(
                Manifest.permission.READ_MEDIA_IMAGES,
                Manifest.permission.READ_MEDIA_VIDEO,
                Manifest.permission.READ_MEDIA_AUDIO
            )) {
                if (ContextCompat.checkSelfPermission(this, p) != PackageManager.PERMISSION_GRANTED) {
                    perms.add(p)
                }
            }
            if (perms.isNotEmpty()) {
                mediaPermissionLauncher.launch(perms.toTypedArray())
            }
        }
    }

    private fun registerNetworkCallbacks() {
        if (networkCallbackRegistered) return
        val cm = connectivityManager ?: return
        try {
            val req = NetworkRequest.Builder()
                .addCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)
                .build()
            cm.registerNetworkCallback(req, networkCallback)
            networkCallbackRegistered = true
        } catch (_: Exception) {}
    }

    private fun unregisterNetworkCallbacks() {
        if (!networkCallbackRegistered) return
        try {
            connectivityManager?.unregisterNetworkCallback(networkCallback)
        } catch (_: Exception) {}
        networkCallbackRegistered = false
    }

    private fun refreshVisibleScreen() {
        if (!hasAllFilesPermission()) {
            showScreen(screenPermission)
            return
        }

        when (HawkConnectionManager.state) {
            HawkConnectionManager.State.CONNECTED -> {
                showScreen(screenConnected)
                val pcLabel = HawkConnectionManager.connectedPcName.ifBlank { "Hawk PC" }
                txtConnectedPc.text = "$pcLabel (${currentHostLabel()})"
                syncModeRadio(HawkConnectionManager.getSavedMode(this))
                HawkConnectionManager.collectDeviceStatus(this)
            }
            HawkConnectionManager.State.LISTENING,
            HawkConnectionManager.State.STOPPED -> {
                showScreen(screenIp)
                refreshIpDisplay()
            }
        }
    }

    private fun refreshIpDisplay() {
        val port = HawkConnectionManager.currentPort
        val (wifiIp, otherIps) = discoverLocalIps()

        if (wifiIp != null) {
            txtIpBadge.text = "IP deste celular (Wi-Fi)"
            txtPrimaryIp.text = formatHostWithPort(wifiIp, port)
            txtPrimaryIp.textSize = 30f
            txtIpInstruction.text = "No PC, abra o Hawk > Gerenciar arquivos do celular e digite este IP."
        } else {
            txtIpBadge.text = "Sem Wi-Fi"
            txtPrimaryIp.text = "Sem Wi-Fi ativo"
            txtPrimaryIp.textSize = 20f
            txtIpInstruction.text = "Ligue o Wi-Fi do celular na mesma rede do PC"
        }

        if (otherIps.isNotEmpty()) {
            val formatted = otherIps.joinToString("\n") { (ip, label) ->
                val hp = formatHostWithPort(ip, port)
                if (label.isNotBlank()) "$hp ($label)" else hp
            }
            txtOtherIps.text = "Outros IPs locais:\n$formatted"
            txtOtherIps.visibility = View.VISIBLE
        } else {
            txtOtherIps.visibility = View.GONE
        }

        txtServerStatus.text = if (HawkConnectionManager.state == HawkConnectionManager.State.LISTENING) {
            "Servidor ativo na porta $port · aguardando conexão do PC"
        } else {
            "Iniciando servidor local…"
        }
    }

    private fun formatHostWithPort(ip: String, port: Int): String {
        return if (port == HawkConnectionManager.DEFAULT_PORT) ip else "$ip:$port"
    }

    @Suppress("DEPRECATION")
    private fun discoverLocalIps(): Pair<String?, List<Pair<String, String>>> {
        var wifiIp: String? = null
        val otherList = mutableListOf<Pair<String, String>>()
        val seen = LinkedHashSet<String>()

        try {
            val cm = connectivityManager
            if (cm != null) {
                for (net in cm.allNetworks) {
                    val caps = cm.getNetworkCapabilities(net) ?: continue
                    if (!caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)) continue
                    val lp = cm.getLinkProperties(net) ?: continue
                    for (la in lp.linkAddresses) {
                        val addr = la.address
                        if (addr is Inet4Address && !addr.isLoopbackAddress) {
                            val host = addr.hostAddress ?: continue
                            if (wifiIp == null) {
                                wifiIp = host
                                seen.add(host)
                            }
                        }
                    }
                }
            }
        } catch (_: Exception) {}

        try {
            val interfaces = NetworkInterface.getNetworkInterfaces()?.toList().orEmpty()
            for (nif in interfaces) {
                if (!nif.isUp || nif.isLoopback) continue
                val name = nif.name.lowercase(Locale.ROOT)
                // Ignore cellular carrier and virtual tunnel interfaces to highlight LAN / hotspot IPs
                if (name.startsWith("rmnet") || name.startsWith("ccmni") ||
                    name.startsWith("pdp") || name.startsWith("tun") || name.startsWith("dummy")
                ) {
                    continue
                }
                for (addr in nif.inetAddresses.toList()) {
                    if (addr !is Inet4Address || addr.isLoopbackAddress) continue
                    val host = addr.hostAddress ?: continue
                    if (seen.contains(host)) continue
                    if (wifiIp == null && (name == "wlan0" || name.startsWith("wlan"))) {
                        wifiIp = host
                        seen.add(host)
                    } else {
                        val label = when {
                            name.startsWith("ap") || name.startsWith("swlan") || name.startsWith("wlan") -> "roteador/Wi-Fi"
                            name.startsWith("rndis") || name.startsWith("usb") -> "USB"
                            name.startsWith("eth") -> "cabo"
                            else -> nif.name
                        }
                        otherList.add(host to label)
                        seen.add(host)
                    }
                }
            }
        } catch (_: Exception) {}

        return wifiIp to otherList
    }

    private fun showScreen(target: View) {
        screenIp.visibility = if (target === screenIp) View.VISIBLE else View.GONE
        screenPermission.visibility = if (target === screenPermission) View.VISIBLE else View.GONE
        screenConnected.visibility = if (target === screenConnected) View.VISIBLE else View.GONE
    }

    private fun syncModeRadio(mode: String) {
        suppressModeCallback = true
        if (mode == "background") {
            radioBackground.isChecked = true
        } else {
            radioForeground.isChecked = true
        }
        suppressModeCallback = false
    }

    private fun showAccessDialog(req: HawkConnectionManager.AccessRequest) {
        if (isFinishing || isDestroyed) return
        if (accessDialog?.isShowing == true && accessDialogReqId == req.reqId) return
        dismissAccessDialog()

        val originText = if (req.peerIp.isNotBlank()) " (${req.peerIp})" else ""
        val message = "O computador ${req.pcName}$originText quer acessar os arquivos deste celular."

        accessDialogReqId = req.reqId
        accessDialog = MaterialAlertDialogBuilder(this)
            .setTitle("Permitir acesso aos arquivos?")
            .setMessage(message)
            .setCancelable(false)
            .setPositiveButton("Permitir") { _, _ ->
                HawkConnectionManager.resolveAccessRequest(req.reqId, allow = true)
            }
            .setNegativeButton("Recusar") { _, _ ->
                HawkConnectionManager.resolveAccessRequest(req.reqId, allow = false)
            }
            .create()
        accessDialog?.show()
    }

    private fun dismissAccessDialog() {
        try {
            accessDialog?.dismiss()
        } catch (_: Exception) {}
        accessDialog = null
        accessDialogReqId = null
    }

    override fun onStateChanged(
        state: HawkConnectionManager.State,
        host: String,
        port: Int,
        error: String?
    ) {
        if (!error.isNullOrBlank()) {
            showConnectionErrorDialog("Não foi possível iniciar o servidor", error)
        }
        refreshVisibleScreen()
    }

    override fun onAccessRequestShown(request: HawkConnectionManager.AccessRequest) {
        showAccessDialog(request)
    }

    override fun onAccessRequestDismissed(reqId: String) {
        if (accessDialogReqId == null || accessDialogReqId == reqId) {
            dismissAccessDialog()
        }
    }

    private fun showConnectionErrorDialog(title: String, msg: String) {
        if (isFinishing || isDestroyed) return
        MaterialAlertDialogBuilder(this)
            .setTitle(title)
            .setMessage(msg)
            .setPositiveButton("OK", null)
            .show()
    }

    override fun onModeChanged(mode: String) {
        syncModeRadio(mode)
    }

    override fun onPcHello(pcId: String, pcName: String) {
        val label = pcName.ifBlank { "Hawk PC" }
        txtConnectedPc.text = "$label (${currentHostLabel()})"
    }

    private fun currentHostLabel(): String {
        val h = HawkConnectionManager.currentHost
        return h.ifBlank { "conectado" }
    }

    override fun onLocalStatsUpdated(
        battery: Int,
        charging: Boolean,
        freeBytes: Long,
        totalBytes: Long
    ) {
        val batText = "$battery%${if (charging) " (carregando)" else ""}"
        val freeText = formatSizePtBr(freeBytes)
        val totalText = formatSizePtBr(totalBytes)
        txtConnectedStats.text = "Bateria: $batText · Espaço livre: $freeText de $totalText"
    }

    override fun onTransfersChanged(list: List<HawkConnectionManager.TransferItem>) {
        transfersContainer.removeAllViews()
        if (list.isEmpty()) {
            transfersContainer.addView(txtNoTransfers)
            return
        }

        val density = resources.displayMetrics.density
        for (item in list) {
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                val pad = (10 * density).toInt()
                setPadding(0, pad, 0, pad)
            }

            val dirPrefix = if (item.isUploadToPc) "Enviando para o PC: " else "Recebendo do PC: "
            val title = TextView(this).apply {
                text = "$dirPrefix${item.name}"
                textSize = 13f
            }

            val bar = LinearProgressIndicator(this).apply {
                val lp = LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT,
                    LinearLayout.LayoutParams.WRAP_CONTENT
                )
                lp.topMargin = (6 * density).toInt()
                layoutParams = lp
                if (item.totalBytes > 0L) {
                    isIndeterminate = false
                    max = 100
                    val pct = ((item.doneBytes * 100L) / item.totalBytes).toInt().coerceIn(0, 100)
                    progress = pct
                } else {
                    isIndeterminate = true
                }
            }

            val progressText = TextView(this).apply {
                val done = formatSizePtBr(item.doneBytes)
                val total = if (item.totalBytes > 0L) formatSizePtBr(item.totalBytes) else "?"
                text = "$done / $total"
                textSize = 11f
                val lp = LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.WRAP_CONTENT,
                    LinearLayout.LayoutParams.WRAP_CONTENT
                )
                lp.topMargin = (4 * density).toInt()
                layoutParams = lp
            }

            row.addView(title)
            row.addView(bar)
            row.addView(progressText)
            transfersContainer.addView(row)
        }
    }

    private fun formatSizePtBr(bytes: Long): String {
        if (bytes < 1024L) return "$bytes B"
        val units = arrayOf("KB", "MB", "GB", "TB")
        var valD = bytes / 1024.0
        var idx = 0
        while (valD >= 1024.0 && idx < units.size - 1) {
            valD /= 1024.0
            idx++
        }
        return String.format(Locale.forLanguageTag("pt-BR"), "%.1f %s", valD, units[idx])
    }
}
