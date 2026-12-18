$ErrorActionPreference = 'Stop'
[Console]::InputEncoding = [Text.UTF8Encoding]::new($false)
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
$assemblies = @('System.Windows.Forms', 'System.Drawing', 'System.Web.Extensions',
    [System.Windows.Automation.AutomationElement].Assembly.Location,
    [System.Windows.Automation.AutomationProperty].Assembly.Location,
    [System.Windows.Rect].Assembly.Location)
Add-Type -ReferencedAssemblies $assemblies @'
using System.Windows.Automation;
using System;
using System.Runtime.InteropServices;
using System.Text;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Windows.Forms;
/// Reads the raw UIA subtree once per request, including controls without native child windows.
public static class OperitUiTree {
    private static readonly System.Web.Script.Serialization.JavaScriptSerializer json =
        new System.Web.Script.Serialization.JavaScriptSerializer { MaxJsonLength = 32 * 1024 * 1024, RecursionLimit = Int32.MaxValue };
    private static readonly CacheRequest snapshot = CreateRequest();

    /// Reuses only the property specification. UI elements belong to a single observation.
    private static CacheRequest CreateRequest() {
        var request = new CacheRequest { TreeScope = TreeScope.Subtree, TreeFilter = Automation.RawViewCondition };
        foreach (var property in new[] {
            AutomationElement.BoundingRectangleProperty, AutomationElement.IsPasswordProperty,
            AutomationElement.NameProperty, AutomationElement.ClassNameProperty,
            AutomationElement.HelpTextProperty, AutomationElement.AutomationIdProperty,
            AutomationElement.ControlTypeProperty, AutomationElement.IsEnabledProperty,
            AutomationElement.HasKeyboardFocusProperty, AutomationElement.IsKeyboardFocusableProperty,
            AutomationElement.IsOffscreenProperty, AutomationElement.RuntimeIdProperty,
            AutomationElement.IsInvokePatternAvailableProperty, AutomationElement.IsSelectionItemPatternAvailableProperty,
            AutomationElement.IsTogglePatternAvailableProperty, AutomationElement.IsExpandCollapsePatternAvailableProperty,
            AutomationElement.IsValuePatternAvailableProperty, AutomationElement.IsTextPatternAvailableProperty
        }) request.Add(property);
        return request;
    }

    /// Reads cached pattern availability without making a separate provider call per control.
    private static bool Has(AutomationElement element, AutomationProperty property) {
        return true.Equals(element.GetCachedPropertyValue(property));
    }

    /// Reads editable and document text only when exposed by a non-password field.
    private static string ReadText(AutomationElement element) {
        var info = element.Cached;
        if (info.IsPassword) return null;
        var text = info.Name;
        object pattern;
        if (Has(element, AutomationElement.IsValuePatternAvailableProperty) && element.TryGetCurrentPattern(ValuePattern.Pattern, out pattern)) {
            var value = ((ValuePattern)pattern).Current.Value;
            if (!String.IsNullOrEmpty(value) && value != text) text = String.IsNullOrEmpty(text) ? value : text + "\n" + value;
        }
        if (Has(element, AutomationElement.IsTextPatternAvailableProperty) && element.TryGetCurrentPattern(TextPattern.Pattern, out pattern)) {
            var value = ((TextPattern)pattern).DocumentRange.GetText(-1);
            if (!String.IsNullOrEmpty(value) && value != text) text = String.IsNullOrEmpty(text) ? value : text + "\n" + value;
        }
        return text;
    }

    /// Builds the existing plugin wire shape without a PowerShell pipeline per node.
    private static object Node(AutomationElement element, int ox, int oy) {
        var info = element.Cached;
        var rect = info.BoundingRectangle;
        var children = new List<object>();
        var nodes = element.CachedChildren;
        if (nodes != null) foreach (AutomationElement child in nodes) children.Add(Node(child, ox, oy));
        return new {
            className = info.ClassName, text = ReadText(element), contentDesc = info.HelpText, resourceId = info.AutomationId,
            bounds = rect.IsEmpty || rect.Width <= 0 || rect.Height <= 0 ? null : String.Format("[{0},{1}][{2},{3}]",
                Convert.ToInt32(rect.Left) - ox, Convert.ToInt32(rect.Top) - oy, Convert.ToInt32(rect.Right) - ox, Convert.ToInt32(rect.Bottom) - oy),
            isClickable = info.IsEnabled && (Has(element, AutomationElement.IsInvokePatternAvailableProperty) ||
                Has(element, AutomationElement.IsSelectionItemPatternAvailableProperty) || Has(element, AutomationElement.IsTogglePatternAvailableProperty) ||
                Has(element, AutomationElement.IsExpandCollapsePatternAvailableProperty)),
            properties = new {
                role = info.ControlType.ProgrammaticName, isEnabled = info.IsEnabled, isFocused = info.HasKeyboardFocus,
                isStaticText = info.ControlType == ControlType.Text,
                isFocusable = info.IsKeyboardFocusable, isOffscreen = info.IsOffscreen, isPassword = info.IsPassword,
                runtimeId = String.Join(".", (int[])element.GetCachedPropertyValue(AutomationElement.RuntimeIdProperty))
            },
            children
        };
    }

    /// Serializes one fresh snapshot, preserving hierarchy without flattening it.
    public static string Read(AutomationElement root, int ox, int oy) {
        return json.Serialize(Node(root.GetUpdatedCache(snapshot), ox, oy));
    }

    /// Resolves an actionable control inside the selected window even when another app covers it.
    private static AutomationElement Hit(AutomationElement element, int x, int y) {
        var info = element.Cached;
        if (info.IsOffscreen) return null;
        if (!info.BoundingRectangle.IsEmpty && !info.BoundingRectangle.Contains(x, y)) return null;
        if (!info.IsEnabled && !info.BoundingRectangle.IsEmpty)
            throw new InvalidOperationException("UI_INPUT_REJECTED: The control is disabled.");
        var children = element.CachedChildren;
        if (children != null) foreach (AutomationElement child in children) {
            var hit = Hit(child, x, y);
            if (hit != null) return hit;
        }
        if (info.BoundingRectangle.IsEmpty) return null;
        var type = info.ControlType;
        return type == ControlType.Button || type == ControlType.CheckBox || type == ControlType.RadioButton ||
            type == ControlType.TabItem || type == ControlType.ListItem ? element : null;
    }

    /// Uses semantic activation for UIA controls and native pointer delivery for pointer surfaces.
    public static void Tap(AutomationElement root, IntPtr window, int x, int y, int ox, int oy) {
        OperitUiInput.WindowTarget(window, x, y);
        var element = Hit(root.GetUpdatedCache(snapshot), x + ox, y + oy);
        if (element == null) {
            OperitUiInput.WindowMouse(window, x, y, 2);
            OperitUiInput.WindowMouse(window, x, y, 4);
            return;
        }
        var type = element.Cached.ControlType;
        if (type == ControlType.Button) ((InvokePattern)element.GetCurrentPattern(InvokePattern.Pattern)).Invoke();
        else if (type == ControlType.CheckBox) ((TogglePattern)element.GetCurrentPattern(TogglePattern.Pattern)).Toggle();
        else ((SelectionItemPattern)element.GetCurrentPattern(SelectionItemPattern.Pattern)).Select();
    }
}
public static class OperitUiInput {
    /// Reads process names once per observation, without a system scan per HWND.
    public static Dictionary<int, string> ProcessNames() {
        var names = new Dictionary<int, string>();
        foreach (var process in System.Diagnostics.Process.GetProcesses()) {
            using (process) names[process.Id] = process.ProcessName;
        }
        return names;
    }

