#include <flutter/dart_project.h>
#include <flutter/flutter_view_controller.h>
#include <flutter_windows.h>
#include <knownfolders.h>
#include <propkey.h>
#include <propvarutil.h>
#include <shlobj_core.h>
#include <shobjidl_core.h>
#include <windows.h>
#include <wrl/client.h>

#include <array>
#include <algorithm>
#include <cstdio>
#include <fstream>
#include <exception>
#include <filesystem>
#include <optional>
#include <stdexcept>
#include <string>
#include <vector>

#include "crash_channel.h"
#include "administrator_restart.h"
#include "native_crash_report.h"
#include "engine_channel_lifetime.h"
#include "flutter_window.h"
#include "keyboard_message_normalizer.h"
#include "operit_app_identity.h"
#include "operit_runtime_channel.h"
#include "system_audio_input_channel.h"
#include "utils.h"

namespace {

constexpr wchar_t kOperitToastAppUserModelId[] = OPERIT_WIDEN(OPERIT_APP_USER_MODEL_ID);
constexpr wchar_t kOperitAppName[] = OPERIT_WIDEN(OPERIT_APP_NAME);

/// Throws a descriptive startup error when one Windows toast setup call fails.
void RequireWindowsToastSuccess(HRESULT result, const char* operation) {
  if (FAILED(result)) {
    throw std::runtime_error(operation);
  }
}

/// Throws a descriptive startup error when one Windows registry call fails.
void RequireWindowsRegistrySuccess(LSTATUS result, const char* operation) {
  if (result != ERROR_SUCCESS) {
    throw std::runtime_error(operation);
  }
}

/// Registers the current executable as the desktop toast activator for Operit.
void ConfigureOperitWindowsToastIdentity() {
  RequireWindowsToastSuccess(
      ::SetCurrentProcessExplicitAppUserModelID(kOperitToastAppUserModelId),
      "Failed to assign the Operit Windows notification identity.");

  std::array<wchar_t, 32768> executable_path{};
  const DWORD path_length = ::GetModuleFileNameW(
      nullptr, executable_path.data(), static_cast<DWORD>(executable_path.size()));
  if (path_length == 0 || path_length == executable_path.size()) {
    throw std::runtime_error("Failed to resolve the Operit executable path.");
  }

  PWSTR start_menu_path = nullptr;
  RequireWindowsToastSuccess(
      ::SHGetKnownFolderPath(FOLDERID_StartMenu, KF_FLAG_CREATE, nullptr,
                             &start_menu_path),
      "Failed to resolve the Windows Start Menu path.");
  const std::filesystem::path shortcut_directory =
      std::filesystem::path(start_menu_path) / L"Programs" / kOperitAppName;
  const std::filesystem::path shortcut_path =
      shortcut_directory / (std::wstring(kOperitAppName) + L".lnk");
  ::CoTaskMemFree(start_menu_path);
  std::error_code directory_error;
  std::filesystem::create_directories(shortcut_directory, directory_error);
  if (directory_error) {
    throw std::runtime_error("Failed to create the Windows Start Menu shortcut directory.");
  }

  Microsoft::WRL::ComPtr<IShellLinkW> shell_link;
  RequireWindowsToastSuccess(
      ::CoCreateInstance(CLSID_ShellLink, nullptr, CLSCTX_INPROC_SERVER,
                         IID_PPV_ARGS(&shell_link)),
      "Failed to create the Windows Start Menu shortcut.");
  RequireWindowsToastSuccess(
      shell_link->SetPath(executable_path.data()),
      "Failed to set the Operit shortcut executable path.");

  Microsoft::WRL::ComPtr<IPropertyStore> property_store;
  RequireWindowsToastSuccess(
      shell_link.As(&property_store),
      "Failed to access the Operit shortcut property store.");
  PROPVARIANT app_user_model_id;
  ::PropVariantInit(&app_user_model_id);
  RequireWindowsToastSuccess(
      ::InitPropVariantFromString(kOperitToastAppUserModelId, &app_user_model_id),
      "Failed to create the Operit notification identity property.");
  RequireWindowsToastSuccess(
      property_store->SetValue(PKEY_AppUserModel_ID, app_user_model_id),
      "Failed to set the Operit notification identity on its shortcut.");
  ::PropVariantClear(&app_user_model_id);
  RequireWindowsToastSuccess(
      property_store->Commit(),
      "Failed to commit the Operit shortcut notification identity.");

  Microsoft::WRL::ComPtr<IPersistFile> persist_file;
  RequireWindowsToastSuccess(
      shell_link.As(&persist_file),
      "Failed to persist the Operit Start Menu shortcut.");
  RequireWindowsToastSuccess(
      persist_file->Save(shortcut_path.c_str(), TRUE),
      "Failed to save the Operit Start Menu shortcut.");

  RequireWindowsToastSuccess(
      shell_link->SetArguments(L"--data-rescue"),
      "Failed to set the Operit data rescue shortcut arguments.");
  const std::filesystem::path rescue_shortcut_path =
      shortcut_directory / (std::wstring(kOperitAppName) + L" Data Rescue.lnk");
  RequireWindowsToastSuccess(
      persist_file->Save(rescue_shortcut_path.c_str(), TRUE),
      "Failed to save the Operit data rescue shortcut.");
}

/// Registers this executable as the handler for Operit notification protocol URLs.
void ConfigureOperitNotificationProtocol() {
  std::array<wchar_t, 32768> executable_path{};
  const DWORD path_length = ::GetModuleFileNameW(
      nullptr, executable_path.data(), static_cast<DWORD>(executable_path.size()));
  if (path_length == 0 || path_length == executable_path.size()) {
    throw std::runtime_error("Failed to resolve the Operit executable path.");
  }

  HKEY protocol_key = nullptr;
  RequireWindowsRegistrySuccess(
      ::RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\Classes\\" OPERIT_WIDEN(OPERIT_URI_SCHEME), 0,
                        nullptr, 0, KEY_SET_VALUE, nullptr, &protocol_key,
                        nullptr),
      "Failed to create the Operit notification protocol registry key.");
  const std::wstring protocol_description = L"URL:" OPERIT_WIDEN(OPERIT_APP_NAME) L" Protocol";
  RequireWindowsRegistrySuccess(
      ::RegSetValueExW(protocol_key, nullptr, 0, REG_SZ,
                       reinterpret_cast<const BYTE*>(protocol_description.c_str()),
                       static_cast<DWORD>((protocol_description.size() + 1) * sizeof(wchar_t))),
      "Failed to set the Operit notification protocol description.");
  RequireWindowsRegistrySuccess(
      ::RegSetValueExW(protocol_key, L"URL Protocol", 0, REG_SZ,
                       reinterpret_cast<const BYTE*>(L""), sizeof(wchar_t)),
      "Failed to mark the Operit notification protocol as a URL handler.");
  ::RegCloseKey(protocol_key);

