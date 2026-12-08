package com.sona.android.application.settings

object LogRedactor {
    private val authHeaderRegex = Regex(
        """(?i)(Authorization\s*:\s*)(Bearer|Basic|Token)\s+\S+""",
    )
    private val bearerRegex = Regex(
        """(?i)\b(Bearer)\s+[A-Za-z0-9\-._~+/]+=*""",
    )
    private val skKeyRegex = Regex(
        """\bsk-(?:proj-|ant-|live-|test-)?[A-Za-z0-9_-]{16,}\b""",
    )
    private val urlUserInfoRegex = Regex(
        """(?i)(https?://)([^/\s:@]+):([^@\s/]+)@""",
    )
    private val querySecretRegex = Regex(
        """(?i)([?&](?:api[_-]?key|apikey|token|access[_-]?token|secret|key|password|pass|sig|signature|x-amz-signature|x-amz-security-token)=)[^&\s"'<>]+""",
    )
    private val jsonSecretRegex = Regex(
        """(?i)("(?:api[_-]?key|access[_-]?key|secret[_-]?key|password|master[_-]?password|recovery[_-]?key|token|authorization)"\s*:\s*")([^"]+)(")""",
    )

    fun redact(input: String): String {
        if (input.isEmpty()) return input
        var output = authHeaderRegex.replace(input) { match ->
            "${match.groupValues[1]}${match.groupValues[2]} [REDACTED]"
        }
        output = bearerRegex.replace(output) { match ->
            "${match.groupValues[1]} [REDACTED]"
        }
        output = skKeyRegex.replace(output, "[REDACTED_KEY]")
        output = urlUserInfoRegex.replace(output) { match ->
            "${match.groupValues[1]}${match.groupValues[2]}:[REDACTED]@"
        }
        output = querySecretRegex.replace(output) { match ->
            "${match.groupValues[1]}[REDACTED]"
        }
        output = jsonSecretRegex.replace(output) { match ->
            "${match.groupValues[1]}[REDACTED]${match.groupValues[3]}"
        }
        return output
    }
}
