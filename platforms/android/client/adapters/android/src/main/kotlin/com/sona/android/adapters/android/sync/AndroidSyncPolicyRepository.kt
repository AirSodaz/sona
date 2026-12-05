package com.sona.android.adapters.android.sync

import android.content.Context
import androidx.datastore.core.DataStore
import androidx.datastore.core.handlers.ReplaceFileCorruptionHandler
import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.emptyPreferences
import androidx.datastore.preferences.core.longPreferencesKey
import androidx.datastore.preferences.preferencesDataStoreFile
import com.sona.android.application.sync.SyncPolicy
import com.sona.android.application.sync.SyncPolicyPort
import java.io.IOException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.catch
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map

class AndroidSyncPolicyRepository internal constructor(
    private val dataStore: DataStore<Preferences>,
) : SyncPolicyPort {
    override val policy: Flow<SyncPolicy> = dataStore.data
        .catch { error ->
            if (error is IOException) {
                emit(emptyPreferences())
            } else {
                throw error
            }
        }
        .map { prefs ->
            SyncPolicy(
                autoSyncEnabled = prefs[AUTO_SYNC_ENABLED] ?: true,
                periodicIntervalHours = (prefs[PERIODIC_INTERVAL_HOURS] ?: 6L).coerceIn(1L, 24L),
                wifiOnly = prefs[WIFI_ONLY] ?: false,
            )
        }
        .distinctUntilChanged()

    override suspend fun load(): SyncPolicy = policy.first()

    override suspend fun update(policy: SyncPolicy) {
        dataStore.edit { prefs ->
            prefs[AUTO_SYNC_ENABLED] = policy.autoSyncEnabled
            prefs[PERIODIC_INTERVAL_HOURS] = policy.periodicIntervalHours.coerceIn(1L, 24L)
            prefs[WIFI_ONLY] = policy.wifiOnly
        }
    }

    companion object {
        private const val DATASTORE_NAME = "sync_policy"
        private val AUTO_SYNC_ENABLED = booleanPreferencesKey("auto_sync_enabled")
        private val PERIODIC_INTERVAL_HOURS = longPreferencesKey("periodic_interval_hours")
        private val WIFI_ONLY = booleanPreferencesKey("wifi_only")

        @JvmStatic
        fun create(context: Context): AndroidSyncPolicyRepository =
            AndroidSyncPolicyRepository(
                dataStore = PreferenceDataStoreFactory.create(
                    corruptionHandler = ReplaceFileCorruptionHandler { emptyPreferences() },
                    scope = CoroutineScope(SupervisorJob() + Dispatchers.IO),
                    produceFile = {
                        context.applicationContext.preferencesDataStoreFile(DATASTORE_NAME)
                    },
                ),
            )
    }
}