  HKEY command_key = nullptr;
  RequireWindowsRegistrySuccess(
      ::RegCreateKeyExW(HKEY_CURRENT_USER,
                        L"Software\\Classes\\" OPERIT_WIDEN(OPERIT_URI_SCHEME) L"\\shell\\open\\command", 0,
                        nullptr, 0, KEY_SET_VALUE, nullptr, &command_key,
                        nullptr),
      "Failed to create the Operit notification protocol command registry key.");
  const std::wstring command = std::wstring(L"\"") + executable_path.data() +
                               L"\" \"%1\"";
  RequireWindowsRegistrySuccess(
      ::RegSetValueExW(command_key, nullptr, 0, REG_SZ,
                       reinterpret_cast<const BYTE*>(command.c_str()),
                       static_cast<DWORD>((command.size() + 1) * sizeof(wchar_t))),
      "Failed to set the Operit notification protocol command.");
  ::RegCloseKey(command_key);
}

constexpr char kMossChromeOrigin[] =
    "chrome-extension://ajelpdgfflpbdelhcaijbdbilmiffkmi/";

/// Registers the current desktop executable with Chrome for this Windows user.
bool RegisterMossChromeNativeHost() {
  PWSTR roaming = nullptr;
  if (FAILED(::SHGetKnownFolderPath(FOLDERID_RoamingAppData, 0, nullptr, &roaming))) {
    return false;
  }
  const std::filesystem::path directory =
      std::filesystem::path(roaming) / OPERIT_WIDEN(OPERIT_APP_NAME) / L"chrome";
  ::CoTaskMemFree(roaming);
  std::array<wchar_t, 32768> executable{};
  const DWORD length = ::GetModuleFileNameW(nullptr, executable.data(),
                                           static_cast<DWORD>(executable.size()));
  if (length == 0 || length == executable.size()) return false;
  const auto executable_path = std::filesystem::path(executable.data()).u8string();
  const auto manifest = directory / L"app.operit.moss.json";
  std::error_code error;
  std::filesystem::create_directories(directory, error);
  if (error) return false;
  std::ofstream output(manifest, std::ios::binary | std::ios::trunc);
  output << R"({"name":"app.operit.moss","description":"Operit MOSS","type":"stdio","path":")";
  for (const auto byte : executable_path) {
    const char ch = static_cast<char>(byte);
    if (ch == '\\' || ch == '"') output.put('\\');
    output.put(ch);
  }
  output << R"(","allowed_origins":[")" << kMossChromeOrigin << R"("]})";
  output.close();
  if (!output) return false;
  const auto& path = manifest.native();
  return ::RegSetKeyValueW(HKEY_CURRENT_USER,
      L"Software\\Google\\Chrome\\NativeMessagingHosts\\app.operit.moss",
      nullptr, REG_SZ, path.c_str(),
      static_cast<DWORD>((path.size() + 1) * sizeof(wchar_t))) == ERROR_SUCCESS;
}

