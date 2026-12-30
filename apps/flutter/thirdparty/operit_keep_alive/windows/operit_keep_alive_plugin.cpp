#include "include/operit_keep_alive/operit_keep_alive_plugin.h"
#include <flutter/method_channel.h>
#include <flutter/plugin_registrar_windows.h>
#include <flutter/standard_method_codec.h>
#include <windows.h>
#include <shellapi.h>
#include <shellscalingapi.h>
#include "tray_menu.h"

#include <memory>
#include <optional>
#include <set>
#include <stdexcept>
#include <string>
#include <vector>
#include <cstdint>
#include <chrono>

namespace {
using Value = flutter::EncodableValue;
using Map = flutter::EncodableMap;
constexpr UINT kTrayMessage = WM_APP + 0x5b3;
constexpr UINT kTrayId = 1;
constexpr UINT kOpen = 1;
constexpr UINT kExit = 2;
constexpr UINT kExitKeepCore = 3;
constexpr UINT kNewWindow = 4;
constexpr UINT kWorkBase = 100;
constexpr UINT kMaxTrayRetries = 3;
constexpr UINT kTrayRetryDelaysMs[] = {250, 750, 1500};

/// Retains action identity independently of live updates while a native menu is open.
struct WorkItem {
  std::string id;
  Map activation;
  std::wstring title, subtitle, open, stop;
  bool can_stop;
  int64_t started;
};

/// Keeps nested window callbacks from starting another native tray operation.
struct TrayOperationGuard {
  explicit TrayOperationGuard(bool& state)
      : in_progress(state), previous(state) {
    in_progress = true;
  }
  ~TrayOperationGuard() { in_progress = previous; }
  TrayOperationGuard(const TrayOperationGuard&) = delete;
  TrayOperationGuard& operator=(const TrayOperationGuard&) = delete;

  bool& in_progress;
  const bool previous;
};

/// Decodes an explicit UTF-8 protocol string without substituting application text.
std::string String(const Map& arguments, const char* key) {
  const auto entry = arguments.find(Value(key));
  if (entry == arguments.end() || !std::holds_alternative<std::string>(entry->second)) {
    throw std::invalid_argument(std::string("Missing keep-alive argument: ") + key);
  }
  const auto& value = std::get<std::string>(entry->second);
  if (value.empty()) throw std::invalid_argument("Keep-alive strings must not be empty");
  return value;
}

/// Reads the two integer encodings defined by Flutter's standard message codec.
int64_t Integer(const Value& value) {
  if (const auto* int32Value = std::get_if<int32_t>(&value)) return *int32Value;
  if (const auto* int64Value = std::get_if<int64_t>(&value)) return *int64Value;
  throw std::invalid_argument("Expected work revision integer");
}

/// Converts validated protocol text to Windows UTF-16.
std::wstring Wide(const std::string& text) {
  const int length = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, text.data(),
                                        static_cast<int>(text.size()), nullptr, 0);
  if (length == 0) throw std::invalid_argument("Invalid keep-alive UTF-8 text");
  std::wstring value(length, L'\0');
  if (MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, text.data(),
                         static_cast<int>(text.size()), value.data(), length) == 0) {
    throw std::runtime_error("Unable to decode keep-alive text");
  }
  return value;
}

/// Owns the main window's tray icon without replacing its Flutter engine or Core.
class KeepAlivePlugin final : public flutter::Plugin {
 public:
  /// Installs only message routing until the main Dart entrypoint initializes residency.
  explicit KeepAlivePlugin(flutter::PluginRegistrarWindows* registrar)
      : registrar_(registrar),
        channel_(std::make_unique<flutter::MethodChannel<Value>>(
            registrar->messenger(), "operit/keep_alive", &flutter::StandardMethodCodec::GetInstance())) {
    delegate_ = registrar_->RegisterTopLevelWindowProcDelegate(
        [this](HWND window, UINT message, WPARAM wparam, LPARAM lparam) {
          return WindowMessage(window, message, wparam, lparam);
        });
    channel_->SetMethodCallHandler(
        [this](const flutter::MethodCall<Value>& call,
               std::unique_ptr<flutter::MethodResult<Value>> result) {
          Handle(call, std::move(result));
        });
  }