    /// Gets the system window that currently owns foreground input.
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    private delegate bool EnumWindowCallback(IntPtr window, IntPtr parameter);
    [DllImport("user32.dll")] private static extern bool EnumWindows(EnumWindowCallback callback, IntPtr parameter);
    [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr window);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr window, int command);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetWindowText(IntPtr window, StringBuilder text, int length);
    [DllImport("user32.dll")] private static extern int GetWindowTextLength(IntPtr window);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll")] private static extern bool GetWindowRect(IntPtr window, out RECT rect);
    [DllImport("dwmapi.dll")] private static extern int DwmGetWindowAttribute(IntPtr window, uint attribute, out RECT rect, uint size);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr window, IntPtr device, uint flags);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr GetProp(IntPtr window, string name);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern bool SetProp(IntPtr window, string name, IntPtr value);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr RemoveProp(IntPtr window, string name);
    [DllImport("user32.dll")] private static extern bool ScreenToClient(IntPtr window, ref POINT point);
    [DllImport("user32.dll")] private static extern bool ClientToScreen(IntPtr window, ref POINT point);
    [DllImport("user32.dll")] private static extern IntPtr GetWindow(IntPtr parent, uint command);
    [DllImport("user32.dll")] private static extern bool IsWindowEnabled(IntPtr window);
    [DllImport("user32.dll")] private static extern bool IsChild(IntPtr parent, IntPtr child);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)] private static extern bool PostMessage(IntPtr window, uint message, IntPtr wparam, IntPtr lparam);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)] private static extern IntPtr SendMessageTimeout(IntPtr window, uint message, IntPtr wparam, IntPtr lparam, uint flags, uint timeout, out UIntPtr result);
    [DllImport("user32.dll")] private static extern bool GetGUIThreadInfo(uint thread, ref GUIINFO info);
    [DllImport("user32.dll")] private static extern uint MapVirtualKey(uint code, uint type);
    [DllImport("user32.dll")] private static extern IntPtr GetKeyboardLayout(uint thread);
    [DllImport("user32.dll")] private static extern uint MapVirtualKeyEx(uint code, uint type, IntPtr layout);
    [DllImport("user32.dll")] private static extern bool GetClientRect(IntPtr window, out RECT rect);
    [StructLayout(LayoutKind.Sequential)] public struct POINT { public int x, y; }
    [StructLayout(LayoutKind.Sequential)] private struct GUIINFO {
        public uint size, flags; public IntPtr active, focus, capture, menu, move, caret; public RECT caretRect;
    }
    [StructLayout(LayoutKind.Sequential)] private struct RECT { public int left, top, right, bottom; }
    /// Enumerates native top-level windows without walking their accessibility descendants.
    public static IntPtr[] Windows() {
        var windows = new List<IntPtr>();
        if (!EnumWindows((window, parameter) => { if (IsWindowVisible(window) || GetProp(window, "Operit.Automation.Hosted") != IntPtr.Zero) windows.Add(window); return true; }, IntPtr.Zero))
            throw new InvalidOperationException("Windows could not enumerate desktop windows");
        return windows.ToArray();
    }
    /// Reads a native title without requiring the target accessibility provider to respond.
    public static string Title(IntPtr window) {
        var text = new StringBuilder(GetWindowTextLength(window) + 1);
        GetWindowText(window, text, text.Capacity);
        return text.ToString();
    }
    /// Reads bounds in physical desktop coordinates.
    public static string Bounds(IntPtr window) {
        RECT rect;
        if (!GetWindowRect(window, out rect)) throw new InvalidOperationException("Window bounds are unavailable");
        return String.Format("[{0},{1}][{2},{3}]", rect.left, rect.top, rect.right, rect.bottom);
    }
    /// Reads the exact frame used for local tree, input and screenshot coordinates.
    public static int[] Frame(IntPtr window) {
        RECT rect;
        if (!GetWindowRect(window, out rect)) throw new InvalidOperationException("Window bounds are unavailable");
        return new[] { rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top };
    }
    /// Uses the exact visible DWM frame captured by Windows Graphics Capture, excluding invisible resize borders.
    public static int[] VideoFrame(IntPtr window) {
        RECT rect;
        int status = DwmGetWindowAttribute(window, 9, out rect, (uint)Marshal.SizeOf(typeof(RECT)));
        if (status != 0) Marshal.ThrowExceptionForHR(status);
        return new[] { rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top };
    }
    /// Locates the rendered preview content for indicators while keeping automation source-local.
    public static string VisualBounds(IntPtr window) {
        var preview = GetProp(window, "Operit.Automation.Hosted");
        if (preview == IntPtr.Zero) return Bounds(window);
        RECT client;
        var origin = new POINT();
        if (!GetClientRect(preview, out client) || !ClientToScreen(preview, ref origin))
            throw new InvalidOperationException("The selected window preview is unavailable");
        var frame = ClientSize(window);
        double scale = Math.Min((double)client.right / frame[2], (double)client.bottom / frame[3]);
        int width = Math.Max(1, (int)(frame[2] * scale)), height = Math.Max(1, (int)(frame[3] * scale));
        int left = origin.x + (client.right - width) / 2, top = origin.y + (client.bottom - height) / 2;
        return String.Format("[{0},{1}][{2},{3}]", left, top, left + width, top + height);
    }
    /// A hosted thumbnail excludes non-client chrome, while input is window-local.
    public static string PreviewInputBounds(IntPtr window) {
        if (GetProp(window, "Operit.Automation.Hosted") == IntPtr.Zero) return null;
        RECT client, outer;
        var origin = new POINT();
        if (!GetClientRect(window, out client) || !GetWindowRect(window, out outer) ||
            !ClientToScreen(window, ref origin)) return null;
        int x = origin.x - outer.left, y = origin.y - outer.top;
        return String.Format("[{0},{1}][{2},{3}]", x, y, x + client.right, y + client.bottom);
    }
    /// Reads the source client area so preview chrome never adds a second system title bar.
    public static int[] ClientSize(IntPtr window) {
        RECT rect;
        if (!GetClientRect(window, out rect)) throw new InvalidOperationException("The selected window client area is unavailable");
        return new[] { 0, 0, rect.right, rect.bottom };
    }
    /// Reads the last focused control in the target thread without adopting foreground input.
    public static IntPtr FocusedWindow(IntPtr window) {
        uint process;
        uint thread = GetWindowThreadProcessId(window, out process);
        var info = new GUIINFO { size = (uint)Marshal.SizeOf(typeof(GUIINFO)) };
        if (!GetGUIThreadInfo(thread, ref info)) throw new InvalidOperationException("Target input focus is unavailable");
        return info.focus != IntPtr.Zero && (info.focus == window || IsChild(window, info.focus)) ? info.focus : window;
    }
    /// Resolves the native child at a source-local point without hit-testing the user's desktop.
    public static IntPtr WindowTarget(IntPtr window, int x, int y) {
        var target = ClientWindowAt(window, SurfacePoint(Frame(window), x, y));
        if (target == IntPtr.Zero) throw new InvalidOperationException("Use the preview's native title bar for window controls");
        return target;
    }
    /// Searches enabled, visible child windows within the selected client area.
    private static IntPtr ClientWindowAt(IntPtr window, POINT screen) {
        if (!ContainsClientPoint(window, screen)) return IntPtr.Zero;
        var target = window;
        while (true) {
            var child = GetWindow(target, 5);
            while (child != IntPtr.Zero) {
                if (IsWindowVisible(child) && IsWindowEnabled(child) && ContainsClientPoint(child, screen)) break;
                child = GetWindow(child, 2);
            }
            if (child == IntPtr.Zero) return target;
            target = child;
        }
    }
    /// Checks a client rectangle in its own DPI and coordinate space.
    private static bool ContainsClientPoint(IntPtr window, POINT point) {
        RECT client;
        return ScreenToClient(window, ref point) && GetClientRect(window, out client) &&
            point.x >= 0 && point.y >= 0 && point.x < client.right && point.y < client.bottom;
    }
    /// Converts a coordinate in a capture frame to a physical desktop point.
    private static POINT SurfacePoint(int[] frame, int x, int y) {
        if (x < 0 || y < 0 || x >= frame[2] || y >= frame[3])
            throw new InvalidOperationException("Input coordinate is outside the selected surface");
        return new POINT { x = frame[0] + x, y = frame[1] + y };
    }
    /// Encodes signed coordinates in the format used by Windows mouse messages.
    private static int MessagePoint(POINT point) {
        if (point.x < short.MinValue || point.x > short.MaxValue || point.y < short.MinValue || point.y > short.MaxValue)
            throw new InvalidOperationException("Target input coordinates exceed Windows message limits");
        return (point.y & 0xffff) << 16 | (point.x & 0xffff);
    }
    /// Queues input on the selected native window and reports OS rejection.
    private static void PostWindowInput(IntPtr target, uint message, int argument, int data) {
        if (PostMessage(target, message, new IntPtr(argument), new IntPtr(data))) return;
        RejectWindowInput(target, message, Marshal.GetLastWin32Error());
    }
    /// Preserves the native target and error code when a window rejects input.
    private static void RejectWindowInput(IntPtr target, uint message, int error) {
        Console.Error.WriteLine("Window input rejected: hwnd={0}, message=0x{1:x}, win32={2}", target, message, error);
        string reason;
        switch (error) {
            case 5: reason = "\u76ee\u6807\u7a97\u53e3\u7684\u6743\u9650\u9ad8\u4e8e Operit\uff0c\u8bf7\u5728\u7535\u8111\u7aef\u4ee5\u7ba1\u7406\u5458\u8eab\u4efd\u91cd\u542f Operit \u540e\u91cd\u65b0\u63a5\u7ba1\u3002"; break;
            case 1400: reason = "\u76ee\u6807\u7a97\u53e3\u5df2\u5173\u95ed\u6216\u91cd\u5efa\uff0c\u8bf7\u91cd\u65b0\u9009\u62e9\u7a97\u53e3\u3002"; break;
            case 1816: reason = "\u76ee\u6807\u7a97\u53e3\u7684\u8f93\u5165\u961f\u5217\u5df2\u6ee1\uff0c\u8bf7\u7b49\u5f85\u8be5\u5e94\u7528\u6062\u590d\u54cd\u5e94\u540e\u91cd\u65b0\u63a5\u7ba1\u3002"; break;
            default: reason = "Windows \u62d2\u7edd\u4e86\u7a97\u53e3\u8f93\u5165\uff08\u9519\u8bef " + error + "\uff09\uff1a" + new System.ComponentModel.Win32Exception(error).Message; break;
        }
        throw new InvalidOperationException(reason + " [hwnd=" + target + ", win32=" + error + "]");
    }
    private static IntPtr validatedSurfaceWindow;
    /// Checks the locked window's responsiveness and input privilege before accepting its batch.
    public static void ValidateSurfaceWindow(IntPtr window) {
        if (window == IntPtr.Zero || window == validatedSurfaceWindow) return;
        UIntPtr result;
        if (SendMessageTimeout(window, 0, IntPtr.Zero, IntPtr.Zero, 0x22, 500, out result) == IntPtr.Zero) {
            int error = Marshal.GetLastWin32Error();
            if (error == 0 || error == 1460)
                throw new InvalidOperationException("\u76ee\u6807\u7a97\u53e3\u672a\u54cd\u5e94\uff0c\u8bf7\u7b49\u5f85\u8be5\u5e94\u7528\u6062\u590d\u540e\u91cd\u65b0\u63a5\u7ba1\u3002 [hwnd=" + window + "]");
            RejectWindowInput(window, 0, error);
        }
        validatedSurfaceWindow = window;
    }
    /// Posts pointer events to the exact source HWND hierarchy without moving the user's cursor.
    public static void WindowMouse(IntPtr window, int x, int y, uint flags) {
        WindowPointer(window, SurfacePoint(Frame(window), x, y), flags == 2 ? "down" : flags == 4 ? "up" : "move", 0);
    }
    /// Posts a named key to the source thread's focused control while leaving user focus unchanged.
    public static void WindowKey(IntPtr window, ushort key) {
        var target = FocusedWindow(window);
        int scan = (int)MapVirtualKey(key, 0);
        PostWindowKey(target, key, scan, true, false);
        PostWindowKey(target, key, scan, false, true);
    }
    /// Positions the pointer using the calling thread's desktop coordinate space.
    [DllImport("user32.dll", SetLastError = true)] public static extern bool SetCursorPos(int x, int y);
    /// Selects physical per-monitor coordinates for the provider thread.
    [DllImport("user32.dll", SetLastError = true)] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    /// Submits an ordered input batch and returns the accepted event count.
    [DllImport("user32.dll", SetLastError = true)] private static extern uint SendInput(uint count, INPUT[] input, int size);
    [StructLayout(LayoutKind.Sequential)] private struct INPUT { public uint type; public INPUTDATA data; }
    [StructLayout(LayoutKind.Explicit)] private struct INPUTDATA {
        [FieldOffset(0)] public MOUSEINPUT mouse;
        [FieldOffset(0)] public KEYBDINPUT keyboard;
    }
    [StructLayout(LayoutKind.Sequential)] private struct MOUSEINPUT {
        public int dx, dy; public uint mouseData, flags, time; public UIntPtr extra;
    }
    [StructLayout(LayoutKind.Sequential)] private struct KEYBDINPUT {
        public ushort key, scan; public uint flags, time; public UIntPtr extra;
    }
    /// Sends input only when Windows accepts every event in the batch.
    private static void Send(INPUT[] events) {
        if (SendInput((uint)events.Length, events, Marshal.SizeOf(typeof(INPUT))) != events.Length)
            throw new InvalidOperationException("Windows rejected UI input; check target process privileges and the interactive desktop");
    }
    /// Sends a pointer button transition after the caller positions the cursor.
    public static void Mouse(uint flags) {
        Send(new[] { new INPUT { type = 0, data = new INPUTDATA { mouse = new MOUSEINPUT { flags = flags } } } });
    }
    /// Sends one named virtual key press and release in a single ordered batch.
    public static void Key(ushort key) {
        Send(new[] {
            new INPUT { type = 1, data = new INPUTDATA { keyboard = new KEYBDINPUT { key = key } } },
            new INPUT { type = 1, data = new INPUTDATA { keyboard = new KEYBDINPUT { key = key, flags = 2 } } }
        });
    }
    private static readonly HashSet<int> desktopKeys = new HashSet<int>();
    private static readonly HashSet<int> desktopButtons = new HashSet<int>();
    private struct HeldKey { public IntPtr root, target; public int key, scan; }
    private static readonly Dictionary<int, HeldKey> windowKeys = new Dictionary<int, HeldKey>();
    private static readonly uint[] mouseDown = { 0x0201, 0x0204, 0x0207 };
    private static readonly uint[] mouseUp = { 0x0202, 0x0205, 0x0208 };
    private static readonly int[] mouseMasks = { 1, 2, 16 };
    private static readonly uint[] desktopDown = { 2, 8, 32 };
    private static readonly uint[] desktopUp = { 4, 16, 64 };
    private static IntPtr dragRoot, dragTarget;
    private static int dragButtons, dragPosition;

    /// Verifies that a message still belongs to the requested window hierarchy.
    private static bool IsWindowTarget(IntPtr root, IntPtr target) {
        return IsWindow(root) && IsWindow(target) && (root == target || IsChild(root, target));
    }
    /// Adds the held modifiers that Windows accepts on mouse messages.
    private static int WindowModifiers(IntPtr window) {
        int flags = 0;
        foreach (var held in windowKeys) {
            if (held.Value.root != window) continue;
            if (held.Key == 225 || held.Key == 229) flags |= 4;
            if (held.Key == 224 || held.Key == 228) flags |= 8;
        }
        return flags;
    }
    /// Keeps a drag on the child that received the button press.
    private static void WindowPointer(IntPtr window, POINT screen, string phase, int button) {
        bool dragging = dragButtons != 0;
        if (dragging && (dragRoot != window || !IsWindowTarget(window, dragTarget)))
            throw new InvalidOperationException("The window receiving the drag is unavailable");
        if (phase == "up" && (dragButtons & mouseMasks[button]) == 0) return;
        var target = dragging ? dragTarget : ClientWindowAt(window, screen);
        if (target == IntPtr.Zero && phase == "move") return;
        if (target == IntPtr.Zero)
            throw new InvalidOperationException("\u5f53\u524d\u7a97\u53e3\u8f93\u5165\u4ec5\u652f\u6301\u5185\u5bb9\u533a\uff0c\u8be5\u4f4d\u7f6e\u4e0d\u5728\u53ef\u64cd\u4f5c\u7684\u5185\u5bb9\u533a\u5185\u3002 [hwnd=" + window + "]");
        if (!ScreenToClient(target, ref screen)) throw new InvalidOperationException("Target input coordinates are unavailable");
        int buttons = dragButtons;
        uint message = 0x0200;
        if (phase == "down") { buttons |= mouseMasks[button]; message = mouseDown[button]; }
        if (phase == "up") { buttons &= ~mouseMasks[button]; message = mouseUp[button]; }
        int position = MessagePoint(screen);
        PostWindowInput(target, message, buttons | WindowModifiers(window), position);
        dragRoot = buttons == 0 ? IntPtr.Zero : window;
        dragTarget = buttons == 0 ? IntPtr.Zero : target;
        dragPosition = position;
        dragButtons = buttons;
    }
    /// Encodes scan, repeat and release bits for target-local keyboard messages.
    private static void PostWindowKey(IntPtr target, int key, int scan, bool down, bool repeated) {
        int data = 1 | (scan << 16);
        if (repeated) data |= 1 << 30;
        if (!down) data |= unchecked((int)0x80000000);
        PostWindowInput(target, down ? 0x0100u : 0x0101u, key, data);
    }
    /// Maps physical USB keyboard usages independently of the viewer keyboard layout.
    public static ushort SurfaceKeyCode(int usage) {
        ushort[] letters = {0x1E,0x30,0x2E,0x20,0x12,0x21,0x22,0x23,0x17,0x24,0x25,0x26,0x32,0x31,0x18,0x19,0x10,0x13,0x1F,0x14,0x16,0x2F,0x11,0x2D,0x15,0x2C};
        if (usage >= 4 && usage <= 29) return letters[usage - 4];
        if (usage >= 30 && usage <= 38) return (ushort)(0x02 + usage - 30);
        if (usage >= 58 && usage <= 67) return (ushort)(0x3B + usage - 58);
        var codes = new Dictionary<int, ushort> { {39,0x0B},{40,0x1C},{41,0x01},{42,0x0E},{43,0x0F},{44,0x39},
            {45,0x0C},{46,0x0D},{47,0x1A},{48,0x1B},{49,0x2B},{51,0x27},{52,0x28},{53,0x29},{54,0x33},{55,0x34},{56,0x35},{57,0x3A},
            {68,0x57},{69,0x58},{70,0x137},{71,0x46},{72,0x45},
            {73,0x152},{74,0x147},{75,0x149},{76,0x153},{77,0x14F},{78,0x151},{79,0x14D},{80,0x14B},{81,0x150},{82,0x148},
            {83,0x45},{84,0x135},{85,0x37},{86,0x4A},{87,0x4E},{88,0x11C},{89,0x4F},{90,0x50},{91,0x51},{92,0x4B},{93,0x4C},{94,0x4D},{95,0x47},{96,0x48},{97,0x49},{98,0x52},{99,0x53},{100,0x56},
            {224,0x1D},{225,0x2A},{226,0x38},{227,0x15B},{228,0x11D},{229,0x36},{230,0x138},{231,0x15C} };
        ushort code;
        if (!codes.TryGetValue(usage, out code)) throw new InvalidOperationException("Unsupported USB keyboard usage: " + usage);
        return code;
    }
    /// Sends a key to the locked hierarchy or to the full desktop's physical input queue.
    public static void SurfaceKey(IntPtr window, int usage, bool down) {
        if (window != IntPtr.Zero) {
            HeldKey held;
            bool repeated = windowKeys.TryGetValue(usage, out held);
            if (!repeated) {
                if (!down) return;
                var target = FocusedWindow(window);
                uint process;
                uint thread = GetWindowThreadProcessId(target, out process);
                if (thread == 0 || !IsWindowTarget(window, target)) throw new InvalidOperationException("Target input focus is unavailable");
                var scan = SurfaceKeyCode(usage);
                uint nativeScan = (uint)(scan & 0xff) | ((scan & 0x100) != 0 ? 0xe000u : 0u);
                int virtualKey = usage == 72 ? 0x13 : (int)MapVirtualKeyEx(nativeScan, 3, GetKeyboardLayout(thread));
                if (virtualKey == 0) throw new InvalidOperationException("The keyboard layout has no mapping for this key");
                held = new HeldKey { root = window, target = target, key = virtualKey, scan = scan };
            }
            if (held.root != window || !IsWindowTarget(window, held.target))
                throw new InvalidOperationException("The window receiving the key is unavailable");
            PostWindowKey(held.target, held.key, held.scan, down, repeated);
            if (down) windowKeys[usage] = held; else windowKeys.Remove(usage);
            return;
        }
        var key = SurfaceKeyCode(usage);
        bool extended = (key & 0x100) != 0;
        Send(new[] { new INPUT { type = 1, data = new INPUTDATA { keyboard = new KEYBDINPUT {
            key = usage == 72 ? (ushort)0x13 : (ushort)0, scan = usage == 72 ? (ushort)0 : (ushort)(key & 0xFF),
            flags = (usage == 72 ? 0u : 8u) | (down ? 0u : 2u) | (extended ? 1u : 0u) } } } });
        if (down) desktopKeys.Add(usage); else desktopKeys.Remove(usage);
    }
    /// Resolves an explicit display identity without switching to another attached monitor.
    public static Rectangle DisplayFrame(string identity) {
        if (String.IsNullOrEmpty(identity)) return Screen.PrimaryScreen.Bounds;
        foreach (var screen in Screen.AllScreens) if (screen.DeviceName == identity) return screen.Bounds;
        throw new InvalidOperationException("The selected display has disconnected; refresh the screen list");
    }
    /// Delivers pointer transitions to the source HWND or the selected monitor.
    public static void SurfacePointer(IntPtr window, int x, int y, string phase, int button, string displayId) {
        if (window != IntPtr.Zero) {
            WindowPointer(window, SurfacePoint(VideoFrame(window), x, y), phase, button);
            return;
        }
        var desktop = DisplayFrame(displayId);
        var point = SurfacePoint(new[] { desktop.Left, desktop.Top, desktop.Width, desktop.Height }, x, y);
        if (!SetCursorPos(point.x, point.y)) throw new InvalidOperationException("SetCursorPos failed");
        if (phase == "down") { Mouse(desktopDown[button]); desktopButtons.Add(button); }
        if (phase == "up") { Mouse(desktopUp[button]); desktopButtons.Remove(button); }
    }
    /// Delivers pixel-based wheel deltas with native wheel units.
    private static bool WindowWheel(IntPtr window, POINT screen, int dx, int dy) {
        var target = ClientWindowAt(window, screen);
        if (target == IntPtr.Zero) return false;
        int position = MessagePoint(screen);
        int flags = WindowModifiers(window) | dragButtons;
        if (dy != 0) PostWindowInput(target, 0x020a, (Math.Max(-32768, Math.Min(32767, -dy)) << 16) | flags, position);
        if (dx != 0) PostWindowInput(target, 0x020e, (Math.Max(-32768, Math.Min(32767, dx)) << 16) | flags, position);
        return true;
    }
    public static void Scroll(IntPtr window, int x, int y, int dx, int dy) {
        if (!WindowWheel(window, SurfacePoint(Frame(window), x, y), dx, dy))
            throw new InvalidOperationException("No scroll target at this point");
    }
    public static void SurfaceScroll(IntPtr window, int x, int y, int dx, int dy, string displayId) {
        if (window != IntPtr.Zero) {
            var screen = SurfacePoint(VideoFrame(window), x, y);
            WindowWheel(window, screen, dx, dy);
            return;
        }
        SurfacePointer(window, x, y, "move", 0, displayId);
        if (dy != 0) Send(new[] { new INPUT { type = 0, data = new INPUTDATA { mouse = new MOUSEINPUT { flags = 0x0800, mouseData = unchecked((uint)-dy) } } } });
        if (dx != 0) Send(new[] { new INPUT { type = 0, data = new INPUTDATA { mouse = new MOUSEINPUT { flags = 0x1000, mouseData = unchecked((uint)dx) } } } });
    }
    /// Injects Unicode text without interpreting it as commands or shortcut syntax.
    public static void SurfaceText(IntPtr window, string text) {
        if (window != IntPtr.Zero) {
            var target = FocusedWindow(window);
            foreach (char value in text) PostWindowInput(target, 0x0102, value, 1);
            return;
        }
        foreach (char value in text) {
            Send(new[] {
                new INPUT { type = 1, data = new INPUTDATA { keyboard = new KEYBDINPUT { scan = value, flags = 4 } } },
                new INPUT { type = 1, data = new INPUTDATA { keyboard = new KEYBDINPUT { scan = value, flags = 6 } } }
            });
        }
    }
    /// Releases only keys and buttons that this provider pressed.
    public static void ReleaseSurfaceInput() {
        validatedSurfaceWindow = IntPtr.Zero;
        foreach (var key in new List<int>(desktopKeys)) SurfaceKey(IntPtr.Zero, key, false);
        foreach (var button in new List<int>(desktopButtons)) { Mouse(desktopUp[button]); desktopButtons.Remove(button); }
        foreach (var usage in new List<int>(windowKeys.Keys)) {
            var held = windowKeys[usage];
            if (IsWindowTarget(held.root, held.target)) PostWindowKey(held.target, held.key, held.scan, false, true);
            windowKeys.Remove(usage);
        }
        if (dragButtons != 0 && IsWindowTarget(dragRoot, dragTarget)) {
            for (int i = 0; i < mouseMasks.Length; i++) {
                if ((dragButtons & mouseMasks[i]) == 0) continue;
                int remaining = dragButtons & ~mouseMasks[i];
                PostWindowInput(dragTarget, mouseUp[i], remaining, dragPosition);
                dragButtons = remaining;
            }
        }
        dragButtons = 0;
        dragRoot = dragTarget = IntPtr.Zero;
    }
    /// Captures directly into native JPEG encoding without a PNG encode/decode round trip.
    public static string SurfaceFrame(IntPtr window, int maxWidth, long quality, string displayId) {
        var desktop = DisplayFrame(displayId);
        var frame = window == IntPtr.Zero ? new[] {desktop.Left,desktop.Top,desktop.Width,desktop.Height} : Frame(window);
        if (frame[2] <= 0 || frame[3] <= 0) throw new InvalidOperationException("The surface has no drawable pixels");
        using (var source = new Bitmap(frame[2], frame[3], PixelFormat.Format24bppRgb)) {
            using (var graphics = Graphics.FromImage(source)) {
                if (window == IntPtr.Zero) graphics.CopyFromScreen(frame[0], frame[1], 0, 0, source.Size);
                else { var dc = graphics.GetHdc(); try { if (!PrintWindow(window, dc, 2)) throw new InvalidOperationException("Windows could not capture the requested window"); } finally { graphics.ReleaseHdc(dc); } }
            }
            int width = Math.Min(maxWidth, source.Width), height = Math.Max(1, (int)((long)source.Height * width / source.Width));
            using (var scaled = new Bitmap(width, height, PixelFormat.Format24bppRgb))
            using (var graphics = Graphics.FromImage(scaled))
            using (var output = new System.IO.MemoryStream())
            using (var parameters = new EncoderParameters(1)) {
                graphics.DrawImage(source, 0, 0, width, height);
                parameters.Param[0] = new EncoderParameter(System.Drawing.Imaging.Encoder.Quality, quality);
                ImageCodecInfo codec = null; foreach (var item in ImageCodecInfo.GetImageEncoders()) if (item.MimeType == "image/jpeg") codec = item;
                if (codec == null) throw new InvalidOperationException("Windows has no JPEG encoder");
                scaled.Save(output, codec, parameters);
                return "{\"width\":"+width+",\"height\":"+height+",\"sourceWidth\":"+frame[2]+",\"sourceHeight\":"+frame[3]+",\"jpegBase64\":\""+Convert.ToBase64String(output.ToArray())+"\"}";
            }
        }
    }
}

