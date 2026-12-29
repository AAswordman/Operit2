import web_webview from '@ohos.web.webview';
import { WebSettings } from './WebSettingsHostApiImpl';
import { WebViewPlatformView } from './WebViewPlatformView';

export class WebViewSettings implements WebSettings {
  private readonly webView: WebViewPlatformView;
  private defaultUserAgent: string = '';
  private domStorageEnabled: boolean = false;
  private javaScriptCanOpenWindows: boolean = false;
  private multipleWindowsEnabled: boolean = false;
  private browserListeners: Set<(commit: boolean) => Promise<void>> = new Set();
  private originalFlags: Map<string, boolean> = new Map();
  private mixedMode: MixedMode = MixedMode.All;
  private cacheMode: CacheMode = CacheMode.Default;
  private backgroundColor: string = '';
  private javaScriptEnabled: boolean = false;
  private mediaRequiresUserGesture: boolean = false;
  private zoomEnabled: boolean = true;
  private overviewModeEnabled: boolean = false;
  private wideViewportEnabled: boolean = false;
  private fileAccessEnabled: boolean = true;
  private textZoomRatio: number = 0;
  private textZoomCallback?: (ratio: number) => void;
  private fullScreenRotateEnabled: boolean = false;

  constructor(webView: WebViewPlatformView) {
    this.webView = webView;
  }

  setDomStorageEnabled(flag: boolean): void {
    this.domStorageEnabled = flag;
  }

  getDomStorageEnabled(): boolean {
    return this.domStorageEnabled;
  }

  setJavaScriptCanOpenWindowsAutomatically(flag: boolean): void {
    this.javaScriptCanOpenWindows = flag;
    this.notifyBrowserSettings(false);
  }

  getJavaScriptCanOpenWindowsAutomatically(): boolean {
    return this.javaScriptCanOpenWindows;
  }

  setSupportMultipleWindows(support: boolean): void {
    this.multipleWindowsEnabled = support;
    this.notifyBrowserSettings(false);
  }

  getSupportMultipleWindows(): boolean {
    return this.multipleWindowsEnabled;
  }

  /** Registers a component until it detaches from this view. */
  onBrowserSettingsChanged(callback: (commit: boolean) => Promise<void>): () => void {
    this.browserListeners.add(callback);
    return (): void => { this.browserListeners.delete(callback); };
  }

  /** Updates attached components and optionally awaits the native frame. */
  private async notifyBrowserSettings(commit: boolean): Promise<void> {
    const pending: Promise<void>[] = [];
    this.browserListeners.forEach((listener: (commit: boolean) => Promise<void>): void => {
      pending.push(listener(commit));
    });
    await Promise.all(pending);
  }

  /** Keeps the setting that preceded the first override, including creation options. */
  private resolveFlag(key: string, value: boolean | null, current: boolean): boolean {
    if (value === null) {
      const original = this.originalFlags.get(key);
      this.originalFlags.delete(key);
      return original === undefined ? current : original;
    }
    if (!this.originalFlags.has(key)) this.originalFlags.set(key, current);
    return value;
  }

  /** Applies only ArkWeb attributes with an instance-scoped native effect. */
  async applyBrowserSettings(changes: Map<string, Object | null>): Promise<string[]> {
    const unsupported: string[] = [];
    for (const entry of changes) {
      const key = entry[0];
      const value = entry[1];
      if (key === 'mixedContentMode') {
        switch (value) {
          case null:
          case 'alwaysAllow': this.mixedMode = MixedMode.All; break;
          case 'neverAllow': this.mixedMode = MixedMode.None; break;
          case 'compatibilityMode': this.mixedMode = MixedMode.Compatible; break;
          default: unsupported.push(key);
        }
        continue;
      }
      if (key === 'cacheMode') {
        switch (value) {
          case null:
          case 'default': this.cacheMode = CacheMode.Default; break;
          case 'noCache': this.cacheMode = CacheMode.Online; break;
          case 'cacheElseNetwork': this.cacheMode = CacheMode.None; break;
          case 'cacheOnly': this.cacheMode = CacheMode.Only; break;
          default: unsupported.push(key);
        }
        continue;
      }
      if (value !== null && typeof value !== 'boolean') {
        unsupported.push(key);
        continue;
      }
      const flag = value as boolean | null;
      switch (key) {
        case 'domStorageEnabled':
          this.domStorageEnabled = this.resolveFlag(key, flag, this.domStorageEnabled);
          break;
        case 'javaScriptCanOpenWindowsAutomatically':
          this.javaScriptCanOpenWindows = this.resolveFlag(key, flag, this.javaScriptCanOpenWindows);
          break;
        case 'supportMultipleWindows':
          this.multipleWindowsEnabled = this.resolveFlag(key, flag, this.multipleWindowsEnabled);
          break;
        case 'allowFileAccess':
          this.fileAccessEnabled = this.resolveFlag(key, flag, this.fileAccessEnabled);
          break;
        case 'loadWithOverviewMode':
          this.overviewModeEnabled = this.resolveFlag(key, flag, this.overviewModeEnabled);
          break;
        case 'mediaPlaybackRequiresUserGesture':
          this.mediaRequiresUserGesture = this.resolveFlag(key, flag, this.mediaRequiresUserGesture);
          break;
        default: unsupported.push(key);
      }
    }
    if (unsupported.length < changes.size) await this.notifyBrowserSettings(true);
    return unsupported;
  }

