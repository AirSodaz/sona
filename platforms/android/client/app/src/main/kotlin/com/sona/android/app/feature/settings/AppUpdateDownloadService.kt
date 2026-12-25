package com.sona.android.app.feature.settings

import android.app.Notification
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.os.SystemClock
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import com.sona.android.app.MainActivity
import com.sona.android.app.R
import com.sona.android.app.SonaApplication
import com.sona.android.app.feature.settings.localmodels.formatTransferSpeed
import com.sona.android.app.notification.AndroidAppUpdateNotificationManager
import com.sona.android.app.notification.SonaNotificationChannels
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

internal enum class DownloadServiceNotificationAction {
    UPDATE_NOTIFICATION,
    SKIP,
    STOP_SELF,
}

internal fun resolveDownloadServiceNotificationAction(
    status: AboutUpdateStatus,
    lastNotifiedStatus: AboutUpdateStatus?,
    elapsedSinceLastDownloadNotifyMs: Long,
    throttleMs: Long,
): DownloadServiceNotificationAction = when (status) {
    is AboutUpdateStatus.Downloading -> {
        if (status == lastNotifiedStatus) {
            DownloadServiceNotificationAction.SKIP
        } else if (lastNotifiedStatus !is AboutUpdateStatus.Downloading ||
            elapsedSinceLastDownloadNotifyMs >= throttleMs ||
            elapsedSinceLastDownloadNotifyMs < 0L
        ) {
            DownloadServiceNotificationAction.UPDATE_NOTIFICATION
        } else {
            DownloadServiceNotificationAction.SKIP
        }
    }
    is AboutUpdateStatus.Verifying -> {
        if (status == lastNotifiedStatus) {
            DownloadServiceNotificationAction.SKIP
        } else {
            DownloadServiceNotificationAction.UPDATE_NOTIFICATION
        }
    }
    else -> DownloadServiceNotificationAction.STOP_SELF
}

class AppUpdateDownloadService : Service() {
    private val serviceJob = SupervisorJob()
    private val serviceScope = CoroutineScope(serviceJob + Dispatchers.Main.immediate)
    private var foregroundStarted = false
    private var observing = false
    private var lastStartId = -1
    private var lastDownloadNotifyElapsedMs = 0L
    private var lastNotifiedStatus: AboutUpdateStatus? = null

    private val coordinator: AppUpdateCoordinator
        get() = (application as SonaApplication).container.appUpdateCoordinator

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        lastStartId = startId
        if (intent?.action == ACTION_CANCEL_DOWNLOAD) {
            coordinator.cancelDownload()
            val status = coordinator.state.value.updateStatus
            if (status !is AboutUpdateStatus.Downloading && status !is AboutUpdateStatus.Verifying) {
                stopForegroundAndSelf()
            } else {
                ensureObserving(status)
            }
            return START_NOT_STICKY
        }

        val currentStatus = coordinator.state.value.updateStatus
        if (currentStatus !is AboutUpdateStatus.Downloading && currentStatus !is AboutUpdateStatus.Verifying) {
            if (!foregroundStarted) {
                promoteForeground(buildFallbackNotification())
            }
            stopForegroundAndSelf()
            return START_NOT_STICKY
        }

