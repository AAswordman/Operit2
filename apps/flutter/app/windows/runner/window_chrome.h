#ifndef RUNNER_WINDOW_CHROME_H_
#define RUNNER_WINDOW_CHROME_H_

#include <windows.h>

#include <memory>

#include <flutter/encodable_value.h>
#include <flutter/method_channel.h>

/// Gives Flutter ownership of caption pixels throughout activation and resizing.
bool ConfigureClientWindowFrame(HWND window, HWND view);

/// Reports Windows zoom changes so the Flutter caption shows the matching action.
void ObserveClientWindowZoom(
    HWND window,
    std::shared_ptr<flutter::MethodChannel<flutter::EncodableValue>> channel);

/// Stops reporting zoom changes once the owning Flutter engine shuts down.
void StopObservingClientWindowZoom(HWND window);

#endif  // RUNNER_WINDOW_CHROME_H_