/// Renders the DWM source directly while leaving the original window visible and interactive.
public sealed class OperitWindowPreview : System.Windows.Forms.Form {
    private readonly IntPtr source;
    private OperitRoundedThumbnail thumbnail;
    private readonly System.Windows.Forms.Timer lifetime = new System.Windows.Forms.Timer();
    private readonly System.Threading.Tasks.Task<string> input;
    private bool ownsSource;
    private OperitPreviewShadow shadow;
    private readonly ContextMenuStrip actions = new ContextMenuStrip();
    private bool dragging, docked, openOriginal, maximizeOriginal;
    private Point dragStart, dragOrigin;
    private Rectangle expandedBounds;
    /// Scales chrome in display-independent units rather than fixed physical pixels.
    public float DisplayScale { get { return OperitUiInput.GetDpiForWindow(Handle) / 96f; } }
    /// Shares one visible radius between the live thumbnail mask and its shadow silhouette.
    public float CornerRadius { get { return Math.Min(22f * DisplayScale, Math.Min(Width, Height) / 2f); } }
    protected override bool ShowWithoutActivation { get { return true; } }
    /// Keeps the preview visible without taking keyboard or pointer ownership away from the user.
    protected override System.Windows.Forms.CreateParams CreateParams {
        get { var value = base.CreateParams; value.ExStyle |= 0x08000080; return value; }
    }
    /// Owns the exact source and the parent pipe, with no full-desktop capture in the rendering path.
    public OperitWindowPreview(IntPtr window) {
        source = window;
        Text = "Operit · " + OperitUiInput.Title(window);
        TopMost = true; ShowInTaskbar = false; MaximizeBox = false; MinimizeBox = false;
        FormBorderStyle = System.Windows.Forms.FormBorderStyle.None;
        StartPosition = System.Windows.Forms.FormStartPosition.Manual;
        SetPreviewWidth(0);
        BackColor = System.Drawing.Color.FromArgb(24, 24, 24);
        actions.ShowImageMargin = false;
        actions.BackColor = Color.FromArgb(37, 42, 51); actions.ForeColor = Color.FromArgb(241, 243, 248);
        actions.Items.Add("Open original window", null, (sender, e) => { openOriginal = true; Close(); });
        actions.Items.Add("Fullscreen", null, (sender, e) => { openOriginal = true; maximizeOriginal = true; Close(); });
        var minimize = actions.Items.Add("Minimize preview", null, (sender, e) => {
            if (docked) { docked = false; Bounds = expandedBounds; }
            else { expandedBounds = Bounds; docked = true; ClientSize = new System.Drawing.Size(64, 64);
                var area = Screen.PrimaryScreen.WorkingArea; Location = new Point(area.Right - Width - 16, area.Top + 16); }
        });
        var sizes = new ToolStripMenuItem("Preview size");
        foreach (int width in new[] { 0, 240, 320, 480 }) {
            int selectedWidth = width;
            sizes.DropDownItems.Add(width == 0 ? "Automatic" : width + " px", null, (sender, e) => { docked = false; SetPreviewWidth(selectedWidth); });
        }
        actions.Items.Add(sizes); actions.Items.Add(new ToolStripSeparator());
        actions.Items.Add("Close preview", null, (sender, e) => Close());
        actions.Opening += (sender, e) => { minimize.Text = docked ? "Restore preview" : "Minimize preview"; };
        ContextMenuStrip = actions;
        input = System.Threading.Tasks.Task.Factory.StartNew(() => Console.In.ReadLine());
        lifetime.Interval = 50;
        lifetime.Tick += OnLifetime;
    }
    /// Changes only preview geometry; the application's native content size remains stable.
    private void SetPreviewWidth(int width) {
        var client = OperitUiInput.ClientSize(source);
        if (client[2] <= 0 || client[3] <= 0) throw new InvalidOperationException("The source has no drawable client area");
        var area = (Visible ? Screen.FromControl(this) : Screen.PrimaryScreen).WorkingArea;
        double dpi = DisplayScale;
        int margin = (int)Math.Round(16 * dpi);
        bool automatic = width == 0;
        double maxWidth = automatic ? Math.Min(280 * dpi, area.Width / 4.0) : Math.Min(width, area.Width - 2 * margin);
        double maxHeight = automatic ? Math.Min(216 * dpi, area.Height / 4.0) : area.Height * 0.7;
        double scale = Math.Min(maxWidth / client[2], maxHeight / client[3]);
        if (automatic) scale = Math.Min(1, scale);
        int w = Math.Max(1, (int)Math.Round(client[2] * scale));
        int h = Math.Max(1, (int)Math.Round(client[3] * scale));
        int right = Visible ? Math.Min(area.Right, Right) : area.Right - margin;
        int top = Visible ? Math.Max(area.Top, Top) : area.Top + margin;
        Bounds = new Rectangle(Math.Max(area.Left, right - w), Math.Min(area.Bottom - h, top), w, h);
    }
    /// Registers the live thumbnail without changing source visibility, position or input styles.
    protected override void OnShown(EventArgs e) {
        base.OnShown(e);
        BeginInvoke(new Action(StartPreview));
    }
    /// Publishes readiness only after the live viewing panel is visible.
    private void StartPreview() {
        try {
            if (OperitUiInput.GetProp(source, "Operit.Automation.Hosted") != IntPtr.Zero)
                throw new InvalidOperationException("The source window already belongs to a preview");
            thumbnail = new OperitRoundedThumbnail(Handle, source);
            UpdateThumbnail();
            if (!OperitUiInput.SetProp(source, "Operit.Automation.Hosted", Handle))
                throw new InvalidOperationException("Windows denied preview ownership");
            ownsSource = true;
            if (!OperitUiInput.SetProp(Handle, "Operit.Automation.Preview", new IntPtr(1)))
                throw new InvalidOperationException("Windows denied preview identity");
            OperitUiInput.ShowWindow(Handle, 4);
            shadow = new OperitPreviewShadow(this);
            shadow.Show(this);
            shadow.RefreshShadow();
            lifetime.Start();
            Console.WriteLine("{\"ready\":true,\"windowId\":\"" + Handle.ToInt64() + "\",\"bounds\":\"" + OperitUiInput.Bounds(Handle) + "\"}"); Console.Out.Flush();
        } catch (Exception error) {
            string message = error.Message.Replace("\\", "\\\\").Replace("\"", "\\\"").Replace("\r", "\\r").Replace("\n", "\\n");
            Console.WriteLine("{\"ready\":false,\"error\":\"" + message + "\"}"); Console.Out.Flush();
            Console.Error.WriteLine(error); Close();
        }
    }
    /// Keeps source size and preview geometry synchronized without a screenshot polling loop.
    private void UpdateThumbnail() {
        if (thumbnail == null) return;
        var client = OperitUiInput.ClientSize(source);
        var size = new System.Drawing.Size(client[2], client[3]);
        if (size.Width <= 0 || size.Height <= 0) throw new InvalidOperationException("The source window has no drawable frame");
        double scale = Math.Min((double)ClientSize.Width / size.Width, (double)ClientSize.Height / size.Height);
        int width = Math.Max(1, (int)(size.Width * scale)), height = Math.Max(1, (int)(size.Height * scale));
        var destination = new Rectangle((ClientSize.Width - width) / 2, (ClientSize.Height - height) / 2, width, height);
        thumbnail.Update(destination, size, ClientSize, CornerRadius);
    }
    /// Closes after source destruction or parent death and refreshes only native thumbnail geometry.
    private void OnLifetime(object sender, EventArgs e) {
        if (input.IsCompleted || !OperitUiInput.IsWindow(source)) { Close(); return; }
        try { UpdateThumbnail(); } catch (Exception error) { Console.Error.WriteLine(error); Close(); }
    }
    /// Refits the direct DWM layer when the small preview is resized.
    protected override void OnResize(EventArgs e) {
        base.OnResize(e);
        ApplyClip();
        if (thumbnail != null) UpdateThumbnail();
        if (shadow != null) shadow.RefreshShadow();
    }
    /// Clips the form background and input region; DWM content has its own explicit rounded mask.
    private void ApplyClip() {
        if (Width > 0 && Height > 0) {
            using (var shape = OperitPreviewShadow.Rounded(new RectangleF(0, 0, Width, Height), CornerRadius)) {
                var previous = Region; Region = new Region(shape); if (previous != null) previous.Dispose();
            }
        }
    }
    /// Rebuilds both rounded surfaces when dragging crosses monitors with different DPI.
    protected override void WndProc(ref Message message) {
        base.WndProc(ref message);
        if (message.Msg == 0x02e0) { ApplyClip(); UpdateThumbnail(); if (shadow != null) shadow.RefreshShadow(); }
    }
    /// Moves the separate per-pixel shadow together with the borderless preview.
    protected override void OnLocationChanged(EventArgs e) {
        base.OnLocationChanged(e); if (shadow != null) shadow.Follow();
    }
    /// Starts a local drag without forwarding the user's click to the source application.
    protected override void OnMouseDown(MouseEventArgs e) {
        base.OnMouseDown(e);
        if (e.Button == MouseButtons.Left) { dragging = true; dragStart = MousePosition; dragOrigin = Location; Capture = true; }
    }
    /// Drags the preview using screen deltas without resizing or activating its source.
    protected override void OnMouseMove(MouseEventArgs e) {
        base.OnMouseMove(e);
        if (dragging) Location = new Point(dragOrigin.X + MousePosition.X - dragStart.X, dragOrigin.Y + MousePosition.Y - dragStart.Y);
    }
    /// Releases local drag capture after the left button is released.
    protected override void OnMouseUp(MouseEventArgs e) {
        base.OnMouseUp(e); if (e.Button == MouseButtons.Left) { dragging = false; Capture = false; }
    }
    /// Releases only preview resources when the owner disconnects or the user closes the preview.
    protected override void OnFormClosed(System.Windows.Forms.FormClosedEventArgs e) {
        lifetime.Stop(); lifetime.Dispose();
        if (shadow != null) { shadow.Close(); shadow.Dispose(); shadow = null; }
        actions.Dispose();
        if (ownsSource && OperitUiInput.IsWindow(source)) OperitUiInput.RemoveProp(source, "Operit.Automation.Hosted");
        if (thumbnail != null) { thumbnail.Dispose(); thumbnail = null; }
        if (openOriginal && OperitUiInput.IsWindow(source)) {
            OperitUiInput.ShowWindow(source, maximizeOriginal ? 3 : 9);
            OperitUiInput.SetForegroundWindow(source);
        }
        base.OnFormClosed(e);
    }
}

