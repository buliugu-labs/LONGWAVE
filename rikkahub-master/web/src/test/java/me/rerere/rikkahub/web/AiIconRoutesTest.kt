package me.rerere.rikkahub.web

import io.ktor.client.request.get
import io.ktor.client.statement.bodyAsText
import io.ktor.http.HttpStatusCode
import io.ktor.server.routing.route
import io.ktor.server.routing.routing
import io.ktor.server.testing.testApplication
import me.rerere.rikkahub.web.routes.aiIconRoutes
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** ai-icon 路由冒烟：classpath /icons 命中已知图标，未知名字回落首字母 SVG */
class AiIconRoutesTest {
    @Test
    fun knownBrandServesPackagedIcon() = testApplication {
        routing {
            route("/api") {
                aiIconRoutes()
            }
        }
        val response = client.get("/api/ai-icon?name=OpenAI")
        assertEquals(HttpStatusCode.OK, response.status)
        assertTrue(response.headers["Content-Type"]!!.startsWith("image/svg+xml"))
        val body = response.bodyAsText()
        // openai.svg 来自 app/src/main/assets/icons（已拷入 :web resources）
        assertTrue("body head: ${body.take(80)}", body.startsWith("<svg"))
    }

    @Test
    fun unknownBrandFallsBackToLetterSvg() = testApplication {
        routing {
            route("/api") {
                aiIconRoutes()
            }
        }
        val response = client.get("/api/ai-icon?name=zzz-no-such-brand")
        assertEquals(HttpStatusCode.OK, response.status)
        val body = response.bodyAsText()
        assertTrue(body.contains("<svg"))
        assertTrue(body.contains("Z"))
    }
}
