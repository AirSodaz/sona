package com.sona.android.adapters.android.settings

import android.content.SharedPreferences
import com.sona.android.application.settings.CachedReleaseNotesMetadata
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class AndroidAppUpdateMetadataStoreTest {
    @Test
    fun `persists updater state, rejects future clock skew, and clears stale commit sha on unknown`() {
        var now = 1_000_000L
        val prefs = InMemorySharedPreferences()
        val store = AndroidAppUpdateMetadataStore(prefs = prefs, clockMillis = { now })

        store.writeLastCheckedAt(now - 5_000L)
        store.writeLastSeenBuild(versionCode = 11, versionName = "0.10.12-nightly.11", commitSha = "abc1234")
        store.writePendingReleaseNotes(
            CachedReleaseNotesMetadata(
                versionName = "0.10.13-nightly.12",
                versionCode = 12,
                body = "### Features\n- Faster updates",
                pubDate = "2026-12-25T10:00:00Z",
            ),
        )
        store.writeWhatsNewDismissedVersion("0.10.12-nightly.11")

        val state = store.readState()
        assertEquals(now - 5_000L, state.lastCheckedAtMillis)
        assertEquals(11, state.lastSeenVersionCode)
        assertEquals("0.10.12-nightly.11", state.lastSeenVersionName)
        assertEquals("abc1234", state.lastSeenCommitSha)
        assertEquals(12, state.pendingReleaseNotes?.versionCode)
        assertEquals("### Features\n- Faster updates", state.pendingReleaseNotes?.body)
        assertEquals("0.10.12-nightly.11", state.whatsNewDismissedVersion)

        // Unknown commit SHA must clear previously stored SHA rather than leaving stale SHA.
        store.writeLastSeenBuild(versionCode = 12, versionName = "0.10.13-nightly.12", commitSha = "unknown")
        store.clearPendingReleaseNotes()
        val updated = store.readState()
        assertEquals(12, updated.lastSeenVersionCode)
        assertNull(updated.lastSeenCommitSha)
        assertNull(updated.pendingReleaseNotes)

        // Future timestamp beyond 60s tolerance is rejected as null.
        store.writeLastCheckedAt(now + 120_000L)
        assertNull(store.readState().lastCheckedAtMillis)
    }

    private class InMemorySharedPreferences : SharedPreferences {
        private val values = linkedMapOf<String, Any?>()

        override fun getAll(): MutableMap<String, *> = values.toMutableMap()
        override fun getString(key: String?, defValue: String?): String? = values[key] as? String ?: defValue
        @Suppress("UNCHECKED_CAST")
        override fun getStringSet(key: String?, defValues: MutableSet<String>?): MutableSet<String>? =
            values[key] as? MutableSet<String> ?: defValues
        override fun getInt(key: String?, defValue: Int): Int = values[key] as? Int ?: defValue
        override fun getLong(key: String?, defValue: Long): Long = values[key] as? Long ?: defValue
        override fun getFloat(key: String?, defValue: Float): Float = values[key] as? Float ?: defValue
        override fun getBoolean(key: String?, defValue: Boolean): Boolean = values[key] as? Boolean ?: defValue
        override fun contains(key: String?): Boolean = values.containsKey(key)
        override fun registerOnSharedPreferenceChangeListener(
            listener: SharedPreferences.OnSharedPreferenceChangeListener?,
        ) = Unit
        override fun unregisterOnSharedPreferenceChangeListener(
            listener: SharedPreferences.OnSharedPreferenceChangeListener?,
        ) = Unit

        override fun edit(): SharedPreferences.Editor = object : SharedPreferences.Editor {
            private val pending = linkedMapOf<String, Any?>()
            private val removals = mutableSetOf<String>()
            private var clearAll = false

            override fun putString(key: String?, value: String?): SharedPreferences.Editor = apply {
                if (key != null) {
                    removals.remove(key)
                    pending[key] = value
                }
            }
            override fun putStringSet(key: String?, values: MutableSet<String>?): SharedPreferences.Editor = apply {
                if (key != null) {
                    removals.remove(key)
                    pending[key] = values
                }
            }
            override fun putInt(key: String?, value: Int): SharedPreferences.Editor = apply {
                if (key != null) {
                    removals.remove(key)
                    pending[key] = value
                }
            }
            override fun putLong(key: String?, value: Long): SharedPreferences.Editor = apply {
                if (key != null) {
                    removals.remove(key)
                    pending[key] = value
                }
            }
            override fun putFloat(key: String?, value: Float): SharedPreferences.Editor = apply {
                if (key != null) {
                    removals.remove(key)
                    pending[key] = value
                }
            }
            override fun putBoolean(key: String?, value: Boolean): SharedPreferences.Editor = apply {
                if (key != null) {
                    removals.remove(key)
                    pending[key] = value
                }
            }
            override fun remove(key: String?): SharedPreferences.Editor = apply {
                if (key != null) {
                    pending.remove(key)
                    removals.add(key)
                }
            }
            override fun clear(): SharedPreferences.Editor = apply {
                clearAll = true
                pending.clear()
                removals.clear()
            }
            override fun commit(): Boolean {
                apply()
                return true
            }
            override fun apply() {
                if (clearAll) values.clear()
                removals.forEach { values.remove(it) }
                values.putAll(pending)
            }
        }
    }
}