/// Masks the live compositor content explicitly because DWM thumbnails ignore the destination HWND region.
public sealed class OperitRoundedThumbnail : IDisposable {
    [StructLayout(LayoutKind.Sequential)] private struct RECT { public int left, top, right, bottom; }
    [StructLayout(LayoutKind.Sequential)] private struct PROPS {
        public uint flags; public RECT destination, source; public byte opacity;
        [MarshalAs(UnmanagedType.Bool)] public bool visible;
        [MarshalAs(UnmanagedType.Bool)] public bool clientOnly;
    }
    private sealed class Slice { public Rectangle bounds; public byte opacity; }
    [DllImport("dwmapi.dll")] private static extern int DwmRegisterThumbnail(IntPtr destination, IntPtr source, out IntPtr thumbnail);
    [DllImport("dwmapi.dll")] private static extern int DwmUpdateThumbnailProperties(IntPtr thumbnail, ref PROPS properties);
    [DllImport("dwmapi.dll")] private static extern int DwmUnregisterThumbnail(IntPtr thumbnail);
    private readonly IntPtr window, source;
    private readonly System.Collections.Generic.List<IntPtr> thumbnails = new System.Collections.Generic.List<IntPtr>();
    private Rectangle destination;
    private System.Drawing.Size sourceSize, canvas;
    private float radius;
    /// Binds every masked rectangle to the same live source surface.
    public OperitRoundedThumbnail(IntPtr window, IntPtr source) { this.window = window; this.source = source; }
    /// Preserves native failure details and leaves capture cleanup to the owning preview.
    private static void Check(int result) { if (result < 0) Marshal.ThrowExceptionForHR(result); }
    /// Measures edge coverage in the outer card coordinate space with sixteen subpixel samples.
    private static byte Coverage(int x, int y, System.Drawing.Size canvas, float radius) {
        if ((x >= radius && x + 1 <= canvas.Width - radius) || (y >= radius && y + 1 <= canvas.Height - radius)) return 255;
        int covered = 0;
        for (int sy = 0; sy < 4; sy++) for (int sx = 0; sx < 4; sx++) {
            double px = x + (sx + 0.5) / 4, py = y + (sy + 0.5) / 4;
            double dx = Math.Max(0, Math.Max(radius - px, px - (canvas.Width - radius)));
            double dy = Math.Max(0, Math.Max(radius - py, py - (canvas.Height - radius)));
            if (dx * dx + dy * dy <= radius * radius) covered++;
        }
        return (byte)((covered * 255 + 8) / 16);
    }
    /// Coalesces adjacent rows with identical coverage to keep the live compositor graph small.
    private static System.Collections.Generic.List<Slice> Mask(Rectangle destination, System.Drawing.Size canvas, float radius) {
        var slices = new System.Collections.Generic.List<Slice>();
        var previous = new System.Collections.Generic.Dictionary<Tuple<int, int, byte>, Slice>();
        for (int y = destination.Top; y < destination.Bottom; y++) {
            for (int left = destination.Left; left < destination.Right;) {
                byte opacity = Coverage(left, y, canvas, radius);
                int right = left + 1;
                while (right < destination.Right && Coverage(right, y, canvas, radius) == opacity) right++;
                if (opacity != 0) {
                    var key = Tuple.Create(left, right, opacity);
                    Slice slice;
                    if (previous.TryGetValue(key, out slice) && slice.bounds.Bottom == y) slice.bounds.Height++;
                    else {
                        slice = new Slice { bounds = new Rectangle(left, y, right - left, 1), opacity = opacity };
                        slices.Add(slice); previous[key] = slice;
                    }
                }
                left = right;
            }
        }
        return slices;
    }
    /// Rebuilds only when geometry changes; each DWM rectangle remains live without frame polling or readback.
    public void Update(Rectangle destination, System.Drawing.Size sourceSize, System.Drawing.Size canvas, float radius) {
        if (this.destination == destination && this.sourceSize == sourceSize && this.canvas == canvas && this.radius == radius) return;
        Dispose();
        foreach (var slice in Mask(destination, canvas, radius)) {
            var bounds = slice.bounds;
            var crop = new RECT {
                left = (bounds.Left - destination.Left) * sourceSize.Width / destination.Width,
                top = (bounds.Top - destination.Top) * sourceSize.Height / destination.Height,
                right = Math.Min(sourceSize.Width, (int)Math.Ceiling((double)(bounds.Right - destination.Left) * sourceSize.Width / destination.Width)),
                bottom = Math.Min(sourceSize.Height, (int)Math.Ceiling((double)(bounds.Bottom - destination.Top) * sourceSize.Height / destination.Height))
            };
            IntPtr thumbnail; Check(DwmRegisterThumbnail(window, source, out thumbnail)); thumbnails.Add(thumbnail);
            var properties = new PROPS { flags = 31, source = crop, opacity = slice.opacity, visible = true, clientOnly = true,
                destination = new RECT { left = bounds.Left, top = bounds.Top, right = bounds.Right, bottom = bounds.Bottom } };
            Check(DwmUpdateThumbnailProperties(thumbnail, ref properties));
        }
        this.destination = destination; this.sourceSize = sourceSize; this.canvas = canvas; this.radius = radius;
    }
    /// Releases every native relationship before the preview HWND is destroyed.
    public void Dispose() {
        foreach (var thumbnail in thumbnails) DwmUnregisterThumbnail(thumbnail);
        thumbnails.Clear(); destination = Rectangle.Empty;
    }
}