  /// Releases native resources during plugin registrar destruction.
  ~KeepAlivePlugin() override {
    if (screen_on_) SetThreadExecutionState(ES_CONTINUOUS);
    initialized_ = false;
    trayRecoveryActive_ = false;
    CancelTrayRetry();
    // Flutter has already detached the engine from its messenger at this point.
    // The registrar owns the messenger and releases its handlers after plugins.
    registrar_->UnregisterTopLevelWindowProcDelegate(delegate_);
    if (tray_added_) Shell_NotifyIconW(NIM_DELETE, &tray_);
  }

 private:
  /// Encodes the actual window-residency policy and explicit work leases.
  Map Report(const std::string& detail =
      "Closing the main window hides it to the tray and retains the Core engine.") const {
    return {{Value("protection"), Value(tray_added_ ? "continuous" : "unavailable")},
            {Value("closeToTray"), Value(initialized_ && tray_added_)},
            {Value("activeLeases"), Value(static_cast<int64_t>(leases_.size()))},
            {Value("detail"), Value(detail)}};
  }

  /// Publishes shell errors without treating failed tray registration as successful protection.
  void ReportFailure(const std::string& error) {
    channel_->InvokeMethod("protectionChanged", std::make_unique<Value>(Report(error)));
  }

  /// Invalidates queued timer messages before removing this window's timer.
  void CancelTrayRetry() {
    const auto timer = trayRetryTimerId_;
    trayRetryTimerId_ = 0;
    trayRetryDueAt_ = 0;
    if (timer != 0 && window_ != nullptr) KillTimer(window_, timer);
  }

  /// Resets recovery only after registration succeeds or Dart rebinds the host.
  void ResetTrayRecovery() {
    trayRecoveryActive_ = false;
    CancelTrayRetry();
    trayRetryCount_ = 0;
    trayFailureReported_ = false;
    // The active operation's guard owns trayRetryInProgress_, including reentry.
  }

  /// Reports one continuous outage and restores access to the retained window.
  void ReportTrayFailureOnce(const std::string& error) {
    if (!initialized_ || closing_ || tray_added_ || trayFailureReported_) return;
    trayFailureReported_ = true;
    Open();
    // Open can dispatch nested messages that exit, destroy, or reinitialize us.
    if (initialized_ && !closing_ && !tray_added_ && trayFailureReported_) {
      ReportFailure(error);
    }
  }

  /// Arms one window timer; each delivered retry consumes one bounded attempt.
  void ScheduleTrayRetry() {
    if (!initialized_ || closing_ || window_ == nullptr || tray_added_ ||
        !trayRecoveryActive_ || trayRetryTimerId_ != 0) return;
    if (trayRetryCount_ >= kMaxTrayRetries) {
      trayRecoveryActive_ = false;
      OutputDebugStringA("Operit keep_alive: tray recovery exhausted after 4 attempts.\n");
      return;
    }
    const auto window = window_;
    const UINT delay = kTrayRetryDelaysMs[trayRetryCount_];
    const auto timer = reinterpret_cast<UINT_PTR>(this);
    trayRetryDueAt_ = GetTickCount64() + delay;
    if (SetTimer(window_, reinterpret_cast<UINT_PTR>(this), delay, nullptr) == 0) {
      trayRetryDueAt_ = 0;
      trayRecoveryActive_ = false;
      OutputDebugStringA("Operit keep_alive: unable to schedule tray retry; recovery stopped.\n");
      return;
    }
    if (!initialized_ || closing_ || window_ != window || !trayRecoveryActive_) {
      KillTimer(window, timer);
      trayRetryDueAt_ = 0;
      return;
    }
    trayRetryTimerId_ = timer;
  }

  /// Restores the shell icon without a modal message loop or parallel attempts.
  void TryRestoreTray() {
    if (!initialized_ || closing_ || window_ == nullptr || tray_added_ ||
        !trayRecoveryActive_ || trayRetryInProgress_) return;
    TrayOperationGuard operation(trayRetryInProgress_);
    try {
      AddTray();
    } catch (const std::exception& error) {
      const auto diagnostic = std::string("Operit keep_alive: tray registration attempt ") +
          std::to_string(trayRetryCount_ + 1) + "/" + std::to_string(kMaxTrayRetries + 1) +
          " failed: " + error.what() + "\n";
      OutputDebugStringA(diagnostic.c_str());
      ScheduleTrayRetry();
      ReportTrayFailureOnce(error.what());
      return;
    }
    if (initialized_ && !closing_ && tray_added_) {
      channel_->InvokeMethod("protectionChanged", std::make_unique<Value>(Report()));
    }
  }

