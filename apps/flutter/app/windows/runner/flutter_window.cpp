#include "flutter_window.h"

#include <optional>
#include <cstdio>
#include <dwmapi.h>
#include <flutter/method_channel.h>
#include <flutter/standard_method_codec.h>

#include <desktop_multi_window/desktop_multi_window_plugin.h>
#include <file_selector_windows/file_selector_windows.h>
#include <record_windows/record_windows_plugin_c_api.h>

#include "crash_channel.h"
#include "engine_channel_lifetime.h"
#include "flutter/generated_plugin_registrant.h"
#include "operit_runtime_channel.h"
#include "system_audio_input_channel.h"

namespace {

/// Focus and auxiliary windows do not change the main application's visibility.
std::function<void()> RegisterAppVisibilityChannel(flutter::FlutterEngine* engine, HWND window) {
  using flutter::EncodableValue;
  auto channel = std::make_shared<flutter::MethodChannel<EncodableValue>>(
      engine->messenger(), "operit/app_visibility",
      &flutter::StandardMethodCodec::GetInstance());
  channel->SetMethodCallHandler([window](const auto& call, auto result) {
    if (call.method_name() == "getVisibility") {
      result->Success(EncodableValue(IsWindowVisible(window) && !IsIconic(window)));
    } else {
      result->NotImplemented();
    }
  });
  RegisterOperitEngineChannelShutdown(engine, [channel]() {
    channel->SetMethodCallHandler(nullptr);
  });
  return [channel, window, last = std::optional<bool>()]() mutable {
    const bool visible = IsWindowVisible(window) && !IsIconic(window);
    if (last == visible) return;
    last = visible;
    channel->InvokeMethod("visibilityChanged", std::make_unique<EncodableValue>(visible));
  };
}

/// Detaches recording transport before Flutter invalidates this engine's messenger.
void RegisterRecordingPluginLifetime(flutter::FlutterEngine* engine) {
  const auto registrar = engine->GetRegistrarForPlugin("RecordWindowsPluginCApi");
  RegisterOperitEngineChannelShutdown(engine, [registrar]() {
    RecordWindowsPluginCApiShutdownWithRegistrar(registrar);
  });
}

/// Hosts native window operations for the Flutter caption over the shared background.
void RegisterWindowChromeChannel(flutter::FlutterEngine* engine, HWND view) {
  using flutter::EncodableMap;
  using flutter::EncodableValue;
  auto channel = std::make_shared<flutter::MethodChannel<EncodableValue>>(
      engine->messenger(), "operit/window_chrome",
      &flutter::StandardMethodCodec::GetInstance());
  channel->SetMethodCallHandler(
      [view](const auto& call, auto result) {
        const HWND window = GetAncestor(view, GA_ROOT);
        if (!IsWindow(window)) {
          result->Error("window_unavailable", "Window is unavailable");
          return;
        }
        if (call.method_name() == "startDragging") {
          POINT cursor;
          if (!GetCursorPos(&cursor)) {
            result->Error("window_drag_failed", "Cannot read the window drag position");
            return;
          }
          ReleaseCapture();
          result->Success();
          SendMessage(window, WM_NCLBUTTONDOWN, HTCAPTION,
                      MAKELPARAM(cursor.x, cursor.y));
          return;
        }
        if (call.method_name() == "minimize" ||
            call.method_name() == "toggleMaximize" ||
            call.method_name() == "close") {
          const WPARAM command = call.method_name() == "close" ? SC_CLOSE :
              call.method_name() == "minimize" ? SC_MINIMIZE :
              IsZoomed(window) ? SC_RESTORE : SC_MAXIMIZE;
          // Post the operation so closing an engine cannot destroy its pending result.
          if (!PostMessage(window, WM_SYSCOMMAND, command, 0)) {
            result->Error("window_action_failed", "Cannot dispatch the window operation");
            return;
          }
          result->Success();
          return;
        }
        if (call.method_name() != "configure") {
          result->NotImplemented();
          return;
        }
        const auto* arguments = call.arguments()
            ? std::get_if<EncodableMap>(call.arguments()) : nullptr;
        if (!arguments) {
          result->Error("invalid_arguments", "Window appearance is required");
          return;
        }
        const auto dark_entry = arguments->find(EncodableValue("dark"));
        if (dark_entry == arguments->end() ||
            !std::holds_alternative<bool>(dark_entry->second)) {
          result->Error("invalid_arguments", "Window appearance is incomplete");
          return;
        }
        const BOOL dark = std::get<bool>(dark_entry->second);
        DwmSetWindowAttribute(window, DWMWA_USE_IMMERSIVE_DARK_MODE,
                              &dark, sizeof(dark));
        // Preserve the resize hit area without drawing a bright outline around
        // the wallpaper. DWM still draws the window shadow.
        const COLORREF border_color = DWMWA_COLOR_NONE;
        DwmSetWindowAttribute(window, DWMWA_BORDER_COLOR, &border_color,
                              sizeof(border_color));
        // Keep the system resize frame, shortcuts and taskbar integration. Flutter
        // owns the caption pixels so background media can extend behind its controls.
        const LONG_PTR style = GetWindowLongPtr(window, GWL_STYLE);
        if ((style & WS_CAPTION) != 0) {
          SetLastError(ERROR_SUCCESS);
          if (SetWindowLongPtr(window, GWL_STYLE, style & ~WS_CAPTION) == 0 &&
              GetLastError() != ERROR_SUCCESS) {
            result->Error("window_style_failed", "Cannot extend content into the caption");
            return;
          }
          if (!SetWindowPos(window, nullptr, 0, 0, 0, 0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER |
                            SWP_NOACTIVATE | SWP_FRAMECHANGED)) {
            result->Error("window_frame_failed", "Cannot refresh the window frame");
            return;
          }
        }
        result->Success(EncodableValue(32.0));
      });
  RegisterOperitEngineChannelShutdown(engine, [channel]() {
    channel->SetMethodCallHandler(nullptr);
  });
}

}  // namespace