/// Draws a soft native per-pixel shadow without a title bar, resize border or extra input surface.
public sealed class OperitPreviewShadow : Form {
    [StructLayout(LayoutKind.Sequential)] private struct POINT { public int x, y; }
    [StructLayout(LayoutKind.Sequential)] private struct SIZE { public int width, height; }
    [StructLayout(LayoutKind.Sequential, Pack = 1)] private struct BLEND { public byte operation, flags, alpha, format; }
    [DllImport("user32.dll")] private static extern IntPtr GetDC(IntPtr window);
    [DllImport("user32.dll")] private static extern int ReleaseDC(IntPtr window, IntPtr device);
    [DllImport("gdi32.dll")] private static extern IntPtr CreateCompatibleDC(IntPtr device);
    [DllImport("gdi32.dll")] private static extern bool DeleteDC(IntPtr device);
    [DllImport("gdi32.dll")] private static extern IntPtr SelectObject(IntPtr device, IntPtr value);
    [DllImport("gdi32.dll")] private static extern bool DeleteObject(IntPtr value);
    [DllImport("user32.dll", SetLastError = true)] private static extern bool UpdateLayeredWindow(IntPtr window, IntPtr device,
        ref POINT position, ref SIZE size, IntPtr source, ref POINT origin, uint color, ref BLEND blend, uint flags);
    private readonly OperitWindowPreview card;
    private int padding;
    protected override bool ShowWithoutActivation { get { return true; } }
    /// Keeps decoration completely outside native input and task-switcher enumeration.
    protected override CreateParams CreateParams {
        get { var value = base.CreateParams; value.ExStyle |= 0x080800A0; return value; }
    }
    /// Attaches decoration to a single card and excludes it from automation targets.
    public OperitPreviewShadow(OperitWindowPreview owner) {
        card = owner; FormBorderStyle = FormBorderStyle.None; ShowInTaskbar = false; TopMost = true;
        StartPosition = FormStartPosition.Manual;
        OperitUiInput.SetProp(Handle, "Operit.Automation.Preview", new IntPtr(1));
    }
    /// Creates the same rounded card silhouette for native clipping and its soft shadow.
    public static GraphicsPath Rounded(RectangleF rect, float radius) {
        float diameter = Math.Min(radius * 2, Math.Min(rect.Width, rect.Height));
        var path = new GraphicsPath();
        path.AddArc(rect.Left, rect.Top, diameter, diameter, 180, 90);
        path.AddArc(rect.Right - diameter, rect.Top, diameter, diameter, 270, 90);
        path.AddArc(rect.Right - diameter, rect.Bottom - diameter, diameter, diameter, 0, 90);
        path.AddArc(rect.Left, rect.Bottom - diameter, diameter, diameter, 90, 90); path.CloseFigure(); return path;
    }
    /// Moves the cached shadow without allocating a new image on each pointer movement.
    public void Follow() { Location = new Point(card.Left - padding, card.Top - padding); }
    /// Uploads premultiplied decoration only after preview size changes.
    public void RefreshShadow() {
        padding = (int)Math.Ceiling(18 * card.DisplayScale);
        Follow(); Size = new System.Drawing.Size(card.Width + padding * 2, card.Height + padding * 2);
        using (var bitmap = new Bitmap(Width, Height, PixelFormat.Format32bppPArgb)) {
            using (var graphics = Graphics.FromImage(bitmap)) {
                graphics.SmoothingMode = SmoothingMode.AntiAlias;
                for (int step = 12; step >= 1; step--) {
                    float spread = step * card.DisplayScale;
                    using (var path = Rounded(new RectangleF(padding - spread, padding - spread + 2 * card.DisplayScale, card.Width + spread * 2, card.Height + spread * 2), card.CornerRadius + spread))
                    using (var brush = new SolidBrush(Color.FromArgb(2, 0, 0, 0))) graphics.FillPath(brush, path);
                }
                graphics.CompositingMode = CompositingMode.SourceCopy;
                using (var path = Rounded(new RectangleF(padding, padding, card.Width, card.Height), card.CornerRadius))
                using (var brush = new SolidBrush(Color.FromArgb(0, 0, 0, 0))) graphics.FillPath(brush, path);
            }
            var screen = GetDC(IntPtr.Zero); var memory = CreateCompatibleDC(screen);
            var native = bitmap.GetHbitmap(Color.FromArgb(0)); var previous = SelectObject(memory, native);
            try {
                var position = new POINT { x = Left, y = Top }; var size = new SIZE { width = Width, height = Height };
                var origin = new POINT(); var blend = new BLEND { alpha = 255, format = 1 };
                if (!UpdateLayeredWindow(Handle, screen, ref position, ref size, memory, ref origin, 0, ref blend, 2))
                    throw new InvalidOperationException("Windows could not render the preview shadow");
            } finally { SelectObject(memory, previous); DeleteObject(native); DeleteDC(memory); ReleaseDC(IntPtr.Zero, screen); }
        }
    }
}
'@
if ([OperitUiInput]::SetThreadDpiAwarenessContext([IntPtr](-4)) -eq [IntPtr]::Zero) {
    throw 'Windows could not enable physical desktop coordinates for UI automation'
}

