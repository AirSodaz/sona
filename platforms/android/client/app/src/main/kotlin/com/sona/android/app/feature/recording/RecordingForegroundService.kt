package com.sona.android.app.feature.recording

import com.sona.android.application.recording.RecordingProject
import android.annotation.SuppressLint
import android.app.Notification
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import androidx.annotation.StringRes
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.ServiceCompat
import com.sona.android.app.BuildConfig
import com.sona.android.app.MainActivity
import com.sona.android.app.R
import com.sona.android.app.SonaApplication
import com.sona.android.app.notification.SonaNotificationChannels
import com.sona.android.application.recording.LiveRecordingState
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

class RecordingForegroundService : Service() {
    private val serviceJob = SupervisorJob()
    private val serviceScope = CoroutineScope(serviceJob + Dispatchers.Main.immediate)
    private var sessionScope: CoroutineScope? = null
    private var foregroundStarted = false
    private var finished = false
    private var wakeLock: PowerManager.WakeLock? = null
    private var audioManager: AudioManager? = null
    private var audioFocusRequest: AudioFocusRequest? = null
    private var hasAudioFocus = false
    private val audioFocusListener = AudioManager.OnAudioFocusChangeListener { focusChange ->
        when (focusChange) {
            AudioManager.AUDIOFOCUS_LOSS,
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT,
            -> {
                serviceScope.launch {
                    if (::session.isInitialized && !finished) {
                        session.pause()
                    }
                }
            }
        }
    }
    private lateinit var gateway: RecordingForegroundGateway
    private lateinit var sessionState: StateFlow<LiveRecordingState>
    private lateinit var session: RecordingForegroundSession

