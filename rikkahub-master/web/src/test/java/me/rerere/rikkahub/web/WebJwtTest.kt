package me.rerere.rikkahub.web

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class WebJwtTest {
    private val issuer = "rikkahub-web"
    private val audience = "rikkahub-web-client"
    private val subject = "web-access"

    @Test
    fun signVerifyRoundTrip() {
        val now = System.currentTimeMillis()
        val token = WebJwt.sign(
            secret = "s3cret",
            issuer = issuer,
            audience = audience,
            subject = subject,
            issuedAtMillis = now,
            expiresAtMillis = now + 60_000,
        )
        assertTrue(WebJwt.verify(token, "s3cret", issuer, audience, subject))
    }

    @Test
    fun verifyRejectsWrongSecret() {
        val now = System.currentTimeMillis()
        val token = WebJwt.sign("s3cret", issuer, audience, subject, now, now + 60_000)
        assertFalse(WebJwt.verify(token, "other", issuer, audience, subject))
    }

    @Test
    fun verifyRejectsExpired() {
        val now = System.currentTimeMillis()
        val token = WebJwt.sign("s3cret", issuer, audience, subject, now - 120_000, now - 60_000)
        assertFalse(WebJwt.verify(token, "s3cret", issuer, audience, subject))
    }

    @Test
    fun verifyRejectsGarbage() {
        assertFalse(WebJwt.verify("not.a.jwt", "s3cret", issuer, audience, subject))
    }
}
