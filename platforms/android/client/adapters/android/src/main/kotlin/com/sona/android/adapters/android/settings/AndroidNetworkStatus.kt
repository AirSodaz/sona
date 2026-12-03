package com.sona.android.adapters.android.settings

import android.content.Context
import android.net.ConnectivityManager
import com.sona.android.application.settings.NetworkStatusPort

class AndroidNetworkStatus internal constructor(
    private val meteredStatusProvider: () -> Boolean,
) : NetworkStatusPort {
    constructor(context: Context) : this(
        meteredStatusProvider = {
            val manager = context.applicationContext.getSystemService(ConnectivityManager::class.java)
            resolveMeteredStatus(manager)
        },
    )

    override fun isActiveNetworkMetered(): Boolean = meteredStatusProvider()

    companion object {
        internal fun resolveMeteredStatus(manager: ConnectivityManager?): Boolean =
            manager?.isActiveNetworkMetered ?: false
    }
}
