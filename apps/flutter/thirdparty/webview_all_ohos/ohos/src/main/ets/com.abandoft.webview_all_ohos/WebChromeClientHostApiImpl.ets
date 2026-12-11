import web_webview from '@ohos.web.webview';
import { DVModel } from '@ohos/flutter_ohos/src/main/ets/view/DynamicView/dynamicView';
import { InstanceManager } from './InstanceManager';
import {
  CustomViewCallback,
  Reply,
  emptyReply
} from './OhosWebViewCallbackApiChannel';
import { WebChromeClientFlutterApiImpl } from './WebChromeClientFlutterApiImpl';
import { WebViewPlatformView } from './WebViewPlatformView';

export interface WebChromeClient {
  onProgressChanged(view: WebViewPlatformView, progress: number): void;
  onShowCustomView(view: DVModel, callback: CustomViewCallback): void;
  onHideCustomView(): void;
  onGeolocationPermissionsShowPrompt(origin: string, callback: JsGeolocation): void;
  onGeolocationPermissionsHidePrompt(): void;
  onShowFileChooser(
    webView: WebViewPlatformView,
    filePathCallback: FileSelectorResult,
    fileChooserParams: FileSelectorParam
  ): boolean;
  onPermissionRequest(request: PermissionRequest): void;
  onConsoleMessage(message: ConsoleMessage): void;
  onCreateWindow(
    webView: WebViewPlatformView,
    isDialog: boolean,
    isUserGesture: boolean,
    targetUrl: string,
    handler: ControllerHandler
  ): void;
  onJsAlert(webView: WebViewPlatformView, url: string, message: string, result: JsResult): boolean;
  onJsConfirm(webView: WebViewPlatformView, url: string, message: string, result: JsResult): boolean;
  onJsPrompt(
    webView: WebViewPlatformView,
    url: string,
    message: string,
    defaultValue: string,
    result: JsResult
  ): boolean;
}

export class WebChromeClientCreator {
  createWebChromeClient(flutterApi: WebChromeClientFlutterApiImpl): WebChromeClient {
    return new OhosWebChromeClient(flutterApi);
  }
}

export class WebChromeClientHostApiImpl {
  private readonly instanceManager: InstanceManager;
  private readonly creator: WebChromeClientCreator;
  private readonly flutterApi: WebChromeClientFlutterApiImpl;

  constructor(
    instanceManager: InstanceManager,
    creator: WebChromeClientCreator,
    flutterApi: WebChromeClientFlutterApiImpl
  ) {
    this.instanceManager = instanceManager;
    this.creator = creator;
    this.flutterApi = flutterApi;
  }

  create(instanceId: number): void {
    this.instanceManager.addDartCreatedInstance(this.creator.createWebChromeClient(this.flutterApi), instanceId);
  }

  setSynchronousReturnValueForOnShowFileChooser(instanceId: number, value: boolean): void {
    this.client(instanceId).setReturnValueForOnShowFileChooser(value);
  }

  setSynchronousReturnValueForOnConsoleMessage(instanceId: number, value: boolean): void {
    this.client(instanceId).setReturnValueForOnConsoleMessage(value);
  }

  setSynchronousReturnValueForOnJsAlert(instanceId: number, value: boolean): void {
    this.client(instanceId).setReturnValueForOnJsAlert(value);
  }

  setSynchronousReturnValueForOnJsConfirm(instanceId: number, value: boolean): void {
    this.client(instanceId).setReturnValueForOnJsConfirm(value);
  }

  setSynchronousReturnValueForOnJsPrompt(instanceId: number, value: boolean): void {
    this.client(instanceId).setReturnValueForOnJsPrompt(value);
  }

  private client(instanceId: number): OhosWebChromeClient {
    return this.instanceManager.getInstance<OhosWebChromeClient>(instanceId);
  }
}

@CustomDialog
struct PopupWebView {
  controller?: CustomDialogController;
  webViewController: web_webview.WebviewController = new web_webview.WebviewController();
  @State currentUrl: string = '';

  build() {
    Column() {
      Text(this.currentUrl).maxLines(2).textOverflow({ overflow: TextOverflow.Ellipsis })
      Web({ src: '', controller: this.webViewController })
        .javaScriptAccess(true)
        .multiWindowAccess(false)
        .onPageBegin((event: ESObject): void => { this.currentUrl = event.url as string; })
        .onWindowExit(() => {
          if (this.controller) {
            this.controller.close();
          }
        })
    }
  }
}

