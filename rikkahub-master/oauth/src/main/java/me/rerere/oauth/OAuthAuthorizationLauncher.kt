package me.rerere.oauth

/** 打开 OAuth 授权页面（Windows 移植版：不再绑定 Android Context）。 */
fun interface OAuthAuthorizationLauncher {
    fun launch(authorizationUrl: String)
}

/** 使用系统默认浏览器打开 OAuth 授权页面。 */
object SystemBrowserOAuthAuthorizationLauncher : OAuthAuthorizationLauncher {
    override fun launch(authorizationUrl: String) {
        val os = System.getProperty("os.name").lowercase()
        val command = when {
            os.contains("win") -> listOf("cmd", "/c", "start", "", authorizationUrl)
            os.contains("mac") -> listOf("open", authorizationUrl)
            else -> listOf("xdg-open", authorizationUrl)
        }
        ProcessBuilder(command).start()
    }
}