  /// Registers the main window's own icon and uses the current shell notification protocol.
  void AddTray() {
    if (!Shell_NotifyIconW(NIM_ADD, &tray_)) throw std::runtime_error("Unable to register the system tray icon");
    tray_.uVersion = NOTIFYICON_VERSION_4;
    if (!Shell_NotifyIconW(NIM_SETVERSION, &tray_)) {
      Shell_NotifyIconW(NIM_DELETE, &tray_);
      throw std::runtime_error("Unable to configure the system tray protocol");
    }
    tray_added_ = true;
    ResetTrayRecovery();
  }

  /// Replaces only the native menu text without changing action IDs or leases.
  void UpdateMenuLabels(const Map& arguments) {
    const auto open = Wide(String(arguments, "openLabel"));
    const auto exit_keep_core = Wide(String(arguments, "exitKeepCoreLabel"));
    const auto exit = Wide(String(arguments, "exitLabel"));
    new_window_ = Wide(String(arguments, "newWindowLabel"));
    open_ = open;
    exit_keep_core_ = exit_keep_core;
    exit_ = exit;
  }

  /// Binds each Dart lifetime to the retained engine window and its single tray icon.
  void Initialize(const Map& arguments) {
    auto* view = registrar_->GetView();
    if (view == nullptr) throw std::runtime_error("Keep-alive requires the main Flutter view");
    const auto window = GetAncestor(view->GetNativeWindow(), GA_ROOT);
    if (window == nullptr) throw std::runtime_error("Main window is unavailable");
    if (initialized_ && window != window_) throw std::logic_error("Keep-alive window ownership changed");
    const auto title = Wide(String(arguments, "applicationName"));
    UpdateMenuLabels(arguments);
    const auto taskbar_created = RegisterWindowMessageW(L"TaskbarCreated");
    if (taskbar_created == 0) throw std::runtime_error("Unable to register shell lifecycle message");
    NOTIFYICONDATAW tray{};
    tray.cbSize = sizeof(tray);
    tray.hWnd = window;
    tray.uID = kTrayId;
    tray.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    tray.uCallbackMessage = kTrayMessage;
    tray.hIcon = reinterpret_cast<HICON>(GetClassLongPtr(window, GCLP_HICON));
    if (tray.hIcon == nullptr) throw std::runtime_error("Main window has no application icon");
    if (title.size() >= sizeof(tray.szTip) / sizeof(wchar_t)) {
      throw std::invalid_argument("Application tray title is too long");
    }
    wcscpy_s(tray.szTip, title.c_str());
    TrayOperationGuard operation(trayRetryInProgress_);
    ResetTrayRecovery();
    const bool modify_tray = initialized_ && tray_added_;
    if (modify_tray) {
      if (!Shell_NotifyIconW(NIM_MODIFY, &tray)) throw std::runtime_error("Unable to update the system tray icon");
      tray.uVersion = NOTIFYICON_VERSION_4;
      tray_added_ = true;
    }
    window_ = window;
    title_ = title;
    taskbar_created_ = taskbar_created;
    tray_ = tray;
    if (!modify_tray) {
      tray_added_ = false;
      AddTray();
    }

    // Hot restart replaces Dart without destroying this plugin or releasing its leases.
    leases_.clear();
    work_items_.clear();
    work_summary_.clear();
    work_revision_ = -1;
    closing_ = false;
    initialized_ = true;
  }

  /// Reports only main-window actions to the identity session.
  void WindowAction(const char* action) {
    channel_->InvokeMethod("windowAction", std::make_unique<Value>(action));
  }

  /// Restores the retained window and foregrounds its existing Flutter engine.
  void Open() {
    ShowWindow(window_, IsIconic(window_) ? SW_RESTORE : SW_SHOW);
    SetForegroundWindow(window_);
  }

  /// Exits the frontend while the gateway keeps serving other frontends.
  void Exit() {
    if (!PostMessageW(window_, WM_CLOSE, 0, 0)) throw std::runtime_error("Unable to request application shutdown");
    closing_ = true;
    trayRecoveryActive_ = false;
    CancelTrayRetry();
  }