    override fun onCreate() {
        super.onCreate()
        gateway = (application as SonaApplication).container.recordingGateway
        initializeSession()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_START && (finished || !::session.isInitialized)) {
            if (!initializeSession()) {
                promoteBrieflyBeforeStop()
                finishService()
                return START_NOT_STICKY
            }
        }
        if (finished || !::session.isInitialized) {
            if (intent?.action == ACTION_START) {
                promoteBrieflyBeforeStop()
            }
            finishService()
            return START_NOT_STICKY
        }
        try {
            when (intent?.action) {
                ACTION_START -> session.start(
                    intent.getStringExtra(EXTRA_PROJECT_ID)?.let { id ->
                        RecordingProject(id, intent.getStringExtra(EXTRA_PROJECT_NAME))
                    },
                )
                ACTION_STOP -> session.stop()
                ACTION_PAUSE -> session.pause()
                ACTION_RESUME -> session.resume()
                else -> finishService()
            }
        } catch (_: Exception) {
            gateway.reportServiceFailure()
            finishService()
        }
        return START_NOT_STICKY
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onTimeout(startId: Int, fgsType: Int) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.VANILLA_ICE_CREAM) {
            super.onTimeout(startId, fgsType)
        }
        if (::session.isInitialized && !finished) {
            session.stop()
        } else {
            finishService()
        }
    }

    override fun onDestroy() {
        val detachImmediately = ::sessionState.isInitialized && !sessionState.value.isActiveSession
        releaseRecordingLocks()
        sessionScope?.cancel()
        sessionScope = null
        serviceScope.cancel()
        if (detachImmediately) {
            gateway.detach(sessionState)
        }
        super.onDestroy()
    }

    private fun initializeSession(): Boolean {
        val container = (application as SonaApplication).container
        sessionScope?.cancel()
        val newScope = CoroutineScope(SupervisorJob(serviceJob) + Dispatchers.Main.immediate)
        sessionScope = newScope
        return try {
            val controller = container.createLiveRecording(newScope)
            sessionState = controller.state
            gateway.attach(sessionState)
            createNotificationChannel()
            session = RecordingForegroundSession(
                controller = controller,
                scope = newScope,
                onPhaseChanged = ::showNotification,
                onFailure = gateway::reportServiceFailure,
                onFinished = ::finishService,
            )
            finished = false
            foregroundStarted = false
            true
        } catch (_: Exception) {
            newScope.cancel()
            if (sessionScope === newScope) {
                sessionScope = null
            }
            gateway.reportServiceFailure()
            false
        }
    }

    @SuppressLint("InlinedApi", "MissingPermission")
    private fun promoteBrieflyBeforeStop() {
        if (foregroundStarted) return
        runCatching {
            createNotificationChannel()
            ServiceCompat.startForeground(
                this,
                NOTIFICATION_ID,
                buildNotification(RecordingNotificationPhase.STOPPING),
                ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE,
            )
            foregroundStarted = true
        }
    }

    @SuppressLint("InlinedApi", "MissingPermission")
    private fun showNotification(phase: RecordingNotificationPhase) {
        updateRecordingLocksForPhase(phase)
        val notification = buildNotification(phase)
        if (!foregroundStarted) {
            try {
                ServiceCompat.startForeground(
                    this,
                    NOTIFICATION_ID,
                    notification,
                    ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE,
                )
                foregroundStarted = true
            } catch (_: Exception) {
                gateway.reportServiceFailure()
                finishService()
            }
        } else {
            runCatching {
                NotificationManagerCompat.from(this).notify(NOTIFICATION_ID, notification)
            }
        }
    }

    private fun buildNotification(phase: RecordingNotificationPhase): Notification {
        val openAppIntent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP
            putExtra(EXTRA_OPEN_RECORDING_SHEET, true)
        }
        val contentIntent = PendingIntent.getActivity(
            this,
            OPEN_APP_REQUEST_CODE,
            openAppIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val stopIntent = PendingIntent.getService(
            this,
            STOP_RECORDING_REQUEST_CODE,
            intent(this, ACTION_STOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val pauseIntent = PendingIntent.getService(
            this,
            PAUSE_RECORDING_REQUEST_CODE,
            intent(this, ACTION_PAUSE),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val resumeIntent = PendingIntent.getService(
            this,
            RESUME_RECORDING_REQUEST_CODE,
            intent(this, ACTION_RESUME),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        return NotificationCompat.Builder(this, NOTIFICATION_CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_notification_recording)
            .setContentTitle(BuildConfig.APP_NAME)
            .setContentText(getString(phase.messageResource))
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .setContentIntent(contentIntent)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
            .apply {
                when (phase) {
                    RecordingNotificationPhase.RECORDING,
                    RecordingNotificationPhase.AUDIO_ONLY -> {
                        val elapsedMillis = if (::sessionState.isInitialized) {
                            (sessionState.value as? LiveRecordingState.Recording)?.elapsedMillis ?: 0L
                        } else {
                            0L
                        }
                        setUsesChronometer(true)
                        setWhen(System.currentTimeMillis() - elapsedMillis)
                        addAction(
                            R.drawable.ic_notification_pause,
                            getString(R.string.recording_notification_pause),
                            pauseIntent,
                        )
                        addAction(
                            R.drawable.ic_notification_stop,
                            getString(R.string.recording_notification_stop),
                            stopIntent,
                        )
                    }
                    RecordingNotificationPhase.PAUSED -> {
                        setUsesChronometer(false)
                        addAction(
                            R.drawable.ic_notification_resume,
                            getString(R.string.recording_notification_resume),
                            resumeIntent,
                        )
                        addAction(
                            R.drawable.ic_notification_stop,
                            getString(R.string.recording_notification_stop),
                            stopIntent,
                        )
                    }
                    RecordingNotificationPhase.PREPARING -> {
                        setUsesChronometer(false)
                        addAction(
                            R.drawable.ic_notification_stop,
                            getString(R.string.recording_notification_stop),
                            stopIntent,
                        )
                    }
                    RecordingNotificationPhase.STOPPING -> {
                        setUsesChronometer(false)
                    }
                }
            }
            .build()
    }

    private fun createNotificationChannel() {
        SonaNotificationChannels.createChannels(this)
    }

    private fun updateRecordingLocksForPhase(phase: RecordingNotificationPhase) {
        when (phase) {
            RecordingNotificationPhase.RECORDING,
            RecordingNotificationPhase.AUDIO_ONLY,
            -> {
                acquireWakeLock()
                requestAudioFocus()
            }
            RecordingNotificationPhase.PAUSED,
            RecordingNotificationPhase.STOPPING,
            -> releaseRecordingLocks()
            RecordingNotificationPhase.PREPARING -> Unit
        }
    }

    @SuppressLint("WakelockTimeout")
    private fun acquireWakeLock() {
        runCatching {
            val lock = wakeLock ?: getSystemService(PowerManager::class.java)
                ?.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, WAKE_LOCK_TAG)
                ?.apply { setReferenceCounted(false) }
                ?.also { wakeLock = it }
            if (lock != null && !lock.isHeld) {
                lock.acquire(WAKE_LOCK_TIMEOUT_MS)
            }
        }
    }

    private fun requestAudioFocus() {
        if (hasAudioFocus) return
        val manager = audioManager ?: getSystemService(AudioManager::class.java)?.also { audioManager = it } ?: return
        val result = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val request = audioFocusRequest ?: AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT_EXCLUSIVE)
                .setAudioAttributes(
                    AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_MEDIA)
                        .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
                        .build(),
                )
                .setOnAudioFocusChangeListener(audioFocusListener)
                .build()
                .also { audioFocusRequest = it }
            manager.requestAudioFocus(request)
        } else {
            @Suppress("DEPRECATION")
            manager.requestAudioFocus(
                audioFocusListener,
                AudioManager.STREAM_MUSIC,
                AudioManager.AUDIOFOCUS_GAIN_TRANSIENT_EXCLUSIVE,
            )
        }
        hasAudioFocus = result == AudioManager.AUDIOFOCUS_REQUEST_GRANTED
    }

    private fun releaseRecordingLocks() {
        runCatching {
            if (wakeLock?.isHeld == true) {
                wakeLock?.release()
            }
        }
        if (hasAudioFocus) {
            val manager = audioManager
            if (manager != null) {
                runCatching {
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                        audioFocusRequest?.let { manager.abandonAudioFocusRequest(it) }
                    } else {
                        @Suppress("DEPRECATION")
                        manager.abandonAudioFocus(audioFocusListener)
                    }
                }
            }
            hasAudioFocus = false
        }
    }

    private fun finishService() {
        if (finished) return
        finished = true
        releaseRecordingLocks()
        if (::sessionState.isInitialized) {
            gateway.detach(sessionState)
        }
        if (foregroundStarted) {
            ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
            foregroundStarted = false
        }
        stopSelf()
    }

    private val RecordingNotificationPhase.messageResource: Int
        @StringRes get() = when (this) {
            RecordingNotificationPhase.PREPARING -> R.string.recording_notification_preparing
            RecordingNotificationPhase.RECORDING -> R.string.recording_notification_active
            RecordingNotificationPhase.PAUSED -> R.string.recording_notification_paused
            RecordingNotificationPhase.AUDIO_ONLY -> R.string.recording_notification_audio_only
            RecordingNotificationPhase.STOPPING -> R.string.recording_notification_stopping
        }

    companion object {
        internal const val ACTION_START = "com.sona.android.action.START_RECORDING"
        internal const val ACTION_STOP = "com.sona.android.action.STOP_RECORDING"
        internal const val ACTION_PAUSE = "com.sona.android.action.PAUSE_RECORDING"
        internal const val ACTION_RESUME = "com.sona.android.action.RESUME_RECORDING"
        internal const val EXTRA_OPEN_RECORDING_SHEET = "openRecordingSheet"
        private const val NOTIFICATION_CHANNEL_ID = SonaNotificationChannels.CHANNEL_RECORDING
        private const val WAKE_LOCK_TAG = "sona:recording"
        private const val WAKE_LOCK_TIMEOUT_MS = 6 * 60 * 60 * 1000L
        private const val NOTIFICATION_ID = 1001
        private const val OPEN_APP_REQUEST_CODE = 1001
        private const val STOP_RECORDING_REQUEST_CODE = 1002
        private const val PAUSE_RECORDING_REQUEST_CODE = 1003
        private const val RESUME_RECORDING_REQUEST_CODE = 1004

        private const val EXTRA_PROJECT_ID = "recordingProjectId"
        private const val EXTRA_PROJECT_NAME = "recordingProjectName"

        internal fun startIntent(context: Context, project: RecordingProject?): Intent =
            intent(context, ACTION_START).apply {
                if (project != null) {
                    putExtra(EXTRA_PROJECT_ID, project.id)
                    putExtra(EXTRA_PROJECT_NAME, project.name)
                }
            }

        internal fun intent(context: Context, action: String): Intent =
            Intent(context, RecordingForegroundService::class.java).setAction(action)
    }
}

private val LiveRecordingState.isActiveSession: Boolean
    get() = this is LiveRecordingState.Preparing ||
        this is LiveRecordingState.Recording ||
        this is LiveRecordingState.Stopping
