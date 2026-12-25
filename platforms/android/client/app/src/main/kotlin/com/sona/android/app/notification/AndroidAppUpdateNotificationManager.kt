package com.sona.android.app.notification

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.SystemClock
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import com.sona.android.app.MainActivity
import com.sona.android.app.R
import com.sona.android.app.feature.settings.AppUpdateNotificationPort
import com.sona.android.application.settings.AppUpdateDownloadProgress
import com.sona.android.application.settings.AppUpdateDownloadStage

class AndroidAppUpdateNotificationManager internal constructor(
    context: Context,
    private val elapsedRealtimeMs: () -> Long,
) : AppUpdateNotificationPort {
    constructor(context: Context) : this(
        context = context,
        elapsedRealtimeMs = { SystemClock.elapsedRealtime() },
    )

    private val appContext = context.applicationContext
    private val notificationManager = NotificationManagerCompat.from(appContext)
    @Volatile
    private var lastProgressNotifyElapsedMs = 0L

    override fun updateProgress(versionName: String, progress: AppUpdateDownloadProgress) {
        if (!SonaNotificationChannels.areNotificationsEnabled(appContext)) return
        if (progress.stage == AppUpdateDownloadStage.DOWNLOADING) {
            val now = elapsedRealtimeMs()
            val last = lastProgressNotifyElapsedMs
            if (last > 0L && now >= last && now - last < PROGRESS_NOTIFY_THROTTLE_MS) {
                return
            }
            lastProgressNotifyElapsedMs = now
        } else {
            lastProgressNotifyElapsedMs = 0L
        }
        val builder = baseBuilder(versionName, openUpdateIntent())
            .setSilent(true)
        when (progress.stage) {
            AppUpdateDownloadStage.DOWNLOADING -> {
                val total = progress.totalBytes ?: 0L
                if (total > 0L) {
                    val percent = ((progress.downloadedBytes * 100) / total).toInt().coerceIn(0, 100)
                    builder.setContentText(
                        appContext.getString(R.string.about_update_downloading_percent, percent),
                    )
                        .setProgress(100, percent, false)
                } else {
                    builder.setContentText(appContext.getString(R.string.about_update_downloading))
                        .setProgress(100, 0, true)
                }
                builder.setOngoing(true)
            }
            AppUpdateDownloadStage.VERIFYING -> {
                builder.setContentText(appContext.getString(R.string.about_update_verifying))
                    .setProgress(100, 0, true)
                    .setOngoing(true)
            }
            AppUpdateDownloadStage.READY -> {
                showReadyToInstall(versionName)
                return
            }
        }
        notifySafely(builder)
    }

    override fun showReadyToInstall(versionName: String) {
        lastProgressNotifyElapsedMs = 0L
        if (!SonaNotificationChannels.areNotificationsEnabled(appContext)) return
        val builder = baseBuilder(versionName, installUpdateIntent())
            .setContentText(appContext.getString(R.string.about_update_ready_to_install, versionName))
            .setProgress(0, 0, false)
            .setOngoing(false)
            .setAutoCancel(true)
        notifySafely(builder)
    }

    override fun showFailed(versionName: String) {
        lastProgressNotifyElapsedMs = 0L
        if (!SonaNotificationChannels.areNotificationsEnabled(appContext)) return
        val builder = baseBuilder(versionName, openUpdateIntent())
            .setContentText(appContext.getString(R.string.about_update_download_failed))
            .setProgress(0, 0, false)
            .setOngoing(false)
            .setAutoCancel(true)
        notifySafely(builder)
    }

    override fun cancel() {
        lastProgressNotifyElapsedMs = 0L
        try {
            notificationManager.cancel(RESULT_NOTIFICATION_ID)
        } catch (_: SecurityException) {
        }
    }

    private fun openUpdateIntent(): PendingIntent {
        val intent = Intent(appContext, MainActivity::class.java).apply {
            addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
            putExtra(EXTRA_OPEN_APP_UPDATE, true)
        }
        return PendingIntent.getActivity(
            appContext,
            RESULT_NOTIFICATION_ID,
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    }

    private fun installUpdateIntent(): PendingIntent {
        val intent = Intent(appContext, MainActivity::class.java).apply {
            addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
            putExtra(EXTRA_INSTALL_APP_UPDATE, true)
        }
        return PendingIntent.getActivity(
            appContext,
            RESULT_NOTIFICATION_ID + 1,
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    }

    private fun baseBuilder(
        versionName: String,
        contentIntent: PendingIntent,
    ): NotificationCompat.Builder =
        NotificationCompat.Builder(appContext, SonaNotificationChannels.CHANNEL_TASKS)
            .setSmallIcon(R.drawable.ic_notification_recording)
            .setContentTitle(appContext.getString(R.string.about_update_notification_title, versionName))
            .setContentIntent(contentIntent)
            .setOnlyAlertOnce(true)

    private fun notifySafely(builder: NotificationCompat.Builder) {
        try {
            notificationManager.notify(RESULT_NOTIFICATION_ID, builder.build())
        } catch (_: SecurityException) {
        }
    }

    companion object {
        const val RESULT_NOTIFICATION_ID = 9530
        internal const val PROGRESS_NOTIFY_THROTTLE_MS = 400L
        const val EXTRA_OPEN_APP_UPDATE = "com.sona.android.extra.OPEN_APP_UPDATE"
        const val EXTRA_INSTALL_APP_UPDATE = "com.sona.android.extra.INSTALL_APP_UPDATE"
    }
}