  /// Full-stop exit: Dart stops the gateway through the runtime Host before
  /// quitting via the `quit` method. Client exits never stop the gateway on
  /// their own; this menu action is the explicit stop.
  void ExitStoppingCore() {
    channel_->InvokeMethod("exitRequested", std::make_unique<Value>(Map{{Value("mode"), Value("stopCore")}}));
  }

  /// Replaces the complete work revision and updates the tray's compact description.
  void PublishWork(const Map& arguments) {
    const auto revision = Integer(arguments.at(Value("revision")));
    if (revision <= work_revision_) return;
    const auto& items = std::get<flutter::EncodableList>(arguments.at(Value("items")));
    if (items.size() > 10000) throw std::invalid_argument("Too many work menu entries");
    std::vector<WorkItem> next;
    for (const auto& encoded : items) {
      const auto& item = std::get<Map>(encoded);
      if (!std::holds_alternative<std::monostate>(item.at(Value("endedAtMillis")))) continue;
      next.push_back({String(item, "workId"), std::get<Map>(item.at(Value("activation"))), Wide(String(item, "title")),
          Wide(String(item, "subtitle")), Wide(String(item, "openLabel")), Wide(String(item, "stopLabel")),
          std::get<bool>(item.at(Value("canStop"))), Integer(item.at(Value("startedAtMillis")))});
    }
    const auto summary = Wide(String(arguments, "summary"));
    const auto tooltip = title_ + L" · " + summary;
    wcsncpy_s(tray_.szTip, tooltip.c_str(), _TRUNCATE);
    if (!Shell_NotifyIconW(NIM_MODIFY, &tray_)) throw std::runtime_error("Unable to update work tray text");
    work_items_ = std::move(next);
    work_summary_ = summary;
    work_revision_ = revision;
  }

  /// Computes live duration when a menu opens.
  static std::wstring Elapsed(const WorkItem& work) {
    const auto ended = std::chrono::duration_cast<std::chrono::milliseconds>(
        std::chrono::system_clock::now().time_since_epoch()).count();
    const auto seconds = (ended - work.started) / 1000;
    wchar_t text[64];
    swprintf_s(text, L"%02lld:%02lld", static_cast<long long>(seconds / 60), static_cast<long long>(seconds % 60));
    return text;
  }

  /// Emits one explicit system action against the menu snapshot selected by the user.
  void WorkAction(const WorkItem& item, const char* action) {
    if (std::string(action) == "open") Open();
    channel_->InvokeMethod("workAction", std::make_unique<Value>(Map{
        {Value("workId"), Value(item.id)}, {Value("activation"), Value(item.activation)}, {Value("action"), Value(action)}}));
  }

  /// Presents native open and exit actions through the shell tray menu.
  void Menu() {
    if (active_menu_) return;
    const auto works = work_items_;
    POINT cursor{};
    UINT dpi, vertical;
    if (!GetCursorPos(&cursor) || FAILED(GetDpiForMonitor(
            MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST), MDT_EFFECTIVE_DPI, &dpi, &vertical)))
      throw std::runtime_error("Unable to locate tray menu");