class OhosWebChromeClient implements WebChromeClient {
  private readonly flutterApi: WebChromeClientFlutterApiImpl;
  private readonly emptyReply: Reply<void> = emptyReply<void>();
  private returnValueForOnShowFileChooser: boolean = false;
  private returnValueForOnConsoleMessage: boolean = false;
  private returnValueForOnJsAlert: boolean = false;
  private returnValueForOnJsConfirm: boolean = false;
  private returnValueForOnJsPrompt: boolean = false;

  constructor(flutterApi: WebChromeClientFlutterApiImpl) {
    this.flutterApi = flutterApi;
  }

  onProgressChanged(view: WebViewPlatformView, progress: number): void {
    this.flutterApi.onProgressChangedImpl(this, view, progress, this.emptyReply);
  }

  onShowCustomView(view: DVModel, callback: CustomViewCallback): void {
    this.flutterApi.onShowCustomViewImpl(this, view, callback, this.emptyReply);
  }

  onHideCustomView(): void {
    this.flutterApi.onHideCustomViewImpl(this, this.emptyReply);
  }

  onGeolocationPermissionsShowPrompt(origin: string, callback: JsGeolocation): void {
    this.flutterApi.onGeolocationPermissionsShowPromptImpl(this, origin, callback, this.emptyReply);
  }

  onGeolocationPermissionsHidePrompt(): void {
    this.flutterApi.onGeolocationPermissionsHidePromptImpl(this, this.emptyReply);
  }

  onShowFileChooser(
    webView: WebViewPlatformView,
    filePathCallback: FileSelectorResult,
    fileChooserParams: FileSelectorParam
  ): boolean {
    const shouldHandleResult = this.returnValueForOnShowFileChooser;
    this.flutterApi.onShowFileChooserImpl(this, webView, fileChooserParams, {
      reply: (paths: Array<string>): void => {
        if (shouldHandleResult && paths != null) {
          filePathCallback.handleFileList(paths);
        }
      }
    });
    return shouldHandleResult;
  }

  onPermissionRequest(request: PermissionRequest): void {
    this.flutterApi.onPermissionRequestImpl(this, request, this.emptyReply);
  }

  onConsoleMessage(message: ConsoleMessage): void {
    this.flutterApi.onConsoleMessageImpl(this, message, this.emptyReply);
  }

  onCreateWindow(
    webView: WebViewPlatformView,
    _isDialog: boolean,
    _isUserGesture: boolean,
    targetUrl: string,
    handler: ControllerHandler
  ): void {
    const existingDialog = webView.getDialogController();
    if (existingDialog != null) {
      existingDialog.close();
    }
    const webViewController = new web_webview.WebviewController();
    const dialogController = new CustomDialogController({
      builder: PopupWebView({ webViewController: webViewController, currentUrl: targetUrl })
    });
    try {
      dialogController.open();
      handler.setWebController(webViewController);
      webView.setDialogController(dialogController);
    } catch (error) {
      dialogController.close();
      throw error as Error;
    }
  }

  onJsAlert(_webView: WebViewPlatformView, url: string, message: string, result: JsResult): boolean {
    if (!this.returnValueForOnJsAlert) {
      return false;
    }
    this.flutterApi.onJsAlertImpl(this, url, message, {
      reply: (): void => {
        result.handleConfirm();
      }
    });
    return true;
  }

  onJsConfirm(_webView: WebViewPlatformView, url: string, message: string, result: JsResult): boolean {
    if (!this.returnValueForOnJsConfirm) {
      return false;
    }
    this.flutterApi.onJsConfirmImpl(this, url, message, {
      reply: (confirmed: boolean | null): void => {
        if (confirmed) {
          result.handleConfirm();
        } else {
          result.handleCancel();
        }
      }
    });
    return true;
  }

  onJsPrompt(
    _webView: WebViewPlatformView,
    url: string,
    message: string,
    defaultValue: string,
    result: JsResult
  ): boolean {
    if (!this.returnValueForOnJsPrompt) {
      return false;
    }
    this.flutterApi.onJsPromptImpl(this, url, message, defaultValue, {
      reply: (value: string | null): void => {
        if (value != null) {
          result.handlePromptConfirm(value);
        } else {
          result.handleCancel();
        }
      }
    });
    return true;
  }

  setReturnValueForOnShowFileChooser(value: boolean): void {
    this.returnValueForOnShowFileChooser = value;
  }

  setReturnValueForOnConsoleMessage(value: boolean): void {
    this.returnValueForOnConsoleMessage = value;
  }

  setReturnValueForOnJsAlert(value: boolean): void {
    this.returnValueForOnJsAlert = value;
  }

  setReturnValueForOnJsConfirm(value: boolean): void {
    this.returnValueForOnJsConfirm = value;
  }

  setReturnValueForOnJsPrompt(value: boolean): void {
    this.returnValueForOnJsPrompt = value;
  }
}
