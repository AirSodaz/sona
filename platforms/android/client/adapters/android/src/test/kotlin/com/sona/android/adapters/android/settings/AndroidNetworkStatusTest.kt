package com.sona.android.adapters.android.settings

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AndroidNetworkStatusTest {
    @Test
    fun `null ConnectivityManager defaults to unmetered`() {
        assertFalse(AndroidNetworkStatus.resolveMeteredStatus(null))
    }

    @Test
    fun `delegates active metered capability probe`() {
        var metered = false
        val status = AndroidNetworkStatus { metered }

        assertFalse(status.isActiveNetworkMetered())
        metered = true
        assertTrue(status.isActiveNetworkMetered())
    }
}