    TrayMenu menu(dpi);
    const auto root = menu.root();
    menu.Add(root, kOpen, open_, 0xE8A7);
    menu.Add(root, kNewWindow, new_window_, 0xE78B);
    if (!works.empty()) {
      const auto tasks = menu.Submenu(root, work_summary_, 0xE9D9);
      for (size_t i = 0; i < works.size(); ++i) {
        const auto& work = works[i];
        const auto details = menu.Submenu(tasks, work.title, 0xE8BD);
        const UINT command = kWorkBase + static_cast<UINT>(i) * 2;
        menu.Add(details, 0, work.subtitle + L" · " + Elapsed(work), 0xE823);
        menu.Add(details, command, work.open, 0xE8A7);
        if (work.can_stop) menu.Add(details, command + 1, work.stop, 0xE71A);
      }
    }
    menu.Add(root, 0, L"", 0);
    menu.Add(root, kExitKeepCore, exit_keep_core_, 0xE81E);
    menu.Add(root, kExit, exit_, 0xE7E8);
    SetForegroundWindow(window_);
    active_menu_ = &menu;
    const UINT selected = TrackPopupMenu(root, TPM_RETURNCMD | TPM_RIGHTBUTTON,
        cursor.x, cursor.y, 0, window_, nullptr);
    active_menu_ = nullptr;
    PostMessageW(window_, WM_NULL, 0, 0);
    if (selected == kOpen) Open();
    if (selected == kNewWindow) WindowAction("newWindow");
    if (selected == kExitKeepCore) WindowAction("exit");
    if (selected == kExit) ExitStoppingCore();
    if (selected >= kWorkBase) {
      const auto index = (selected - kWorkBase) / 2;
      if (index >= works.size()) throw std::runtime_error("Invalid work menu selection");
      WorkAction(works[index], (selected - kWorkBase) % 2 == 0 ? "open" : "stop");
    }
  }

  /// Handles close and shell lifecycle messages exclusively for the main owner window.
  std::optional<LRESULT> WindowMessage(HWND window, UINT message, WPARAM wparam, LPARAM lparam) {
    if (window != window_) return std::nullopt;
    if (active_menu_ && active_menu_->Handle(message, wparam, lparam)) return TRUE;
    if (message == WM_DESTROY || message == WM_NCDESTROY) {
      initialized_ = false;
      trayRecoveryActive_ = false;
      CancelTrayRetry();
      return std::nullopt;
    }
    if (!initialized_) return std::nullopt;
    try {
      if (message == WM_SHOWWINDOW && wparam && !closing_) WindowAction("shown");
      if (message == WM_CLOSE && !closing_) {
        if (!tray_added_) throw std::runtime_error("Tray icon is unavailable; the Core window must remain open");
        ShowWindow(window_, SW_HIDE);
        WindowAction("hidden");
        return 0;
      }
      if (message == WM_TIMER) {
        if (wparam != reinterpret_cast<UINT_PTR>(this)) return std::nullopt;
        if (closing_ || trayRetryTimerId_ == 0 || wparam != trayRetryTimerId_ ||
            !trayRecoveryActive_) return 0;
        // KillTimer leaves queued WM_TIMER messages; do not let them retry early.
        // Reentry leaves the timer armed so a later message can perform the retry.
        if (trayRetryInProgress_ || GetTickCount64() < trayRetryDueAt_) return 0;
        CancelTrayRetry();
        if (trayRetryCount_ >= kMaxTrayRetries) {
          trayRecoveryActive_ = false;
          return 0;
        }
        ++trayRetryCount_;
        TryRestoreTray();
        return 0;
      }
      if (message == taskbar_created_) {
        if (closing_ || trayRecoveryActive_ || trayRetryInProgress_) return 0;
        tray_added_ = false;
        trayRetryCount_ = 0;
        trayRecoveryActive_ = true;
        TryRestoreTray();
        return 0;
      }
      if (message == kTrayMessage) {
        const UINT action = LOWORD(lparam);
        if (action == WM_LBUTTONUP || action == NIN_SELECT || action == NIN_KEYSELECT) Open();
        if (action == WM_CONTEXTMENU) Menu();
        return 0;
      }
    } catch (const std::exception& error) {
      OutputDebugStringA("Operit keep_alive: window message failed: ");
      OutputDebugStringA(error.what());
      OutputDebugStringA("\n");
      const bool tray_failure = !tray_added_ &&
          (message == WM_CLOSE || message == taskbar_created_ ||
           (message == WM_TIMER && wparam == reinterpret_cast<UINT_PTR>(this)));
      if (tray_failure) {
        const bool already_reported = trayFailureReported_;
        ReportTrayFailureOnce(error.what());
        if (message == WM_CLOSE && already_reported && initialized_ && !closing_) Open();
      } else {
        Open();
        if (initialized_ && !closing_) ReportFailure(error.what());
      }
      return 0;
    }
    return std::nullopt;
  }

  /// Validates the common protocol and acknowledges only committed lease mutations.
  void Handle(const flutter::MethodCall<Value>& call, std::unique_ptr<flutter::MethodResult<Value>> result) {
    try {
      const auto* arguments = call.arguments() == nullptr ? nullptr : std::get_if<Map>(call.arguments());
      if (arguments == nullptr) throw std::invalid_argument("Keep-alive requires an argument map");
      const auto& method = call.method_name();
      if (method == "workCapabilities") {
        result->Success(Value(Map{{Value("updatesOwner"), Value("client")}, {Value("surface"), Value("tray")}, {Value("liveUpdates"), Value(false)}}));
        return;
      }
      if (method == "workActionsReady") { result->Success(); return; }
      if (method == "launchWindow") {
        wchar_t executable[32768];
        const DWORD length = GetModuleFileNameW(nullptr, executable, 32768);
        if (!length || length == 32768) throw std::runtime_error("Cannot resolve the desktop executable");
        STARTUPINFOW startup{};
        startup.cb = sizeof(startup);
        PROCESS_INFORMATION process{};
        if (!CreateProcessW(executable, nullptr, nullptr, nullptr, FALSE, 0, nullptr, nullptr, &startup, &process))
          throw std::runtime_error("Cannot start a new desktop window");
        CloseHandle(process.hThread);
        CloseHandle(process.hProcess);
        result->Success();
        return;
      }
      if (method == "showWindow") { Open(); result->Success(); return; }
      if (method == "quit") {
        // Forwarding launchers finish before the tray is initialized.
        result->Success();
        if (initialized_) Exit();
        else PostQuitMessage(0);
        return;
      }
      if (method == "updateMenuLabels") {
        if (!initialized_) throw std::logic_error("Keep-alive is not initialized");
        UpdateMenuLabels(*arguments);
        result->Success();
        return;
      }
      if (method == "setKeepScreenOn") {
        const bool enabled = std::get<bool>(arguments->at(Value("enabled")));
        const EXECUTION_STATE flags = enabled
            ? ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED : ES_CONTINUOUS;
        if (!SetThreadExecutionState(flags)) throw std::runtime_error("Cannot update display idle policy");
        screen_on_ = enabled;
        result->Success();
        return;
      }
      if (method == "publishWork") {
        if (!initialized_) throw std::logic_error("Keep-alive is not initialized");
        PublishWork(*arguments);
        result->Success();
        return;
      }
      if (method == "initialize") {
        Initialize(*arguments);
      } else if (method == "acquire" || method == "release") {
        if (!initialized_) throw std::logic_error("Keep-alive is not initialized");
        const auto id = String(*arguments, "id");
        if (method == "acquire") {
          String(*arguments, "reason");
          if (!leases_.insert(id).second) throw std::invalid_argument("Duplicate keep-alive lease");
        } else {
          if (leases_.erase(id) != 1) throw std::invalid_argument("Unknown keep-alive lease");
        }
      } else {
        result->NotImplemented();
        return;
      }
      result->Success(Value(Report()));
    } catch (const std::exception& error) {
      result->Error("KEEP_ALIVE_ERROR", error.what());
    }
  }

  flutter::PluginRegistrarWindows* registrar_;
  std::unique_ptr<flutter::MethodChannel<Value>> channel_;
  int delegate_ = -1;
  HWND window_ = nullptr;
  UINT taskbar_created_ = 0;
  NOTIFYICONDATAW tray_{};
  bool screen_on_ = false;
  bool tray_added_ = false;
  bool initialized_ = false;
  bool closing_ = false;
  UINT_PTR trayRetryTimerId_ = 0;
  UINT trayRetryCount_ = 0;
  ULONGLONG trayRetryDueAt_ = 0;
  bool trayRecoveryActive_ = false;
  bool trayRetryInProgress_ = false;
  bool trayFailureReported_ = false;
  std::wstring title_, open_, new_window_, exit_keep_core_, exit_;
  std::set<std::string> leases_;
  int64_t work_revision_ = -1;
  std::vector<WorkItem> work_items_;
  TrayMenu* active_menu_ = nullptr;
  std::wstring work_summary_;
};
}  // namespace

/// Gives Flutter ownership of the per-engine host while its Core remains in process.
void OperitKeepAlivePluginRegisterWithRegistrar(FlutterDesktopPluginRegistrarRef registrar) {
  auto* windows = flutter::PluginRegistrarManager::GetInstance()
      ->GetRegistrar<flutter::PluginRegistrarWindows>(registrar);
  windows->AddPlugin(std::make_unique<KeepAlivePlugin>(windows));
}
