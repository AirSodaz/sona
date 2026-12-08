package com.sona.android.application.settings

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LogRedactorTest {
    @Test
    fun `redacts authorization headers, bearer tokens, api keys, url passwords, query secrets, and json fields`() {
        val raw = buildString {
            appendLine("Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.secret.sig")
            appendLine("Header Bearer abcDEF_123.456+789==")
            appendLine("Key sk-proj-abcdefghijklmnopqrstuvwxyz123456")
            appendLine("WebDAV https://alice:SuperSecretPass@dav.example.com/sona?token=tok123&x-amz-signature=sig999")
            appendLine("""{"api_key":"secret-val","recoveryKey":"rk-12345","safe":"keep-me"}""")
        }

        val redacted = LogRedactor.redact(raw)

        assertFalse(redacted.contains("eyJhbGciOiJIUzI1NiJ9"))
        assertFalse(redacted.contains("abcDEF_123"))
        assertFalse(redacted.contains("abcdefghijklmnopqrstuvwxyz"))
        assertFalse(redacted.contains("SuperSecretPass"))
        assertFalse(redacted.contains("tok123"))
        assertFalse(redacted.contains("sig999"))
        assertFalse(redacted.contains("secret-val"))
        assertTrue(redacted.contains("https://alice:[REDACTED]@dav.example.com/sona?token=[REDACTED]&x-amz-signature=[REDACTED]"))
        assertTrue(redacted.contains(""""safe":"keep-me""""))
    }

    @Test
    fun `leaves ordinary diagnostic text untouched`() {
        val message = "Sync completed in 142ms for 3 recordings"
        assertEquals(message, LogRedactor.redact(message))
    }
}
