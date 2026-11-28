package me.rerere.search

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import me.rerere.ai.core.InputSchema
import me.rerere.search.SearchResult.SearchResultItem
import org.jsoup.Jsoup
import org.jsoup.nodes.Element
import java.net.URLEncoder
import java.util.Base64
import java.util.Locale
import kotlin.random.Random

object BingSearchService : SearchService<SearchServiceOptions.BingLocalOptions> {
    override val name: String = "Bing"

    override fun parameters(options: SearchServiceOptions.BingLocalOptions): InputSchema? =
        InputSchema.Obj(
            properties = buildJsonObject {
                put("query", buildJsonObject {
                    put("type", "string")
                    put("description", SEARCH_QUERY_DESCRIPTION)
                })
            },
            required = listOf("query")
        )

    override fun scrapingParameters(options: SearchServiceOptions.BingLocalOptions): InputSchema? = null

    private val UAS = listOf(
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
        "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36",
    )

    // www 国际节点与 cn 节点互为备份：单节点限流/换版面时另一节点常仍正常
    private val HOSTS = listOf("www.bing.com", "cn.bing.com")

    private const val MAX_ATTEMPTS = 3

    override suspend fun search(
        params: JsonObject,
        commonOptions: SearchCommonOptions,
        serviceOptions: SearchServiceOptions.BingLocalOptions
    ): Result<SearchResult> = withContext(Dispatchers.IO) {
        runCatching {
            val query = params["query"]?.jsonPrimitive?.content ?: error("query is required")
            val locale = Locale.getDefault()
            val acceptLanguage = "${locale.language}-${locale.country},${locale.language}"

            var lastError: Exception? = null
            var lastPageHadCaptcha = false

            for (attempt in 0 until MAX_ATTEMPTS) {
                val host = HOSTS[attempt % HOSTS.size]
                val ua = UAS[Random.nextInt(UAS.size)]
                val url = "https://$host/search?q=" + URLEncoder.encode(query, "UTF-8") + "&count=15&form=QBLH"

                val doc = try {
                    Jsoup.connect(url)
                        .userAgent(ua)
                        .header(
                            "Accept",
                            "text/html,application/xhtml+xml,application/xml;q=0.9,image/webp,*/*;q=0.8"
                        )
                        .header("Accept-Language", acceptLanguage)
                        .header("Accept-Encoding", "gzip, deflate, sdch")
                        .header("Accept-Charset", "utf-8")
                        // 不设 Connection 头：JDK HttpClient 视其为受限头会抛 IllegalArgumentException（keep-alive 本就是默认值）
                        .referrer("https://$host/")
                        .cookie("SRCHHPGUSR", "ULSR=1")
                        .timeout(8000)
                        .maxBodySize(4 * 1024 * 1024)
                        .get()
                } catch (e: Exception) {
                    lastError = e
                    if (attempt < MAX_ATTEMPTS - 1) delay(400L + Random.nextLong(600))
                    continue
                }

                if (isCaptchaPage(doc)) {
                    lastPageHadCaptcha = true
                    lastError = IllegalStateException("Bing returned a captcha page (rate limited)")
                    if (attempt < MAX_ATTEMPTS - 1) delay(800L + Random.nextLong(1200))
                    continue
                }

                val results = parseResults(doc)
                if (results.isNotEmpty()) {
                    return@runCatching SearchResult(items = results)
                }

                lastError = IllegalStateException("Search failed: no organic results found")
                // 空结果常是限流/版面抖动：退避后换节点重试
                if (attempt < MAX_ATTEMPTS - 1) delay(500L + Random.nextLong(800))
            }

            error(
                if (lastPageHadCaptcha) "Bing rate limited this device temporarily (captcha). Try again in a minute."
                else "${lastError?.message ?: "Search failed"} after $MAX_ATTEMPTS attempts"
            )
        }
    }

    private fun isCaptchaPage(doc: org.jsoup.nodes.Document): Boolean {
        val text = doc.select("title").text()
        return doc.selectFirst("#b_captcha") != null ||
                doc.selectFirst("form[action*=challenge]") != null ||
                text.contains("captcha", ignoreCase = true) ||
                text.contains("验证", ignoreCase = true)
    }

    private fun parseResults(doc: org.jsoup.nodes.Document): List<SearchResultItem> {
        return doc.select("li.b_algo").asSequence()
            .filterNot { isAd(it) }
            .mapNotNull { item ->
                val title = item.selectFirst("h2")?.text()?.takeIf { it.isNotBlank() } ?: return@mapNotNull null
                val href = item.selectFirst("h2 > a")?.let { resolveLink(it) } ?: return@mapNotNull null
                val snippet = item.selectFirst(".b_caption p")?.text()
                    ?: item.selectFirst(".b_tent")?.text()
                    ?: item.selectFirst("p")?.text()
                    ?: ""
                SearchResultItem(title = title, url = href, text = snippet)
            }
            // 同一页常有镜像/重复链接，按 主机+路径 去重
            .distinctBy { canonicalUrl(it.url) }
            .take(10)
            .toList()
    }

    private fun isAd(element: Element): Boolean {
        // Bing 原生广告：b_ad 容器 / 「广告」徽标 / data-bing-ad 属性
        if (element.className().contains("b_ad")) return true
        if (element.attr("data-bing-ad").isNotBlank()) return true
        if (element.selectFirst(".b_adSel") != null) return true
        val badge = element.selectFirst(".b_adBy, .sims")?.text()
        if (badge != null && (badge.contains("广告") || badge.contains("Ad", ignoreCase = true))) return true
        return false
    }

    /**
     * Bing 会把结果链接包成 https://host/ck/a?...&u=a1<base64url> 跳转，还原成真实目标；
     * 相对链接补全，坏链接返回 null。
     */
    private fun resolveLink(a: Element): String? {
        val raw = a.attr("abs:href").ifBlank { a.attr("href") }.ifBlank { return null }
        return try {
            if (raw.contains("/ck/a")) {
                val m = Regex("[?&]u=([^&]+)").find(raw)
                val u = m?.groupValues?.get(1)
                if (u != null) {
                    val payload = u.removePrefix("a1").removePrefix("a0")
                    val decoded = String(Base64.getUrlDecoder().decode(padBase64(payload)), Charsets.UTF_8)
                    if (decoded.startsWith("http")) decoded else raw
                } else raw
            } else raw
        } catch (_: Exception) {
            raw
        }
    }

    private fun padBase64(s: String): String =
        if (s.length % 4 == 0) s else s + "=" .repeat(4 - s.length % 4)

    private fun canonicalUrl(url: String): String {
        val noFrag = url.substringBefore('#').trimEnd('/')
        return noFrag.lowercase(Locale.ROOT).removePrefix("https://").removePrefix("http://").removePrefix("www.")
    }

    override suspend fun scrape(
        params: JsonObject,
        commonOptions: SearchCommonOptions,
        serviceOptions: SearchServiceOptions.BingLocalOptions
    ): Result<ScrapedResult> {
        return Result.failure(Exception("Scraping is not supported for Bing"))
    }
}