/// Handles Chrome's stdio invocation before console setup or Flutter startup.
int RunMossChromeNativeHost() {
  HMODULE library = ::LoadLibraryExW(L"operit_flutter_bridge.dll", nullptr,
      LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS);
  if (!library) return EXIT_FAILURE;
  const auto run = reinterpret_cast<int (*)()>(
      ::GetProcAddress(library, "operit_moss_chrome_native_main"));
  return run ? run() : EXIT_FAILURE;
}

/// Extracts the notification protocol URI from a Flutter desktop command line.
std::optional<std::string> NotificationActivationArgument(
    const std::vector<std::string>& command_line_arguments) {
  constexpr char kNotificationPrefix[] = OPERIT_URI_SCHEME "://notification/";
  for (const std::string& argument : command_line_arguments) {
    if (argument.compare(0, sizeof(kNotificationPrefix) - 1,
                         kNotificationPrefix) == 0) {
      return argument;
    }
  }
  return std::nullopt;
}

/// Converts one UTF-8 command line argument back to wide characters.
std::wstring WideFromUtf8(const std::string& text) {
  if (text.empty()) {
    return std::wstring();
  }
  const int size = ::MultiByteToWideChar(CP_UTF8, 0, text.c_str(),
                                         static_cast<int>(text.size()),
                                         nullptr, 0);
  std::wstring wide(static_cast<size_t>(size), L'\0');
  ::MultiByteToWideChar(CP_UTF8, 0, text.c_str(), static_cast<int>(text.size()),
                        wide.data(), size);
  return wide;
}

/// Quotes one argument using the standard Windows command line rules.
std::wstring QuoteWindowsArgument(const std::wstring& argument) {
  if (argument.empty()) {
    return L"\"\"";
  }
  if (argument.find_first_of(L" \t\"") == std::wstring::npos) {
    return argument;
  }
  std::wstring quoted = L"\"";
  size_t backslashes = 0;
  for (const wchar_t character : argument) {
    if (character == L'\\') {
      ++backslashes;
      continue;
    }
    if (character == L'"') {
      quoted.append(backslashes * 2 + 1, L'\\');
      quoted += L'"';
    } else {
      quoted.append(backslashes, L'\\');
      quoted += character;
    }
    backslashes = 0;
  }
  quoted.append(backslashes * 2, L'\\');
  quoted += L'"';
  return quoted;
}