/// Creates a window that owns one Flutter view controller.
FlutterWindow::FlutterWindow(const flutter::DartProject& project, bool data_rescue)
    : project_(project), data_rescue_(data_rescue) {}

/// Releases hosted engines before C++ destroys the controller member.
FlutterWindow::~FlutterWindow() {
  Destroy();
}

/// Initializes Flutter, plugins, and native channels for the window.
bool FlutterWindow::OnCreate() {
  if (!Win32Window::OnCreate()) {
    return false;
  }

  RECT frame = GetClientArea();

  // The size here must match the window dimensions to avoid unnecessary surface
  // creation / destruction in the startup path.
  flutter_controller_ = std::make_unique<flutter::FlutterViewController>(
      frame.right - frame.left, frame.bottom - frame.top, project_);
  // Ensure that basic setup of the controller was successful.
  if (!flutter_controller_->engine() || !flutter_controller_->view()) {
    return false;
  }
  if (data_rescue_) {
    FileSelectorWindowsRegisterWithRegistrar(
        flutter_controller_->engine()->GetRegistrarForPlugin("FileSelectorWindows"));
  } else {
    RegisterPlugins(flutter_controller_->engine());
    RegisterRecordingPluginLifetime(flutter_controller_->engine());
  }
  RegisterOperitRuntimeChannel(flutter_controller_->engine(), GetHandle());
  publish_visibility_ = RegisterAppVisibilityChannel(flutter_controller_->engine(), GetHandle());
  if (!data_rescue_) {
    RegisterOperitCrashChannel(flutter_controller_->engine());
    RegisterSystemAudioInputChannel(flutter_controller_->engine());
    RegisterWindowChromeChannel(flutter_controller_->engine(), GetHandle());
    DesktopMultiWindowSetWindowCreatedCallback([](void* controller) {
    auto* flutter_view_controller =
        reinterpret_cast<flutter::FlutterViewController*>(controller);
    RegisterPlugins(flutter_view_controller->engine());
    RegisterRecordingPluginLifetime(flutter_view_controller->engine());
    RegisterOperitRuntimeChannel(
        flutter_view_controller->engine(),
        flutter_view_controller->view()->GetNativeWindow());
    RegisterSystemAudioInputChannel(flutter_view_controller->engine());
    RegisterWindowChromeChannel(
        flutter_view_controller->engine(),
        flutter_view_controller->view()->GetNativeWindow());
    });
    DesktopMultiWindowSetWindowDestroyedCallback([](void* controller) {
      auto* flutter_view_controller =
          static_cast<flutter::FlutterViewController*>(controller);
      ShutdownOperitEngineChannels(flutter_view_controller->engine());
    });
  }
  SetChildContent(flutter_controller_->view()->GetNativeWindow());

  flutter_controller_->engine()->SetNextFrameCallback([&]() {
    this->Show();
  });

  // Flutter can complete the first frame before the "show window" callback is
  // registered. The following call ensures a frame is pending to ensure the
  // window is shown. It is a no-op if the first frame hasn't completed yet.
  flutter_controller_->ForceRedraw();

  return true;
}

