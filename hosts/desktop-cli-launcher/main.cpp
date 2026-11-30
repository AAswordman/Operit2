// Native console boundary for the Core already shipped in the desktop App.
#include <filesystem>
#include <fstream>
#include <iostream>
#include <stdexcept>
#include <string>
#include <vector>

#ifdef _WIN32
#include <windows.h>
#include <shellapi.h>
#else
#include <dlfcn.h>
#include <unistd.h>
#endif

namespace fs = std::filesystem;
using CliMain = int (*)(const char*);

#ifdef _WIN32
/// Encodes one Windows argument without changing quotes, spaces, or trailing backslashes.
std::wstring QuoteArgument(const std::wstring& value) {
  std::wstring result = L"\"";
  size_t backslashes = 0;
  for (wchar_t character : value) {
    if (character == L'\\') {
      ++backslashes;
      continue;
    }
    result.append(character == L'"' ? backslashes * 2 + 1 : backslashes, L'\\');
    result += character;
    backslashes = 0;
  }
  result.append(backslashes * 2, L'\\');
  return result + L'"';
}
#endif

/// Runs installed aliases through the App launcher so all native hosts see the App directory.
int RunAppLauncher(const fs::path& launcher, int argc, char** argv) {
#ifdef _WIN32
  int count = 0;
  wchar_t** arguments = CommandLineToArgvW(GetCommandLineW(), &count);
  if (arguments == nullptr) throw std::runtime_error("Cannot read desktop CLI arguments");
  std::wstring command = QuoteArgument(launcher.wstring());
  for (int index = 1; index < count; ++index) command += L" " + QuoteArgument(arguments[index]);
  LocalFree(arguments);
  STARTUPINFOW startup{};
  startup.cb = sizeof(startup);
  startup.dwFlags = STARTF_USESTDHANDLES;
  startup.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
  startup.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE);
  startup.hStdError = GetStdHandle(STD_ERROR_HANDLE);
  PROCESS_INFORMATION process{};
  if (!CreateProcessW(launcher.c_str(), command.data(), nullptr, nullptr,
                      TRUE, 0, nullptr, nullptr, &startup, &process)) {
    throw std::runtime_error("Cannot start the bound desktop App launcher");
  }
  WaitForSingleObject(process.hProcess, INFINITE);
  DWORD code = 1;
  GetExitCodeProcess(process.hProcess, &code);
  CloseHandle(process.hThread);
  CloseHandle(process.hProcess);
  return static_cast<int>(code);
#else
  std::string program = launcher.string();
  argv[0] = program.data();
  execv(launcher.c_str(), argv);
  throw std::runtime_error("Cannot execute the bound desktop App launcher");
#endif
}

/// Resolves the actual process executable without depending on PATH or the working directory.
fs::path ExecutablePath() {
#ifdef _WIN32
  std::vector<wchar_t> buffer(32768);
  const DWORD length = GetModuleFileNameW(nullptr, buffer.data(),
                                         static_cast<DWORD>(buffer.size()));
  if (length == 0 || length == buffer.size()) {
    throw std::runtime_error("Cannot resolve desktop CLI executable");
  }
  return fs::path(std::wstring(buffer.data(), length));
#else
  std::vector<char> buffer(4096);
  const ssize_t length = readlink("/proc/self/exe", buffer.data(), buffer.size());
  if (length <= 0 || static_cast<size_t>(length) == buffer.size()) {
    throw std::runtime_error("Cannot resolve desktop CLI executable");
  }
  return fs::path(std::string(buffer.data(), static_cast<size_t>(length)));
#endif
}

/// Loads the exact App library selected by the launcher's required runtime binding.
CliMain LoadCli(const fs::path& root) {
#ifdef _WIN32
  const fs::path library = root / L"operit_flutter_bridge.dll";
  HMODULE handle = LoadLibraryExW(library.c_str(), nullptr,
      LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS);
  if (handle == nullptr) {
    throw std::runtime_error("Cannot load desktop Core library (Windows error " +
                             std::to_string(GetLastError()) + ")");
  }
  const auto entry = reinterpret_cast<CliMain>(
      GetProcAddress(handle, "operit_desktop_cli_main"));
#else
  const fs::path library = root / "lib/liboperit_flutter_bridge.so";
  void* handle = dlopen(library.c_str(), RTLD_NOW | RTLD_LOCAL);
  if (handle == nullptr) {
    throw std::runtime_error(dlerror());
  }
  const auto entry = reinterpret_cast<CliMain>(dlsym(handle, "operit_desktop_cli_main"));
#endif
  if (entry == nullptr) {
    throw std::runtime_error("Desktop Core has no command-line entry point; update the App");
  }
  // Keep the library loaded until process exit: the runtime can own worker threads.
  return entry;
}

/// Enters command-line mode directly, preserving the process arguments, console, and exit status.
int main(int argc, char** argv) {
  try {
    const fs::path executable = ExecutablePath();
    fs::path binding = executable;
    binding.replace_extension(".runtime");
    std::ifstream input(binding, std::ios::binary);
    std::string configured_root;
    if (!std::getline(input, configured_root) || configured_root.empty()) {
      throw std::runtime_error("Desktop CLI runtime binding is missing or empty");
    }
    if (configured_root.back() == '\r') configured_root.pop_back();
    if (configured_root.empty()) {
      throw std::runtime_error("Desktop CLI runtime binding is empty");
    }
    const fs::path root = fs::canonical(executable.parent_path() / fs::u8path(configured_root));
#ifdef _WIN32
    const fs::path app_launcher = root / "operit2-cli.exe";
#else
    const fs::path app_launcher = root / "operit2-cli";
#endif
    if (!fs::equivalent(executable, app_launcher)) {
      return RunAppLauncher(app_launcher, argc, argv);
    }
    const CliMain entry = LoadCli(root);
    return entry(root.u8string().c_str());
  } catch (const std::exception& error) {
    std::cerr << "operit2: " << error.what() << '\n';
    return 1;
  }
}
