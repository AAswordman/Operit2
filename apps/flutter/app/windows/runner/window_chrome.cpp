#include "window_chrome.h"

#include <algorithm>
#include <commctrl.h>
#include <dwmapi.h>
#include <windowsx.h>

#pragma comment(lib, "comctl32.lib")

namespace {

/// Identifies windows whose caption and resize strips belong to Flutter.
bool HasClientFrame(HWND window) {
  const auto style = GetWindowLongPtr(window, GWL_STYLE);
  return (style & (WS_CAPTION | WS_THICKFRAME)) == WS_THICKFRAME;
}

/// Maps a screen point to a restored window's native resize edges at its DPI.
LRESULT ClientFrameHit(HWND window, LPARAM point) {
  RECT bounds;
  if (!HasClientFrame(window) || IsZoomed(window) ||
      !GetWindowRect(window, &bounds)) return HTCLIENT;
  const UINT dpi = GetDpiForWindow(window);
  const int padding = GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
  const int width = GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + padding;
  const int height = GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + padding;
  const int x = GET_X_LPARAM(point);
  const int y = GET_Y_LPARAM(point);
  const bool left = x < bounds.left + width;
  const bool right = x >= bounds.right - width;
  if (y < bounds.top + height) {
    return left ? HTTOPLEFT : right ? HTTOPRIGHT : HTTOP;
  }
  if (y >= bounds.bottom - height) {
    return left ? HTBOTTOMLEFT : right ? HTBOTTOMRIGHT : HTBOTTOM;
  }
  if (left) return HTLEFT;
  if (right) return HTRIGHT;
  return HTCLIENT;
}

/// Keeps system activation bookkeeping while excluding system caption painting.
LRESULT CALLBACK ClientFrameProc(HWND window, UINT message, WPARAM wparam,
                                LPARAM lparam, UINT_PTR id, DWORD_PTR) {
  if (message == WM_NCDESTROY) {
    RemoveWindowSubclass(window, ClientFrameProc, id);
  } else if (HasClientFrame(window)) {
    switch (message) {
      case WM_NCCALCSIZE: {
        auto* bounds = wparam
            ? &reinterpret_cast<NCCALCSIZE_PARAMS*>(lparam)->rgrc[0]
            : reinterpret_cast<RECT*>(lparam);
        if (IsZoomed(window)) {
          // Maximized outer bounds include invisible resize strips. Keep the
          // client within the monitor work area so the taskbar remains usable.
          MONITORINFO monitor{};
          monitor.cbSize = sizeof(monitor);
          if (GetMonitorInfo(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST),
                             &monitor)) {
            bounds->left = std::max(bounds->left, monitor.rcWork.left);
            bounds->top = std::max(bounds->top, monitor.rcWork.top);
            bounds->right = std::min(bounds->right, monitor.rcWork.right);
            bounds->bottom = std::min(bounds->bottom, monitor.rcWork.bottom);
          }
        }
        return 0;
      }
      case WM_NCACTIVATE:
        // Documented -1 updates activation without repainting the nonclient area.
        return DefWindowProc(window, message, wparam, -1);
      case WM_NCPAINT:
        return 0;
      case WM_NCHITTEST:
        if (const auto hit = ClientFrameHit(window, lparam); hit != HTCLIENT) {
          return hit;
        }
        break;
    }
  }
  return DefSubclassProc(window, message, wparam, lparam);
}

/// Routes Flutter-view edge hits to the parent without changing child input.
LRESULT CALLBACK ViewResizeHitTest(HWND view, UINT message, WPARAM wparam,
                                  LPARAM lparam, UINT_PTR id, DWORD_PTR parent) {
  if (message == WM_NCHITTEST &&
      ClientFrameHit(reinterpret_cast<HWND>(parent), lparam) != HTCLIENT) {
    return HTTRANSPARENT;
  }
  if (message == WM_NCDESTROY) RemoveWindowSubclass(view, ViewResizeHitTest, id);
  return DefSubclassProc(view, message, wparam, lparam);
}

}  // namespace

/// Installs one shared frame policy for main and secondary Flutter windows.
bool ConfigureClientWindowFrame(HWND window, HWND view) {
  if (!SetWindowSubclass(window, ClientFrameProc, 1, 0) ||
      !SetWindowSubclass(view, ViewResizeHitTest, 1,
                         reinterpret_cast<DWORD_PTR>(window))) return false;
  // A full-client frame no longer qualifies for DWM's automatic corner
  // heuristic. Request native rounding explicitly; DWM keeps maximized and
  // snapped windows square and restores rounding when the window is restored.
  const DWM_WINDOW_CORNER_PREFERENCE corners = DWMWCP_ROUND;
  DwmSetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE, &corners,
                        sizeof(corners));
  const auto style = GetWindowLongPtr(window, GWL_STYLE);
  if ((style & WS_CAPTION) == 0) return true;
  SetLastError(ERROR_SUCCESS);
  if (SetWindowLongPtr(window, GWL_STYLE, style & ~WS_CAPTION) == 0 &&
      GetLastError() != ERROR_SUCCESS) return false;
  return SetWindowPos(window, nullptr, 0, 0, 0, 0,
                      SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER |
                      SWP_NOACTIVATE | SWP_FRAMECHANGED) != FALSE;
}
