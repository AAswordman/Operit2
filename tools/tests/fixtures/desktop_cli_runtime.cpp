// Test ABI library: verifies a console launcher can run without Flutter installed.
#include <fstream>
#include <iostream>
#include <string>
#ifdef _WIN32
#include <windows.h>
#include <shellapi.h>
#define EXPORT __declspec(dllexport)
#else
#define EXPORT __attribute__((visibility("default")))
#endif

/// Echoes the native process arguments, App root, and redirected input through the CLI ABI.
extern "C" EXPORT int operit_desktop_cli_main(const char* root) {
  std::cout << root << '\n';
#ifdef _WIN32
  int argc = 0;
  wchar_t** argv = CommandLineToArgvW(GetCommandLineW(), &argc);
  for (int index = 1; index < argc; ++index) {
    const int length = WideCharToMultiByte(CP_UTF8, 0, argv[index], -1,
                                          nullptr, 0, nullptr, nullptr);
    std::string value(length, '\0');
    WideCharToMultiByte(CP_UTF8, 0, argv[index], -1, value.data(), length, nullptr, nullptr);
    value.pop_back();
    std::cout << value << '\n';
  }
  LocalFree(argv);
#else
  std::ifstream command_line("/proc/self/cmdline", std::ios::binary);
  std::string value;
  std::getline(command_line, value, '\0');
  while (std::getline(command_line, value, '\0')) std::cout << value << '\n';
#endif
  std::string input;
  std::getline(std::cin, input);
  std::cout << input << '\n';
  std::cerr << "runtime stderr\n";
  return 23;
}
