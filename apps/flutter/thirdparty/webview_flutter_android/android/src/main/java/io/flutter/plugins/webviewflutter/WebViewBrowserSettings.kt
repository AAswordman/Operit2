package io.flutter.plugins.webviewflutter

import android.webkit.CookieManager
import android.webkit.WebSettings
import android.webkit.WebView
import androidx.webkit.WebSettingsCompat
import androidx.webkit.WebViewFeature

/** Keeps the host values captured before each active override on one WebView. */
internal class WebViewBrowserSettings(private val view: WebView) {
  private val originals = mutableMapOf<String, Any>()

  /** Applies only the supplied keys and reports unsupported settings and values. */
  fun applyChanges(changes: Map<String, Any?>): List<String> =
      changes.keys.filterNot { key ->
        try {
          applyChange(key, changes[key])
        } catch (unsupported: UnsupportedOperationException) {
          false
        }
      }

  /** Maps the platform contract to settings scoped to this view. */
  @Suppress("DEPRECATION")
  private fun applyChange(key: String, value: Any?): Boolean {
    val s = view.settings
    return when (key) {
      "domStorageEnabled" -> update(key, value, s::getDomStorageEnabled, s::setDomStorageEnabled)
      // Android documents WebSQL's database switch as process-wide.
      "databaseEnabled" -> false
      "javaScriptCanOpenWindowsAutomatically" ->
          update(key, value, s::getJavaScriptCanOpenWindowsAutomatically,
              s::setJavaScriptCanOpenWindowsAutomatically)
      "supportMultipleWindows" ->
          update(key, value, s::supportMultipleWindows, s::setSupportMultipleWindows)
      "allowFileAccess" -> update(key, value, s::getAllowFileAccess, s::setAllowFileAccess)
      "allowContentAccess" -> update(key, value, s::getAllowContentAccess, s::setAllowContentAccess)
      "allowFileAccessFromFileURLs" ->
          update(key, value, s::getAllowFileAccessFromFileURLs, s::setAllowFileAccessFromFileURLs)
      "allowUniversalAccessFromFileURLs" ->
          update(key, value, s::getAllowUniversalAccessFromFileURLs,
              s::setAllowUniversalAccessFromFileURLs)
      "builtInZoomControls" ->
          update(key, value, s::getBuiltInZoomControls, s::setBuiltInZoomControls)
      "displayZoomControls" ->
          update(key, value, s::getDisplayZoomControls, s::setDisplayZoomControls)
      "loadWithOverviewMode" ->
          update(key, value, s::getLoadWithOverviewMode, s::setLoadWithOverviewMode)
      "mixedContentMode" -> {
        val mode = when (value) {
          null -> null
          "alwaysAllow" -> WebSettings.MIXED_CONTENT_ALWAYS_ALLOW
          "neverAllow" -> WebSettings.MIXED_CONTENT_NEVER_ALLOW
          "compatibilityMode" -> WebSettings.MIXED_CONTENT_COMPATIBILITY_MODE
          else -> return false
        }
        update(key, mode, s::getMixedContentMode, s::setMixedContentMode)
      }
      "mediaPlaybackRequiresUserGesture" ->
          update(key, value, s::getMediaPlaybackRequiresUserGesture,
              s::setMediaPlaybackRequiresUserGesture)
      "cacheMode" -> {
        val mode = when (value) {
          null -> null
          "default" -> WebSettings.LOAD_DEFAULT
          "noCache" -> WebSettings.LOAD_NO_CACHE
          "cacheElseNetwork" -> WebSettings.LOAD_CACHE_ELSE_NETWORK
          "cacheOnly" -> WebSettings.LOAD_CACHE_ONLY
          else -> return false
        }
        update(key, mode, s::getCacheMode, s::setCacheMode)
      }
      "safeBrowsingEnabled" ->
          WebViewFeature.isFeatureSupported(WebViewFeature.SAFE_BROWSING_ENABLE) &&
              update(key, value, { WebSettingsCompat.getSafeBrowsingEnabled(s) },
                  { WebSettingsCompat.setSafeBrowsingEnabled(s, it) })
      "acceptThirdPartyCookies" -> {
        val cookies = CookieManager.getInstance()
        update(key, value, { cookies.acceptThirdPartyCookies(view) },
            { cookies.setAcceptThirdPartyCookies(view, it) })
      }
      else -> false
    }
  }

  /** Preserves the first host value across edits and verifies each write before clearing it. */
  private inline fun <reified T : Any> update(
      key: String, value: Any?, read: () -> T, write: (T) -> Unit
  ): Boolean {
    val target: T
    if (value == null) {
      if (key !in originals) return true
      target = originals.getValue(key) as T
    } else {
      if (value !is T) return false
      if (key !in originals) originals[key] = read()
      target = value
    }
    write(target)
    if (read() != target) return false
    if (value == null) originals.remove(key)
    return true
  }
}
