// Launches one Operit Windows helper with the current session's SYSTEM token so it can
// attach to the lock screen and UAC secure desktop, forwarding the exact stdio pipes.
#include <windows.h>
#include <wtsapi32.h>

#include <cstdio>
#include <stdexcept>
#include <string>
#include <vector>

/// Throws the failing Windows operation together with its system error code.
static void Require(BOOL succeeded, const char* operation) {
  if (!succeeded) {
    throw std::runtime_error(std::string(operation) + " (Windows error " +
                             std::to_string(GetLastError()) + ")");
  }
}

/// Quotes one argument so CreateProcess parses the target's arguments without changing them.
static std::wstring QuoteArgument(const wchar_t* value) {
  std::wstring result = L"\"";
  size_t backslashes = 0;
  for (const wchar_t* cursor = value; *cursor; ++cursor) {
    if (*cursor == L'\\') {
      ++backslashes;
      continue;
    }
    result.append(*cursor == L'"' ? backslashes * 2 + 1 : backslashes, L'\\');
    result += *cursor;
    backslashes = 0;
  }
  result.append(backslashes * 2, L'\\');
  return result + L"\"";
}

/// Enables a privilege that the elevated token owns but Windows leaves disabled by default.
static void EnablePrivilege(const wchar_t* name) {
  HANDLE token = nullptr;
  Require(::OpenProcessToken(::GetCurrentProcess(),
                             TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &token),
          "Cannot open the launcher token");
  LUID identifier{};
  Require(::LookupPrivilegeValueW(nullptr, name, &identifier),
          "Cannot resolve the system privilege");
  TOKEN_PRIVILEGES privileges{};
  privileges.PrivilegeCount = 1;
  privileges.Privileges[0].Luid = identifier;
  privileges.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
  const BOOL adjusted = ::AdjustTokenPrivileges(token, FALSE, &privileges,
                                                sizeof(privileges), nullptr, nullptr);
  const DWORD error = ::GetLastError();
  ::CloseHandle(token);
  Require(adjusted != 0, "Cannot enable the system privilege");
  if (error == ERROR_NOT_ALL_ASSIGNED) {
    throw std::runtime_error("The elevated launcher token lacks a system privilege");
  }
}

/// Finds the winlogon process that owns the calling session's secure desktop.
static DWORD WinlogonProcessId(DWORD session) {
  PWTS_PROCESS_INFOW processes = nullptr;
  DWORD count = 0;
  Require(::WTSEnumerateProcessesW(WTS_CURRENT_SERVER_HANDLE, 0, 1, &processes, &count),
          "Cannot enumerate Windows session processes");
  DWORD selected = 0;
  for (DWORD index = 0; index < count; ++index) {
    if (processes[index].SessionId == session && processes[index].pProcessName != nullptr &&
        _wcsicmp(processes[index].pProcessName, L"winlogon.exe") == 0) {
      selected = processes[index].ProcessId;
      break;
    }
  }
  ::WTSFreeMemory(processes);
  if (selected == 0) throw std::runtime_error("No winlogon process exists in this session");
  return selected;
}

/// Duplicates one standard handle so the system child inherits the same byte stream.
static HANDLE InheritableStdHandle(DWORD identifier) {
  const HANDLE source = ::GetStdHandle(identifier);
  if (source == nullptr || source == INVALID_HANDLE_VALUE) return nullptr;
  HANDLE duplicate = nullptr;
  if (!::DuplicateHandle(::GetCurrentProcess(), source, ::GetCurrentProcess(),
                         &duplicate, 0, TRUE, DUPLICATE_SAME_ACCESS)) {
    throw std::runtime_error("Cannot inherit a standard handle");
  }
  return duplicate;
}

/// Starts the target helper as SYSTEM and relays its exact exit status.
int main() {
  HANDLE input = nullptr, output = nullptr, error = nullptr;
  try {
    int count = 0;
    wchar_t** arguments = ::CommandLineToArgvW(::GetCommandLineW(), &count);
    if (arguments == nullptr || count < 2) {
      throw std::runtime_error("Usage: privileged-spawn <helper> [arguments]");
    }
    const std::wstring target = arguments[1];
    std::wstring commandLine = QuoteArgument(target.c_str());
    for (int index = 2; index < count; ++index) {
      commandLine += L" " + QuoteArgument(arguments[index]);
    }
    ::LocalFree(arguments);

    EnablePrivilege(L"SeDebugPrivilege");
    EnablePrivilege(L"SeAssignPrimaryTokenPrivilege");
    EnablePrivilege(L"SeIncreaseQuotaPrivilege");

    DWORD session = 0;
    Require(::ProcessIdToSessionId(::GetCurrentProcessId(), &session),
            "Cannot resolve the launcher session");
    const DWORD winlogon = WinlogonProcessId(session);
    HANDLE process = ::OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, winlogon);
    Require(process != nullptr, "Cannot open the session winlogon process");
    HANDLE token = nullptr;
    const BOOL opened = ::OpenProcessToken(
        process, TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY | TOKEN_QUERY, &token);
    ::CloseHandle(process);
    Require(opened, "Cannot open the session winlogon token");
    HANDLE systemToken = nullptr;
    const BOOL duplicated = ::DuplicateTokenEx(systemToken, MAXIMUM_ALLOWED, nullptr,
                                               SecurityImpersonation, TokenPrimary, &systemToken);
    ::CloseHandle(token);
    Require(duplicated, "Cannot duplicate the session system token");

    input = InheritableStdHandle(STD_INPUT_HANDLE);
    output = InheritableStdHandle(STD_OUTPUT_HANDLE);
    error = InheritableStdHandle(STD_ERROR_HANDLE);
    STARTUPINFOW startup{};
    startup.cb = sizeof(startup);
    startup.dwFlags = STARTF_USESTDHANDLES;
    startup.hStdInput = input;
    startup.hStdOutput = output;
    startup.hStdError = error;
    PROCESS_INFORMATION child{};
    const BOOL started = ::CreateProcessAsUserW(
        systemToken, target.c_str(), commandLine.data(), nullptr, nullptr, TRUE,
        CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT, nullptr, nullptr, &startup, &child);
    const DWORD startError = ::GetLastError();
    ::CloseHandle(systemToken);
    if (input) ::CloseHandle(input);
    if (output) ::CloseHandle(output);
    if (error) ::CloseHandle(error);
    if (!started) {
      throw std::runtime_error("Cannot start the system helper (Windows error " +
                               std::to_string(startError) + ")");
    }
    ::WaitForSingleObject(child.hProcess, INFINITE);
    DWORD exitCode = 1;
    ::GetExitCodeProcess(child.hProcess, &exitCode);
    ::CloseHandle(child.hThread);
    ::CloseHandle(child.hProcess);
    return static_cast<int>(exitCode);
  } catch (const std::exception& failure) {
    if (input) ::CloseHandle(input);
    if (output) ::CloseHandle(output);
    if (error) ::CloseHandle(error);
    std::fprintf(stderr, "Operit privileged launcher: %s\n", failure.what());
    return 1;
  }
}
