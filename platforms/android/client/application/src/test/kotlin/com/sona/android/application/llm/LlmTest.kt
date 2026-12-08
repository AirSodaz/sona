package com.sona.android.application.llm

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LlmTest {
    @Test fun `configuration requires valid endpoint model and key`() {
        val config = LlmConfig()
        assertTrue(config.validate("secret"))
        assertTrue(config.copy(baseUrl = "  https://api.openai.com  ").validate("secret"))
        assertFalse(config.validate(null))
        assertFalse(config.copy(baseUrl = "ftp://example.test").validate("secret"))
        assertFalse(config.copy(baseUrl = "http://").validate("secret"))
        assertFalse(config.copy(baseUrl = "https://:8080").validate("secret"))
        assertFalse(config.copy(model = " ").validate("secret"))
        assertTrue(LlmConfig(providerId = "ollama", strategy = "OLLAMA", baseUrl = "http://127.0.0.1:11434").validate(null))
        assertTrue(LlmConfig(providerId = "ollama", strategy = "OLLAMA", baseUrl = "http://[::1]:11434").validate(null))
    }

    @Test fun `progress clamps to valid percentage`() {
        assertEquals(0, LlmTaskProgress(0, 0).percent)
        assertEquals(50, LlmTaskProgress(1, 2).percent)
        assertEquals(100, LlmTaskProgress(4, 2).percent)
    }
}
