#ifndef RUNNER_WINDOW_CHROME_H_
#define RUNNER_WINDOW_CHROME_H_

#include <windows.h>

/// Gives Flutter ownership of caption pixels throughout activation and resizing.
bool ConfigureClientWindowFrame(HWND window, HWND view);

#endif  // RUNNER_WINDOW_CHROME_H_
