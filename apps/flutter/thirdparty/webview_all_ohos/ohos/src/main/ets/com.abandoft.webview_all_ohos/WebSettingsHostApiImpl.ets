import { InstanceManager } from './InstanceManager';
import { WebViewPlatformView } from './WebViewPlatformView';

export interface WebSettings {
  setDomStorageEnabled(flag: boolean): void;
  getDomStorageEnabled(): boolean;
  setJavaScriptCanOpenWindowsAutomatically(flag: boolean): void;
  getJavaScriptCanOpenWindowsAutomatically(): boolean;
  setSupportMultipleWindows(support: boolean): void;
  getSupportMultipleWindows(): boolean;
  /** Applies a delta to this view and reports keys that have no native effect. */
  applyBrowserSettings(changes: Map<string, Object | null>): Promise<string[]>;
  /** Observes attributes while an ArkUI Web component is mounted. */
  onBrowserSettingsChanged(callback: (commit: boolean) => Promise<void>): () => void;
  /** Returns the mixed content policy of this view. */
  getMixedMode(): MixedMode;
  /** Returns the resource cache policy of this view. */
  getCacheMode(): CacheMode;
  setBackgroundColor(color: number): void;
  getBackgroundColor(): string;
  setJavaScriptEnabled(flag: boolean): void;
  getJavaScriptEnabled(): boolean;
  setUserAgentString(userAgentString: string): void;
  setMediaPlaybackRequiresUserGesture(require: boolean): void;
  getMediaPlaybackRequiresUserGesture(): boolean;
  setSupportZoom(support: boolean): void;
  getSupportZoom(): boolean;
  setLoadWithOverviewMode(overview: boolean): void;
  getLoadWithOverviewMode(): boolean;
  setUseWideViewPort(use: boolean): void;
  getUseWideViewPort(): boolean;
  setDisplayZoomControls(enabled: boolean): void;
  setBuiltInZoomControls(enabled: boolean): void;
  setAllowFileAccess(enabled: boolean): void;
  getAllowFileAccess(): boolean;
  setTextZoom(textZoom: number): void;
  getTextZoom(): number;
  getUserAgentString(): Promise<string>;
  onTextZoomChanged(callback: (ratio: number) => void): void;
  setAllowFullScreenRotate(enabled: boolean): void;
  getAllowFullScreenRotate(): boolean;
}

export class WebSettingsCreator {
  createWebSettings(webView: WebViewPlatformView): WebSettings {
    return webView.getWebSettings();
  }
}

export class WebSettingsHostApiImpl {
  private readonly instanceManager: InstanceManager;
  private readonly creator: WebSettingsCreator;

  constructor(instanceManager: InstanceManager, creator: WebSettingsCreator) {
    this.instanceManager = instanceManager;
    this.creator = creator;
  }

  create(instanceId: number, webViewInstanceId: number): void {
    const webView = this.instanceManager.getInstance<WebViewPlatformView>(webViewInstanceId);
    this.instanceManager.addDartCreatedInstance(this.creator.createWebSettings(webView), instanceId);
  }

  setDomStorageEnabled(instanceId: number, flag: boolean): void {
    this.settings(instanceId).setDomStorageEnabled(flag);
  }

  setJavaScriptCanOpenWindowsAutomatically(instanceId: number, flag: boolean): void {
    this.settings(instanceId).setJavaScriptCanOpenWindowsAutomatically(flag);
  }

  setSupportMultipleWindows(instanceId: number, support: boolean): void {
    this.settings(instanceId).setSupportMultipleWindows(support);
  }

  setBackgroundColor(instanceId: number, color: number): void {
    this.settings(instanceId).setBackgroundColor(color);
  }

  setJavaScriptEnabled(instanceId: number, flag: boolean): void {
    this.settings(instanceId).setJavaScriptEnabled(flag);
  }

  setUserAgentString(instanceId: number, userAgentString: string): void {
    this.settings(instanceId).setUserAgentString(userAgentString);
  }

  setMediaPlaybackRequiresUserGesture(instanceId: number, require: boolean): void {
    this.settings(instanceId).setMediaPlaybackRequiresUserGesture(require);
  }

  setSupportZoom(instanceId: number, support: boolean): void {
    this.settings(instanceId).setSupportZoom(support);
  }

  setLoadWithOverviewMode(instanceId: number, overview: boolean): void {
    this.settings(instanceId).setLoadWithOverviewMode(overview);
  }

  setUseWideViewPort(instanceId: number, use: boolean): void {
    this.settings(instanceId).setUseWideViewPort(use);
  }

  setDisplayZoomControls(instanceId: number, enabled: boolean): void {
    this.settings(instanceId).setDisplayZoomControls(enabled);
  }

  setBuiltInZoomControls(instanceId: number, enabled: boolean): void {
    this.settings(instanceId).setBuiltInZoomControls(enabled);
  }

  setAllowFileAccess(instanceId: number, enabled: boolean): void {
    this.settings(instanceId).setAllowFileAccess(enabled);
  }

  setTextZoom(instanceId: number, textZoom: number): void {
    this.settings(instanceId).setTextZoom(textZoom);
  }

  getUserAgentString(instanceId: number): Promise<string> {
    return this.settings(instanceId).getUserAgentString();
  }

  setAllowFullScreenRotate(instanceId: number, enabled: boolean): void {
    this.settings(instanceId).setAllowFullScreenRotate(enabled);
  }

  private settings(instanceId: number): WebSettings {
    return this.instanceManager.getInstance<WebSettings>(instanceId);
  }
}