/// Runs the sibling operit2-cli executable for headless subcommands (gateway,
/// tui, cli, daemon, rescue) so one app installation serves the window, the
/// TUI, and the gateway. Returns true and fills |exit_code| when forwarded.
bool ForwardHeadlessSubcommandToOperitCli(
    const std::vector<std::string>& command_line_arguments, int* exit_code) {
  if (command_line_arguments.empty()) {
    return false;
  }
  bool headless = false;
  for (const char* subcommand : {"gateway", "tui", "cli", "daemon", "rescue", "install", "uninstall"}) {
    if (command_line_arguments.front() == subcommand) {
      headless = true;
      break;
    }
  }
  if (!headless) {
    return false;
  }
  std::array<wchar_t, 32768> executable_path{};
  const DWORD path_length = ::GetModuleFileNameW(
      nullptr, executable_path.data(),
      static_cast<DWORD>(executable_path.size()));
  if (path_length == 0 || path_length == executable_path.size()) {
    std::fprintf(stderr, "Cannot resolve the desktop CLI launcher path\n");
    *exit_code = 1;
    return true;
  }
  const std::filesystem::path cli_path =
      std::filesystem::path(executable_path.data()).parent_path() /
      L"operit2-cli.exe";
  std::wstring command_line = L"\"" + cli_path.wstring() + L"\"";
  for (size_t index = 0; index < command_line_arguments.size(); ++index) {
    command_line +=
        L" " + QuoteWindowsArgument(WideFromUtf8(command_line_arguments[index]));
  }
  STARTUPINFOW startup_info{};
  startup_info.cb = sizeof(startup_info);
  startup_info.dwFlags = STARTF_USESTDHANDLES;
  startup_info.hStdInput = ::GetStdHandle(STD_INPUT_HANDLE);
  startup_info.hStdOutput = ::GetStdHandle(STD_OUTPUT_HANDLE);
  startup_info.hStdError = ::GetStdHandle(STD_ERROR_HANDLE);
  PROCESS_INFORMATION process_information{};
  if (!::CreateProcessW(cli_path.c_str(), command_line.data(), nullptr, nullptr,
                        TRUE, 0, nullptr, nullptr, &startup_info,
                        &process_information)) {
    std::fprintf(stderr, "operit2-cli.exe not found next to the Operit app\n");
    *exit_code = 127;
    return true;
  }
  ::WaitForSingleObject(process_information.hProcess, INFINITE);
  DWORD child_exit_code = 0;
  ::GetExitCodeProcess(process_information.hProcess, &child_exit_code);
  ::CloseHandle(process_information.hThread);
  ::CloseHandle(process_information.hProcess);
  *exit_code = static_cast<int>(child_exit_code);
  return true;
}

/// Centers the main window in the primary monitor's work area before showing it.
RECT InitialWindowBounds(bool main_window) {
  const HMONITOR monitor = ::MonitorFromPoint({0, 0}, MONITOR_DEFAULTTOPRIMARY);
  const double scale = FlutterDesktopGetDpiForMonitor(monitor) / 96.0;
  LONG width = static_cast<LONG>(1280 * scale);
  LONG height = static_cast<LONG>(720 * scale);
  if (!main_window) {
    const LONG offset = static_cast<LONG>(10 * scale);
    return {offset, offset, offset + width, offset + height};
  }

  MONITORINFO info{sizeof(info)};
  if (!::GetMonitorInfo(monitor, &info)) {
    throw std::runtime_error("Cannot read the desktop work area.");
  }
  const RECT& work = info.rcWork;
  const LONG work_width = work.right - work.left;
  const LONG work_height = work.bottom - work.top;
  // Retain the desktop layout on smaller displays while leaving room to resize.
  width = std::clamp(width, work_width * 90 / 100, work_width * 96 / 100);
  height = std::clamp(height, work_height * 90 / 100, work_height * 96 / 100);
  const LONG left = work.left + (work_width - width) / 2;
  const LONG top = work.top + (work_height - height) / 2;
  return {left, top, left + width, top + height};
}