# Executes one explicit request without terminating a persistent provider.
function Invoke-UiRequest($request) {
$params = $request.parameters
if ($request.operation -eq 'list_displays') {
    $displays = @([System.Windows.Forms.Screen]::AllScreens | ForEach-Object { @{
        displayId = $_.DeviceName; title = $_.DeviceName; width = $_.Bounds.Width; height = $_.Bounds.Height; isPrimary = $_.Primary
    } })
    return (ConvertTo-Json -InputObject @{ displays = $displays } -Depth 4 -Compress)
}
if ($request.operation -eq 'surface_capabilities') {
    return '{"maxFps":120,"physicalKeyboard":true,"systemKeys":["ENTER","SPACE","TAB","ESCAPE","BACKSPACE","DELETE","HOME","END","LEFT","UP","RIGHT","DOWN"],"textMode":"insert"}'
}
if ($request.operation -eq 'capture_surface' -or $request.operation -eq 'interact_surface') {
    $identity = $params.target_window_id
    $displayId = if ($null -ne $identity -and ([string]$identity).StartsWith('display:', [StringComparison]::Ordinal)) { ([string]$identity).Substring(8) } else { $null }
    $target = if ($null -eq $identity -or $null -ne $displayId) { [IntPtr]::Zero } else { [IntPtr]([long]::Parse([string]$identity)) }
    if ($null -ne $displayId) { $null = [OperitUiInput]::DisplayFrame($displayId) }
    if ($target -ne [IntPtr]::Zero -and (![OperitUiInput]::IsWindow($target) -or [OperitUiInput]::IsIconic($target))) { throw 'The requested window is unavailable or minimized' }
    if ($request.operation -eq 'capture_surface') { return [OperitUiInput]::SurfaceFrame($target, $params.max_width, $params.quality, $displayId) }
    [OperitUiInput]::ValidateSurfaceWindow($target)
    foreach ($event in $params.inputs) {
        switch ($event.type) {
            'pointer' { [OperitUiInput]::SurfacePointer($target, $event.x, $event.y, $event.phase, $event.button, $displayId) }
            'key' { [OperitUiInput]::SurfaceKey($target, $event.usage, $event.down) }
            'scroll' { [OperitUiInput]::SurfaceScroll($target, $event.x, $event.y, $event.dx, $event.dy, $displayId) }
            'text' { [OperitUiInput]::SurfaceText($target, $event.text) }
            'release' { [OperitUiInput]::ReleaseSurfaceInput() }
            'action' {
                $actionParams = $event.action.parameters
                if ($target -ne [IntPtr]::Zero) { $actionParams | Add-Member window_id ([string]$params.target_window_id); $actionParams | Add-Member hosted_window $true }
                $null = Invoke-UiRequest ([pscustomobject]@{operation=$event.action.operation;parameters=$actionParams})
            }
            default { throw 'Unknown device surface input' }
        }
    }
    return '{}'
}

# Describes a native window without collecting its accessibility subtree.
function Read-Window([IntPtr]$handle, $names) {
    [uint32]$processId = 0
    $null = [OperitUiInput]::GetWindowThreadProcessId($handle, [ref]$processId)
    if (!$names.ContainsKey([int]$processId)) { return }
    return @{
        windowId = $handle.ToInt64().ToString(); title = [OperitUiInput]::Title($handle)
        packageName = $names[[int]$processId]; bounds = [OperitUiInput]::VisualBounds($handle)
        inputBounds = [OperitUiInput]::PreviewInputBounds($handle)
        isActive = $handle -eq [OperitUiInput]::GetForegroundWindow()
        isFocused = $handle -eq [OperitUiInput]::GetForegroundWindow()
        isMinimized = [OperitUiInput]::IsIconic($handle)
    }
}

if ($request.operation -eq 'list_windows') {
    $names = [OperitUiInput]::ProcessNames()
    $windows = @([OperitUiInput]::Windows() | Where-Object { [OperitUiInput]::GetProp($_, 'Operit.Automation.Preview') -eq [IntPtr]::Zero } | ForEach-Object { Read-Window $_ $names })
    ConvertTo-Json -InputObject $windows -Depth 5 -Compress
    return
}
$selected = $null -ne $params.window_id
$desktop = [System.Windows.Forms.SystemInformation]::VirtualScreen
if ($request.operation -eq 'capture_screenshot' -and !$selected) {
    $bitmap = [System.Drawing.Bitmap]::new($desktop.Width, $desktop.Height)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $stream = [System.IO.MemoryStream]::new()
    try {
        $graphics.CopyFromScreen($desktop.Left, $desktop.Top, 0, 0, $desktop.Size)
        $bitmap.Save($stream, [System.Drawing.Imaging.ImageFormat]::Png)
        @{ pngBase64 = [Convert]::ToBase64String($stream.ToArray()) } | ConvertTo-Json -Compress
    } finally { $stream.Dispose(); $graphics.Dispose(); $bitmap.Dispose() }
    return
}
$handle = if ($null -ne $params.window_id) { [IntPtr]([long]::Parse([string]$params.window_id)) } else { [OperitUiInput]::GetForegroundWindow() }
if ($handle -eq [IntPtr]::Zero -or ![OperitUiInput]::IsWindow($handle)) { throw 'The selected window no longer exists' }
if ($request.operation -eq 'preview_window') {
    [Windows.Forms.Application]::Run([OperitWindowPreview]::new($handle))
    return
}
if ($request.operation -eq 'focus_window') {
    if ($params.hosted_window) {
        if ([OperitUiInput]::IsIconic($handle)) { $null = [OperitUiInput]::ShowWindow($handle, 4) }
        '{}'
        return
    }
    if ([OperitUiInput]::IsIconic($handle)) { $null = [OperitUiInput]::ShowWindow($handle, 9) }
    $null = [OperitUiInput]::SetForegroundWindow($handle)
    if ([OperitUiInput]::GetForegroundWindow() -ne $handle) { throw 'Windows denied foreground activation of the selected window' }
    '{}'
    return
}
if ($selected -and [OperitUiInput]::IsIconic($handle)) { throw 'Focus the minimized window before inspecting or operating it' }
$frame = [OperitUiInput]::Frame($handle)
$originX = if ($selected) { $frame[0] } else { $desktop.Left }
$originY = if ($selected) { $frame[1] } else { $desktop.Top }
if ($request.operation -eq 'capture_screenshot') {
    if ($frame[2] -le 0 -or $frame[3] -le 0) { throw 'The selected window has no drawable surface' }
    $bitmap = [System.Drawing.Bitmap]::new($frame[2], $frame[3])
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $stream = [System.IO.MemoryStream]::new()
    try {
        $device = $graphics.GetHdc()
        try {
            if (![OperitUiInput]::PrintWindow($handle, $device, 2)) { throw 'Windows could not capture the selected window' }
        } finally { $graphics.ReleaseHdc($device) }
        $bitmap.Save($stream, [System.Drawing.Imaging.ImageFormat]::Png)
        @{ pngBase64 = [Convert]::ToBase64String($stream.ToArray()) } | ConvertTo-Json -Compress
    } finally { $stream.Dispose(); $graphics.Dispose(); $bitmap.Dispose() }
    return
}
if ($request.operation -eq 'get_page_info' -or ($request.operation -eq 'tap' -and $params.hosted_window) -or
    ($request.operation -eq 'set_input_text' -and $null -ne $params.resource_id)) {
    $root = [System.Windows.Automation.AutomationElement]::FromHandle($handle)
    if ($null -eq $root) { throw 'The selected window has no accessible root' }
}
if ($selected -and !$params.hosted_window -and $request.operation -ne 'get_page_info' -and [OperitUiInput]::GetForegroundWindow() -ne $handle) { throw 'Focus the selected window before sending input' }

# Sends an absolute-position mouse button transition in desktop pixel coordinates.
function Send-Mouse([int]$x, [int]$y, [uint32]$flags) {
    if ($params.hosted_window) { [OperitUiInput]::WindowMouse($handle, $x, $y, $flags); return }
    if ($selected -and ($x -lt 0 -or $y -lt 0 -or $x -ge $frame[2] -or $y -ge $frame[3])) { throw 'Input coordinate is outside the selected window' }
    if (![OperitUiInput]::SetCursorPos(($x + $originX), ($y + $originY))) { throw 'SetCursorPos failed' }
    if ($flags -ne 1) { [OperitUiInput]::Mouse($flags) }
}

switch ($request.operation) {
    'get_page_info' {
        $node = [OperitUiTree]::Read($root, $originX, $originY)
        $name = [OperitUiInput]::ProcessNames()[$root.Current.ProcessId]
        if (!$name) { throw 'The selected process no longer exists' }
        $page = @{ windowId = $handle.ToInt64().ToString(); packageName = $name; activityName = $root.Current.Name; scope = $(if ($selected) { 'window' } else { 'desktop' }); truncated = $false } | ConvertTo-Json -Compress
        $page.Substring(0, $page.Length - 1) + ',"uiElements":' + $node + '}'
        return
    }
    'tap' {
        if ($params.hosted_window) { [OperitUiTree]::Tap($root, $handle, $params.x, $params.y, $originX, $originY) }
        else { Send-Mouse $params.x $params.y 2; Send-Mouse $params.x $params.y 4 }
    }
    'long_press' { Send-Mouse $params.x $params.y 2; try { Start-Sleep -Milliseconds 600 } finally { Send-Mouse $params.x $params.y 4 } }
    'scroll' {
        $x = [int][Math]::Floor($frame[2] / 2)
        $y = [int][Math]::Floor($frame[3] / 2)
        if ($null -ne $params.x -or $null -ne $params.y) {
            if ($null -eq $params.x -or $null -eq $params.y) { throw 'Scroll requires both coordinates' }
            $x = [int]$params.x + $originX - $frame[0]
            $y = [int]$params.y + $originY - $frame[1]
        }
        $dx = 0; $dy = 0
        switch ($params.direction) {
            'down' { $dy = 360 }
            'up' { $dy = -360 }
            'right' { $dx = 360 }
            'left' { $dx = -360 }
            default { throw 'Invalid scroll direction' }
        }
        [OperitUiInput]::Scroll($handle, $x, $y, $dx, $dy)
    }
    'swipe' {
        Send-Mouse $params.start_x $params.start_y 2
        try {
            for ($step = 1; $step -le 30; $step++) {
                Send-Mouse ($params.start_x + ($params.end_x - $params.start_x) * $step / 30) ($params.start_y + ($params.end_y - $params.start_y) * $step / 30) 1
                Start-Sleep -Milliseconds ([int]($params.duration / 30))
            }
        } finally { Send-Mouse $params.end_x $params.end_y 4 }
    }
    'set_input_text' {
        if ($null -ne $params.resource_id) {
            $condition = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::AutomationIdProperty, [string]$params.resource_id)
            $matches = $root.FindAll([System.Windows.Automation.TreeScope]::Subtree, $condition)
            if ($matches.Count -ne 1) { throw 'Select one unique input resource ID' }
            $element = $matches.Item(0)
        } elseif ($params.hosted_window) { $element = [System.Windows.Automation.AutomationElement]::FromHandle([OperitUiInput]::FocusedWindow($handle)) }
        else { $element = [System.Windows.Automation.AutomationElement]::FocusedElement }
        if ($null -eq $element) { throw 'No matching editable element' }
        $pattern = $element.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
        $pattern.SetValue([string]$params.text)
    }
    'press_key' {
        $keys = @{ ENTER = 0x0D; SPACE = 0x20; TAB = 0x09; ESCAPE = 0x1B; BACKSPACE = 0x08; DELETE = 0x2E; HOME = 0x24; END = 0x23; UP = 0x26; DOWN = 0x28; LEFT = 0x25; RIGHT = 0x27 }
        $key = $keys[[string]$params.key_code]
        if ($null -eq $key) { throw 'Unsupported key; use ENTER, SPACE, TAB, ESCAPE, BACKSPACE, DELETE, HOME, END, UP, DOWN, LEFT, RIGHT' }
        if ($params.hosted_window) { [OperitUiInput]::WindowKey($handle, $key) }
        else { [OperitUiInput]::Key($key) }
    }
    default { throw "Unknown UI operation: $($request.operation)" }
}
'{}'

}

# Keeps native libraries loaded while each frame and input batch retains an explicit target.
$request = [Console]::In.ReadLine() | ConvertFrom-Json
if ($request.operation -eq 'surface_worker') {
    while ($null -ne ($line = [Console]::In.ReadLine())) {
        try {
            $result = Invoke-UiRequest ($line | ConvertFrom-Json)
            # The provider already emits compact JSON. Preserve arrays and arbitrary UI tree depth.
            if ($result -isnot [string]) { throw 'Expected one JSON response from the UI provider' }
            [Console]::Out.WriteLine('{"result":' + $result + '}')
        } catch {
            $failure = $_.Exception.GetBaseException().Message
            [OperitUiInput]::ReleaseSurfaceInput()
            @{ error = $failure } | ConvertTo-Json -Compress
        }
        [Console]::Out.Flush()
    }
    [OperitUiInput]::ReleaseSurfaceInput()
} else { Invoke-UiRequest $request }