  /** Returns this view's mixed content policy. */
  getMixedMode(): MixedMode {
    return this.mixedMode;
  }

  /** Returns this view's cache policy. */
  getCacheMode(): CacheMode {
    return this.cacheMode;
  }

  setBackgroundColor(color: number): void {
    this.backgroundColor = '#' + color.toString(16).padStart(8, '0');
  }

  getBackgroundColor(): string {
    return this.backgroundColor;
  }

  setJavaScriptEnabled(flag: boolean): void {
    this.javaScriptEnabled = flag;
  }

  getJavaScriptEnabled(): boolean {
    return this.javaScriptEnabled;
  }

  async setUserAgentString(userAgentString: string): Promise<void> {
    await this.webView.waitControllerAttached();
    this.webView.setCustomUserAgent(userAgentString);
    this.webView.getController().loadUrl(this.webView.getUrl());
  }

  setMediaPlaybackRequiresUserGesture(require: boolean): void {
    this.mediaRequiresUserGesture = require;
  }

  getMediaPlaybackRequiresUserGesture(): boolean {
    return this.mediaRequiresUserGesture;
  }

  setSupportZoom(support: boolean): void {
    this.zoomEnabled = support;
  }

  getSupportZoom(): boolean {
    return this.zoomEnabled;
  }

  setLoadWithOverviewMode(overview: boolean): void {
    this.overviewModeEnabled = overview;
  }

  getLoadWithOverviewMode(): boolean {
    return this.overviewModeEnabled;
  }

  setUseWideViewPort(use: boolean): void {
    this.wideViewportEnabled = use;
  }

  getUseWideViewPort(): boolean {
    return this.wideViewportEnabled;
  }

  setDisplayZoomControls(_enabled: boolean): void {
  }

  setBuiltInZoomControls(_enabled: boolean): void {
  }

  setAllowFileAccess(enabled: boolean): void {
    // Local file and asset loads must respect an explicit file access policy.
    if (this.originalFlags.has('allowFileAccess')) return;
    this.fileAccessEnabled = enabled;
    this.notifyBrowserSettings(false);
  }

  getAllowFileAccess(): boolean {
    return this.fileAccessEnabled;
  }

  setTextZoom(textZoom: number): void {
    this.textZoomRatio = textZoom;
    if (this.textZoomCallback) {
      this.textZoomCallback(textZoom);
    }
  }

  getTextZoom(): number {
    return this.textZoomRatio;
  }

  async getUserAgentString(): Promise<string> {
    if (this.webView.userAgentString.length > 0) {
      return this.webView.userAgentString;
    }
    if (this.webView.isWebviewBinding) {
      await this.webView.waitControllerAttached();
      return this.webView.getController().getCustomUserAgent();
    }
    if (this.defaultUserAgent.length > 0) {
      return this.defaultUserAgent;
    }
    web_webview.WebviewController.initializeWebEngine();
    this.defaultUserAgent = web_webview.WebviewController.getDefaultUserAgent();
    return this.defaultUserAgent;
  }

  onTextZoomChanged(callback: (ratio: number) => void): void {
    this.textZoomCallback = callback;
  }

  setAllowFullScreenRotate(enabled: boolean): void {
    this.fullScreenRotateEnabled = enabled;
  }

  getAllowFullScreenRotate(): boolean {
    return this.fullScreenRotateEnabled;
  }
}