/// Transfers one notification protocol URI to the existing main Operit window.
bool ForwardNotificationActivationToExistingWindow(const std::string& uri) {
  HWND window = ::FindWindowW(L"FLUTTER_RUNNER_WIN32_WINDOW", kOperitAppName);
  if (window == nullptr) {
    return false;
  }
  COPYDATASTRUCT copy_data{};
  copy_data.dwData = kOperitNotificationActivationCopyData;
  copy_data.cbData = static_cast<DWORD>(uri.size() + 1);
  copy_data.lpData = const_cast<char*>(uri.c_str());
  DWORD_PTR response = FALSE;
  const LRESULT delivered = ::SendMessageTimeoutW(
      window, WM_COPYDATA, 0, reinterpret_cast<LPARAM>(&copy_data),
      SMTO_ABORTIFHUNG, 5000, &response);
  if (delivered == 0 || response == FALSE) {
    return false;
  }
  ::ShowWindow(window, SW_RESTORE);
  ::SetForegroundWindow(window);
  return true;
}

}  // namespace

/// Presents the native crash dialog for unhandled Windows exceptions.
LONG WINAPI OperitUnhandledExceptionFilter(EXCEPTION_POINTERS* exception) {
  return ReportOperitWindowsNativeCrash(exception);
}

/// Runs the Windows Flutter application message loop.
int APIENTRY wWinMain(_In_ HINSTANCE instance, _In_opt_ HINSTANCE prev,
                      _In_ wchar_t *command_line, _In_ int show_command) {
  ::SetUnhandledExceptionFilter(OperitUnhandledExceptionFilter);
  try {
    if (!::SetEnvironmentVariableW(L"OPERIT_PLUGIN_SDK_INSTANCE", OPERIT_WIDEN(OPERIT_PLUGIN_SDK_INSTANCE)) ||
        !::SetEnvironmentVariableW(L"OPERIT_DEBUG_VARIANT", OPERIT_WIDEN(OPERIT_DEBUG_ENV_VALUE))) {
      throw std::runtime_error("Cannot set the Operit Host identity");
    }
    std::vector<std::string> command_line_arguments =
        GetCommandLineArguments();
    if (!command_line_arguments.empty() && command_line_arguments.front() == kMossChromeOrigin) {
      return RunMossChromeNativeHost();
    }
    // Attach to console when present (e.g., 'flutter run') or create a
    // new console when running with a debugger.
    if (!::AttachConsole(ATTACH_PARENT_PROCESS) && ::IsDebuggerPresent()) {
      CreateAndAttachConsole();
    }

    int cli_exit_code = 0;
    if (ForwardHeadlessSubcommandToOperitCli(command_line_arguments,
                                             &cli_exit_code)) {
      return cli_exit_code;
    }
    if (!CompleteOperitAdministratorRestart(&command_line_arguments)) {
      return EXIT_FAILURE;
    }
    // Initialize COM after an elevated replacement has waited for its old owner.
    ::CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    const bool data_rescue = std::find(command_line_arguments.begin(),
        command_line_arguments.end(), "--data-rescue") != command_line_arguments.end();
    if (!data_rescue) {
      ConfigureOperitWindowsToastIdentity();
      ConfigureOperitNotificationProtocol();
    }
    // SDK activations share the primary process even while its Core is initializing.
    const bool sdk_activation = !data_rescue && std::find(command_line_arguments.begin(),
        command_line_arguments.end(), OPERIT_URI_SCHEME "://plugin-sdk") != command_line_arguments.end();
    const bool child_window = !command_line_arguments.empty() &&
        command_line_arguments.front() == "multi_window";
    HANDLE sdk_owner = nullptr;
    if (!data_rescue && !child_window) {
      sdk_owner = ::CreateMutexW(nullptr, FALSE, L"Local\\" OPERIT_WIDEN(OPERIT_APP_NAME) L".PluginSdkOwner");
      if (sdk_owner == nullptr) {
        throw std::runtime_error("Cannot create Operit Plugin SDK process identity");
      }
      const bool existing_owner = ::GetLastError() == ERROR_ALREADY_EXISTS;
      if (existing_owner) {
        // A duplicate must not keep the old identity alive during a restart.
        ::CloseHandle(sdk_owner);
        sdk_owner = nullptr;
        if (sdk_activation) {
          ::CoUninitialize();
          return EXIT_SUCCESS;
        }
        // A duplicate launch must not start a second Core with the same identity:
        // a paired phone accepts one authenticated channel per peer, so two Cores
        // evict each other in a sync retry loop. Hand off to the running instance,
        // waiting briefly for its window while it finishes starting up.
        const std::optional<std::string> pending_notification =
            NotificationActivationArgument(command_line_arguments);
        for (int attempt = 0; attempt < 100; ++attempt) {
          if (pending_notification.has_value()) {
            if (ForwardNotificationActivationToExistingWindow(*pending_notification)) {
              break;
            }
          } else {
            HWND window = ::FindWindowW(L"FLUTTER_RUNNER_WIN32_WINDOW", kOperitAppName);
            if (window != nullptr) {
              ::ShowWindow(window, ::IsIconic(window) ? SW_RESTORE : SW_SHOW);
              ::SetForegroundWindow(window);
              break;
            }
          }
          ::Sleep(100);
        }
        ::CoUninitialize();
        return EXIT_SUCCESS;
      }
      if (!RegisterMossChromeNativeHost()) {
        ::OutputDebugStringW(L"Could not register the Operit MOSS Chrome native host.\n");
      }
    }
    const std::optional<std::string> notification_activation =
        NotificationActivationArgument(command_line_arguments);
    if (!data_rescue && notification_activation.has_value() &&
        ForwardNotificationActivationToExistingWindow(*notification_activation)) {
      ::CoUninitialize();
      return EXIT_SUCCESS;
    }

    flutter::DartProject project(L"data");

    project.set_dart_entrypoint_arguments(std::move(command_line_arguments));

    FlutterWindow window(project, data_rescue);
    const RECT bounds = InitialWindowBounds(!data_rescue && !child_window);
    if (!window.Create(kOperitAppName, bounds)) {
      return EXIT_FAILURE;
    }
    window.SetQuitOnClose(true);

    ::MSG msg;
    while (::GetMessage(&msg, nullptr, 0, 0)) {
      // TranslateMessage must see the same scan code as Flutter so generated
      // WM_CHAR events preserve the injected key's physical identity too.
      msg.lParam = NormalizeOperitKeyboardMessage(msg.message, msg.wParam,
                                                 msg.lParam);
      ::TranslateMessage(&msg);
      ::DispatchMessage(&msg);
    }

    // Destroy all Flutter windows while their host services and COM are alive.
    window.Destroy();
    ::CoUninitialize();
    return EXIT_SUCCESS;
  } catch (const std::exception& error) {
    ShowOperitWindowsCrashScreen(error.what());
    ShutdownOperitRuntimeChannel();
    ShutdownAllOperitEngineChannels();
    ShutdownSystemAudioInputChannel();
    ShutdownOperitCrashChannel();
    ::CoUninitialize();
    return EXIT_FAILURE;
  } catch (...) {
    ShowOperitWindowsCrashScreen("Unhandled C++ exception outside Flutter.");
    ShutdownOperitRuntimeChannel();
    ShutdownAllOperitEngineChannels();
    ShutdownSystemAudioInputChannel();
    ShutdownOperitCrashChannel();
    ::CoUninitialize();
    return EXIT_FAILURE;
  }
}
