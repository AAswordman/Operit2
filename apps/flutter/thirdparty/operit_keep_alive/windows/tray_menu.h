#pragma once

#include <windows.h>
#include <deque>
#include <stdexcept>
#include <string>

/// Owns native menus and stable row data throughout TrackPopupMenu.
class TrayMenu {
 public:
  /// Use the tray monitor's scale for both labels and icons.
  explicit TrayMenu(int dpi) : dpi_(dpi) {
    if (!root_) throw std::runtime_error("Unable to create tray menu");
    DWORD light = 0, bytes = sizeof(light);
    RegGetValueW(HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
                 L"AppsUseLightTheme", RRF_RT_REG_DWORD, nullptr, &light, &bytes);
    dark_ = !light;
    surface_ = CreateSolidBrush(dark_ ? RGB(34, 35, 38) : RGB(232, 234, 238));
    Style(root_);
    text_ = Font(L"Microsoft YaHei UI", 13);
    icons_ = Font(L"Segoe MDL2 Assets", 15);
  }

  /// Release all attached submenus and GDI objects.
  ~TrayMenu() {
    DestroyMenu(root_);
    DeleteObject(surface_);
    DeleteObject(text_);
    DeleteObject(icons_);
  }
  TrayMenu(const TrayMenu&) = delete;
  TrayMenu& operator=(const TrayMenu&) = delete;

  /// Return the main popup.
  HMENU root() const { return root_; }

  /// Append a single-line command or a disabled caption.
  void Add(HMENU menu, UINT_PTR id, std::wstring label, wchar_t icon, bool popup = false) {
    for (auto& ch : label) if (ch < L' ') ch = L' ';
    rows_.push_back({std::move(label), icon, menu != root_, GetMenuItemCount(menu) == 0, true});
    for (auto it = rows_.rbegin() + 1; it != rows_.rend() && !rows_.back().first; ++it) {
      if (it->owner == menu) { it->last = false; break; }
    }
    rows_.back().owner = menu;
    const UINT flags = MF_OWNERDRAW | (popup ? MF_POPUP : 0) | (id ? 0 : MF_DISABLED);
    if (!AppendMenuW(menu, flags, id, reinterpret_cast<LPCWSTR>(&rows_.back())))
      throw std::runtime_error("Unable to add tray command");
  }

  /// Attach a child whose lifetime belongs to the parent.
  HMENU Submenu(HMENU parent, const std::wstring& label, wchar_t icon) {
    HMENU child = CreatePopupMenu();
    if (!child) throw std::runtime_error("Unable to create work menu");
    try {
      Style(child);
      Add(parent, reinterpret_cast<UINT_PTR>(child), label, icon, true);
    } catch (...) {
      DestroyMenu(child);
      throw;
    }
    return child;
  }

  /// Handle only rows owned by this popup.
  bool Handle(UINT message, WPARAM kind, LPARAM param) {
    if (message == WM_ENTERIDLE && kind == MSGF_MENU && param) {
      HWND popup = reinterpret_cast<HWND>(param);
      RECT bounds{};
      if (popup != shaped_ && GetWindowRect(popup, &bounds)) {
        shaped_ = popup;
        const int inset = Px(2);
        HRGN clip = CreateRoundRectRgn(inset, inset, bounds.right - bounds.left - inset + 1,
            bounds.bottom - bounds.top - inset + 1, Px(20), Px(20));
        if (!SetWindowRgn(popup, clip, TRUE)) DeleteObject(clip);
      }
      return false;
    }
    if (message != WM_MEASUREITEM && message != WM_DRAWITEM) return false;
    auto* measure = reinterpret_cast<MEASUREITEMSTRUCT*>(param);
    auto* draw = reinterpret_cast<DRAWITEMSTRUCT*>(param);
    const bool sizing = message == WM_MEASUREITEM;
    if ((sizing ? measure->CtlType : draw->CtlType) != ODT_MENU) return false;
    const auto data = sizing ? measure->itemData : draw->itemData;
    for (const auto& row : rows_) {
      if (reinterpret_cast<ULONG_PTR>(&row) != data) continue;
      if (sizing) {
        measure->itemWidth = Px(row.wide ? 210 : 154);
        measure->itemHeight = Px((row.icon ? 32 : 8) + (row.first ? 5 : 0) + (row.last ? 5 : 0));
      } else {
        Paint(*draw, row);
      }
      return true;
    }
    return false;
  }