/// Closes secondary engines before releasing the runtime and main controller.
void FlutterWindow::OnDestroy() {
  publish_visibility_ = nullptr;
  auto controller = std::move(flutter_controller_);
  if (controller) {
    DesktopMultiWindowShutdown();
    ShutdownOperitRuntimeChannel();
    ShutdownAllOperitEngineChannels();
    ShutdownSystemAudioInputChannel();
    ShutdownOperitCrashChannel();
    controller.reset();
  }

  Win32Window::OnDestroy();
}

/// Dispatches Windows messages through runtime hooks, Flutter, and Win32.
LRESULT
FlutterWindow::MessageHandler(HWND hwnd, UINT const message,
                              WPARAM const wparam,
                              LPARAM const lparam) noexcept {
  const bool minimized = IsIconic(hwnd) != FALSE;
  if (message == WM_ACTIVATE || message == WM_SHOWWINDOW ||
      (message == WM_SIZE && minimized != last_minimized_for_diagnostics_)) {
    std::fprintf(stdout,
        "[MainWindowLifecycle] platform=windows event=%s visible=%d minimized=%d "
        "foreground=%d eventValue=%llu\n",
        message == WM_ACTIVATE ? "WM_ACTIVATE" :
        message == WM_SHOWWINDOW ? "WM_SHOWWINDOW" : "WM_SIZE",
        IsWindowVisible(hwnd) != FALSE, minimized,
        GetForegroundWindow() == hwnd, static_cast<unsigned long long>(wparam));
    std::fflush(stdout);
  }
  if (message == WM_SIZE) last_minimized_for_diagnostics_ = minimized;
  // WINDOWPOSCHANGED observes the applied show/hide state, unlike WM_SHOWWINDOW.
  if (publish_visibility_ && (message == WM_WINDOWPOSCHANGED || message == WM_SIZE)) {
    publish_visibility_();
  }
  LRESULT operit_runtime_result = 0;
  if (HandleOperitNotificationActivationWindowMessage(
          message, wparam, lparam, &operit_runtime_result)) {
    return operit_runtime_result;
  }
  if (HandleOperitRuntimeChannelWindowMessage(message, wparam, lparam,
                                              &operit_runtime_result)) {
    return operit_runtime_result;
  }

  // Give Flutter, including plugins, an opportunity to handle window messages.
  if (flutter_controller_) {
    std::optional<LRESULT> result =
        flutter_controller_->HandleTopLevelWindowProc(hwnd, message, wparam,
                                                      lparam);
    if (result) {
      return *result;
    }

    switch (message) {
      case WM_FONTCHANGE:
        flutter_controller_->engine()->ReloadSystemFonts();
        break;
    }
  }

  return Win32Window::MessageHandler(hwnd, message, wparam, lparam);
}
