package com.sona.android.adapters.android.settings

import android.content.Context
import android.content.SharedPreferences
import com.sona.android.application.settings.AppUpdatePersistedState
import com.sona.android.application.settings.AppUpdateStateStorePort
import com.sona.android.application.settings.CachedReleaseNotesMetadata

class AndroidAppUpdateMetadataStore internal constructor(
    private val prefs: SharedPreferences,
    private val clockMillis: () -> Long = { System.currentTimeMillis() },
) : AppUpdateStateStorePort {
    constructor(context: Context) : this(
        prefs = context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE),
    )

    override fun readState(): AppUpdatePersistedState {
        val now = clockMillis()
        val rawCheckedAt = prefs.getLong(KEY_LAST_CHECKED_AT, -1L)
        val lastCheckedAtMillis = if (rawCheckedAt > 0L && rawCheckedAt <= now + CLOCK_SKEW_TOLERANCE_MS) {
            rawCheckedAt
        } else {
            null
        }

        val lastSeenVersionCode = if (prefs.contains(KEY_LAST_SEEN_VERSION_CODE)) {
            prefs.getInt(KEY_LAST_SEEN_VERSION_CODE, -1).takeIf { it > 0 }
        } else {
            null
        }
        val lastSeenVersionName = prefs.getString(KEY_LAST_SEEN_VERSION_NAME, null)
            ?.trim()
            ?.takeIf { it.isNotEmpty() }
        val lastSeenCommitSha = prefs.getString(KEY_LAST_SEEN_COMMIT_SHA, null)
            ?.trim()
            ?.takeIf { it.isNotEmpty() && it != "unknown" }

        val pendingVersionName = prefs.getString(KEY_PENDING_NOTES_VERSION, null)
            ?.trim()
            ?.takeIf { it.isNotEmpty() }
        val pendingNotes = if (pendingVersionName != null) {
            val pendingCode = if (prefs.contains(KEY_PENDING_NOTES_VERSION_CODE)) {
                prefs.getInt(KEY_PENDING_NOTES_VERSION_CODE, -1).takeIf { it > 0 }
            } else {
                null
            }
            CachedReleaseNotesMetadata(
                versionName = pendingVersionName,
                versionCode = pendingCode,
                body = prefs.getString(KEY_PENDING_NOTES_BODY, null),
                pubDate = prefs.getString(KEY_PENDING_NOTES_PUB_DATE, null)?.takeIf { it.isNotBlank() },
            )
        } else {
            null
        }

        val whatsNewDismissedVersion = prefs.getString(KEY_WHATS_NEW_DISMISSED_VERSION, null)
            ?.trim()
            ?.takeIf { it.isNotEmpty() }

        return AppUpdatePersistedState(
            lastCheckedAtMillis = lastCheckedAtMillis,
            lastSeenVersionCode = lastSeenVersionCode,
            lastSeenVersionName = lastSeenVersionName,
            lastSeenCommitSha = lastSeenCommitSha,
            pendingReleaseNotes = pendingNotes,
            whatsNewDismissedVersion = whatsNewDismissedVersion,
        )
    }

    override fun writeLastCheckedAt(timestampMillis: Long) {
        if (timestampMillis <= 0L) return
        prefs.edit().putLong(KEY_LAST_CHECKED_AT, timestampMillis).apply()
    }

    override fun writeLastSeenBuild(versionCode: Int, versionName: String, commitSha: String?) {
        val editor = prefs.edit()
            .putInt(KEY_LAST_SEEN_VERSION_CODE, versionCode)
            .putString(KEY_LAST_SEEN_VERSION_NAME, versionName.trim())
        val cleanSha = commitSha?.trim()?.takeIf { it.isNotEmpty() && it != "unknown" }
        if (cleanSha != null) {
            editor.putString(KEY_LAST_SEEN_COMMIT_SHA, cleanSha)
        } else {
            editor.remove(KEY_LAST_SEEN_COMMIT_SHA)
        }
        editor.apply()
    }

    override fun writePendingReleaseNotes(metadata: CachedReleaseNotesMetadata) {
        val editor = prefs.edit()
            .putString(KEY_PENDING_NOTES_VERSION, metadata.versionName.trim())
        val versionCode = metadata.versionCode
        if (versionCode != null && versionCode > 0) {
            editor.putInt(KEY_PENDING_NOTES_VERSION_CODE, versionCode)
        } else {
            editor.remove(KEY_PENDING_NOTES_VERSION_CODE)
        }
        val body = metadata.body
        if (body != null) {
            editor.putString(KEY_PENDING_NOTES_BODY, body)
        } else {
            editor.remove(KEY_PENDING_NOTES_BODY)
        }
        val pubDate = metadata.pubDate
        if (!pubDate.isNullOrBlank()) {
            editor.putString(KEY_PENDING_NOTES_PUB_DATE, pubDate.trim())
        } else {
            editor.remove(KEY_PENDING_NOTES_PUB_DATE)
        }
        editor.apply()
    }

    override fun clearPendingReleaseNotes() {
        prefs.edit()
            .remove(KEY_PENDING_NOTES_VERSION)
            .remove(KEY_PENDING_NOTES_VERSION_CODE)
            .remove(KEY_PENDING_NOTES_BODY)
            .remove(KEY_PENDING_NOTES_PUB_DATE)
            .apply()
    }

    override fun writeWhatsNewDismissedVersion(version: String) {
        val trimmed = version.trim()
        if (trimmed.isEmpty()) return
        prefs.edit().putString(KEY_WHATS_NEW_DISMISSED_VERSION, trimmed).apply()
    }

    companion object {
        private const val PREFS_NAME = "sona_app_updater"
        private const val CLOCK_SKEW_TOLERANCE_MS = 60_000L
        private const val KEY_LAST_CHECKED_AT = "last_checked_at_ms"
        private const val KEY_LAST_SEEN_VERSION_CODE = "last_seen_version_code"
        private const val KEY_LAST_SEEN_VERSION_NAME = "last_seen_version_name"
        private const val KEY_LAST_SEEN_COMMIT_SHA = "last_seen_commit_sha"
        private const val KEY_PENDING_NOTES_VERSION = "pending_notes_version"
        private const val KEY_PENDING_NOTES_VERSION_CODE = "pending_notes_version_code"
        private const val KEY_PENDING_NOTES_BODY = "pending_notes_body"
        private const val KEY_PENDING_NOTES_PUB_DATE = "pending_notes_pub_date"
        private const val KEY_WHATS_NEW_DISMISSED_VERSION = "whats_new_dismissed_version"
    }
}