 private:
  struct Row { std::wstring label; wchar_t icon; bool wide, first, last; HMENU owner = nullptr; };
  bool dark_;
  HWND shaped_ = nullptr;
  HBRUSH surface_;
  int dpi_;

  /// Match the sidebar popup surface across native submenus.
  void Style(HMENU menu) const {
    MENUINFO info{};
    info.cbSize = sizeof(info);
    info.fMask = MIM_BACKGROUND | MIM_STYLE;
    info.dwStyle = MNS_NOCHECK;
    info.hbrBack = surface_;
    SetMenuInfo(menu, &info);
  }
  HMENU root_ = CreatePopupMenu();
  HFONT text_, icons_;
  std::deque<Row> rows_;

  /// Convert layout units to device pixels.
  int Px(int value) const { return MulDiv(value, dpi_, 96); }

  /// Create a font at the popup scale.
  HFONT Font(LPCWSTR face, int size) const {
    return CreateFontW(-Px(size), 0, 0, 0, FW_NORMAL, FALSE, FALSE, FALSE,
        DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
        CLEARTYPE_QUALITY, DEFAULT_PITCH, face);
  }

  /// Keep text within the row and reserve space for native submenu arrows.
  void Paint(const DRAWITEMSTRUCT& item, const Row& row) const {
    HDC dc = item.hDC;
    const int saved = SaveDC(dc);
    RECT box = item.rcItem;
    const bool disabled = (item.itemState & ODS_DISABLED) != 0;
    const bool selected = !disabled && (item.itemState & ODS_SELECTED);
    FillRect(dc, &box, surface_);
    SelectObject(dc, GetStockObject(NULL_PEN));
    SelectObject(dc, GetStockObject(DC_BRUSH));
    if (!row.icon) {
      box.top += Px(4);
      box.bottom = box.top + 1;
      InflateRect(&box, -Px(10), 0);
      SetDCBrushColor(dc, dark_ ? RGB(62, 63, 67) : RGB(206, 208, 214));
      FillRect(dc, &box, static_cast<HBRUSH>(GetStockObject(DC_BRUSH)));
      RestoreDC(dc, saved);
      return;
    }
    if (row.first) box.top += Px(5);
    if (row.last) box.bottom -= Px(5);
    RECT label = box;
    if (selected) {
      InflateRect(&box, -Px(4), -Px(1));
      SetDCBrushColor(dc, dark_ ? RGB(54, 55, 59) : RGB(215, 218, 223));
      RoundRect(dc, box.left, box.top, box.right, box.bottom, Px(12), Px(12));
    }
    SetBkMode(dc, TRANSPARENT);
    const bool danger = row.icon == 0xE7E8 || row.icon == 0xE71A;
    const auto muted = dark_ ? RGB(142, 143, 148) : RGB(111, 113, 120);
    const auto color = disabled ? muted : danger ? (dark_ ? RGB(240, 165, 158) : RGB(170, 36, 31))
                                                 : (dark_ ? RGB(220, 220, 220) : RGB(43, 44, 47));
    SetTextColor(dc, danger ? color : muted);
    SelectObject(dc, icons_);
    RECT icon = label;
    icon.left += Px(8);
    icon.right = icon.left + Px(24);
    constexpr UINT style = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX;
    DrawTextW(dc, &row.icon, 1, &icon, style | DT_CENTER);
    SetTextColor(dc, color);
    SelectObject(dc, text_);

    label.left += Px(39);
    label.right -= Px(18);
    DrawTextW(dc, row.label.c_str(), -1, &label, style | DT_END_ELLIPSIS);
    RestoreDC(dc, saved);
  }
};