        if (!promoteForeground(buildNotification(currentStatus))) {
            return START_NOT_STICKY
        }
        lastNotifiedStatus = currentStatus
        lastDownloadNotifyElapsedMs = if (currentStatus is AboutUpdateStatus.Downloading) {
            SystemClock.elapsedRealtime()
        } else {
            0L
        }
        ensureObserving(currentStatus)
        return START_NOT_STICKY
    }

    private fun ensureObserving(initialStatus: AboutUpdateStatus) {
        if (!foregroundStarted) {
            if (!promoteForeground(buildNotification(initialStatus))) return
            lastNotifiedStatus = initialStatus
            lastDownloadNotifyElapsedMs = if (initialStatus is AboutUpdateStatus.Downloading) {
                SystemClock.elapsedRealtime()
            } else {
                0L
            }
        }
        if (observing) return
        observing = true
        serviceScope.launch {
            coordinator.state
                .map { it.updateStatus }
                .distinctUntilChanged()
                .collectLatest { status ->
                    val now = SystemClock.elapsedRealtime()
                    val elapsed = now - lastDownloadNotifyElapsedMs
                    when (
                        resolveDownloadServiceNotificationAction(
                            status = status,
                            lastNotifiedStatus = lastNotifiedStatus,
                            elapsedSinceLastDownloadNotifyMs = elapsed,
                            throttleMs = NOTIFY_THROTTLE_MS,
                        )
                    ) {
                        DownloadServiceNotificationAction.UPDATE_NOTIFICATION -> {
                            lastNotifiedStatus = status
                            lastDownloadNotifyElapsedMs = if (status is AboutUpdateStatus.Downloading) {
                                now
                            } else {
                                0L
                            }
                            updateNotification(buildNotification(status))
                        }
                        DownloadServiceNotificationAction.SKIP -> Unit
                        DownloadServiceNotificationAction.STOP_SELF -> {
                            lastNotifiedStatus = null
                            stopForegroundAndSelf()
                        }
                    }
                }
        }
    }

    override fun onTimeout(startId: Int, fgsType: Int) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.VANILLA_ICE_CREAM) {
            super.onTimeout(startId, fgsType)
        }
        coordinator.cancelDownload()
        stopForegroundAndSelf()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onDestroy() {
        observing = false
        serviceScope.cancel()
        super.onDestroy()
    }

    private fun promoteForeground(notification: Notification): Boolean {
        val fgsType = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
        } else {
            0
        }
        return try {
            ServiceCompat.startForeground(this, FOREGROUND_NOTIFICATION_ID, notification, fgsType)
            foregroundStarted = true
            true
        } catch (_: Exception) {
            stopSelf(lastStartId)
            false
        }
    }

    private fun updateNotification(notification: Notification) {
        if (!foregroundStarted) {
            promoteForeground(notification)
            return
        }
        if (!SonaNotificationChannels.areNotificationsEnabled(this)) return
        try {
            NotificationManagerCompat.from(this).notify(FOREGROUND_NOTIFICATION_ID, notification)
        } catch (_: SecurityException) {
        }
    }

    private fun stopForegroundAndSelf() {
        if (foregroundStarted) {
            foregroundStarted = false
            ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
        }
        if (lastStartId >= 0) {
            stopSelf(lastStartId)
        } else {
            stopSelf()
        }
    }

    private fun buildFallbackNotification(): Notification =
        NotificationCompat.Builder(this, SonaNotificationChannels.CHANNEL_TASKS)
            .setSmallIcon(R.drawable.ic_notification_recording)
            .setContentTitle(getString(R.string.about_update_heading))
            .setContentText(getString(R.string.about_update_downloading))
            .setOnlyAlertOnce(true)
            .setSilent(true)
            .setOngoing(true)
            .build()

    private fun buildNotification(status: AboutUpdateStatus): Notification {
        val openIntent = Intent(this, MainActivity::class.java).apply {
            addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
            putExtra(AndroidAppUpdateNotificationManager.EXTRA_OPEN_APP_UPDATE, true)
        }
        val contentIntent = PendingIntent.getActivity(
            this,
            FOREGROUND_NOTIFICATION_ID,
            openIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        return when (status) {
            is AboutUpdateStatus.Downloading -> {
                val total = status.totalBytes ?: 0L
                val cancelIntent = PendingIntent.getService(
                    this,
                    FOREGROUND_NOTIFICATION_ID + 100,
                    Intent(this, AppUpdateDownloadService::class.java)
                        .setAction(ACTION_CANCEL_DOWNLOAD),
                    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                )
                val detailParts = buildList {
                    if (total > 0L) {
                        val pct = ((status.downloadedBytes * 100) / total).toInt().coerceIn(0, 100)
                        add("${formatByteSize(status.downloadedBytes)} / ${formatByteSize(total)}")
                        add("$pct%")
                    } else if (status.downloadedBytes > 0L) {
                        add(formatByteSize(status.downloadedBytes))
                    } else {
                        add(getString(R.string.about_update_downloading))
                    }
                    status.speedBytesPerSec?.takeIf { it > 0L }?.let { add(formatTransferSpeed(it)) }
                }
                val builder = NotificationCompat.Builder(this, SonaNotificationChannels.CHANNEL_TASKS)
                    .setSmallIcon(R.drawable.ic_notification_recording)
                    .setContentTitle(
                        getString(R.string.about_update_notification_title, status.release.versionName),
                    )
                    .setContentText(detailParts.joinToString(" · "))
                    .setContentIntent(contentIntent)
                    .setOnlyAlertOnce(true)
                    .setSilent(true)
                    .setOngoing(true)
                    .addAction(
                        R.drawable.ic_notification_stop,
                        getString(R.string.action_cancel),
                        cancelIntent,
                    )
                if (total > 0L) {
                    val pct = ((status.downloadedBytes * 100) / total).toInt().coerceIn(0, 100)
                    builder.setProgress(100, pct, false)
                } else {
                    builder.setProgress(100, 0, true)
                }
                builder.build()
            }
            is AboutUpdateStatus.Verifying -> {
                NotificationCompat.Builder(this, SonaNotificationChannels.CHANNEL_TASKS)
                    .setSmallIcon(R.drawable.ic_notification_recording)
                    .setContentTitle(
                        getString(R.string.about_update_notification_title, status.release.versionName),
                    )
                    .setContentText(getString(R.string.about_update_verifying))
                    .setContentIntent(contentIntent)
                    .setOnlyAlertOnce(true)
                    .setSilent(true)
                    .setOngoing(true)
                    .setProgress(100, 0, true)
                    .build()
            }
            else -> buildFallbackNotification()
        }
    }

    companion object {
        const val FOREGROUND_NOTIFICATION_ID = 9529
        internal const val NOTIFY_THROTTLE_MS = 400L
        const val ACTION_START = "com.sona.android.action.APP_UPDATE_DOWNLOAD_START"
        const val ACTION_CANCEL_DOWNLOAD = "com.sona.android.action.APP_UPDATE_DOWNLOAD_CANCEL"
    }
}

class AndroidAppUpdateServiceController(
    context: Context,
) : AppUpdateServiceController {
    private val appContext = context.applicationContext

    override fun ensureStarted(): Boolean {
        val intent = Intent(appContext, AppUpdateDownloadService::class.java)
            .setAction(AppUpdateDownloadService.ACTION_START)
        return try {
            ContextCompat.startForegroundService(appContext, intent)
            true
        } catch (_: Exception) {
            // Fallback: download continues in processScope and coordinator posts non-FGS progress notification.
            false
        }
    }

    override fun stopIfIdle() {
        // Intentionally a no-op: AppUpdateDownloadService observes coordinator.state and calls
        // stopForeground + stopSelf(lastStartId) itself after fulfilling Android's 5s FGS contract.
    }
}
