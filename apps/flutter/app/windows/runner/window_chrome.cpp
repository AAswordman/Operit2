#include "window_chrome.h"

#include <commctrl.h>
#include <dwmapi.h>
#include <shellapi.h>
#include <windowsx.h>

#include <map>
#include <memory>

#pragma comment(lib, "comctl32.lib")

namespace {

/// Carries the caption channel and zoom state of one subclassed window.
struct ClientZoomState {
  std::shared_ptr<flutter::MethodChannel<flutter::EncodableValue>> channel;
  bool maximized;
};

/// Keeps active zoom observers keyed by the window whose caption they drive.
std::map<HWND, std::unique_ptr<ClientZoomState>> g_client_zoom_states;

constexpr UINT_PTR kClientZoomSubclassId = 2;

/// Sends the window's current zoom state whenever it differs from the last one.
void PublishClientZoom(HWND window, ClientZoomState& state) {
  const bool maximized = IsZoomed(window) != FALSE;
  if (maximized == state.maximized) return;
  state.maximized = maximized;
  state.channel->InvokeMethod(
      "maximizedChanged", std::make_unique<flutter::EncodableValue>(maximized));
}

/// Forwards zoom transitions into the caption while its window is alive.
LRESULT CALLBACK ClientZoomProc(HWND window, UINT message, WPARAM wparam,
                                LPARAM lparam, UINT_PTR id, DWORD_PTR) {
  if (message == WM_NCDESTROY) {
    RemoveWindowSubclass(window, ClientZoomProc, id);
    g_client_zoom_states.erase(window);
  } else if (message == WM_SIZE) {
    const auto entry = g_client_zoom_states.find(window);
    if (entry != g_client_zoom_states.end()) {
      PublishClientZoom(window, *entry->second);
    }
  }
  return DefSubclassProc(window, message, wparam, lparam);
}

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
      case WM_WINDOWPOSCHANGING: {
        auto* position = reinterpret_cast<WINDOWPOS*>(lparam);
        if (!IsZoomed(window) || (position->flags & (SWP_NOMOVE | SWP_NOSIZE))) break;
        // The shell detects fullscreen from the outer frame. Keep the entire
        // maximized window within the destination monitor's work area.
        const RECT bounds{position->x, position->y, position->x + position->cx,
                          position->y + position->cy};
        MONITORINFO monitor{sizeof(monitor)};
        if (!GetMonitorInfo(MonitorFromRect(&bounds, MONITOR_DEFAULTTONEAREST),
                            &monitor)) break;
        RECT work = monitor.rcWork;
        // Keep the shell's reveal strip accessible even when rcWork spans the screen.
        APPBARDATA bar{};
        bar.cbSize = sizeof(bar);
        const auto auto_hides = [&](UINT edge) {
          bar.uEdge = edge;
          bar.rc = monitor.rcMonitor;
          return SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &bar) != 0;
        };
        constexpr LONG strip = 2;
        const RECT& screen = monitor.rcMonitor;
        if (work.left == screen.left && auto_hides(ABE_LEFT)) work.left += strip;
        if (work.top == screen.top && auto_hides(ABE_TOP)) work.top += strip;
        if (work.right == screen.right && auto_hides(ABE_RIGHT)) work.right -= strip;
        if (work.bottom == screen.bottom && auto_hides(ABE_BOTTOM)) work.bottom -= strip;
        position->x = work.left;
        position->y = work.top;
        position->cx = work.right - work.left;
        position->cy = work.bottom - work.top;
        break;
      }
      case WM_NCCALCSIZE:
        return 0;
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

/// Starts sending zoom transitions to the engine that paints this window caption.
void ObserveClientWindowZoom(
    HWND window,
    std::shared_ptr<flutter::MethodChannel<flutter::EncodableValue>> channel) {
  auto state = std::make_unique<ClientZoomState>();
  state->maximized = IsZoomed(window) != FALSE;
  state->channel = std::move(channel);
  auto* const published = state.get();
  g_client_zoom_states[window] = std::move(state);
  SetWindowSubclass(window, ClientZoomProc, kClientZoomSubclassId, 0);
  published->channel->InvokeMethod(
      "maximizedChanged",
      std::make_unique<flutter::EncodableValue>(published->maximized));
}

/// Releases the zoom observer before its engine messenger stops answering.
void StopObservingClientWindowZoom(HWND window) {
  RemoveWindowSubclass(window, ClientZoomProc, kClientZoomSubclassId);
  g_client_zoom_states.erase(window);
}
