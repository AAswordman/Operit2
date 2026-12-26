using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Text;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Automation;
using System.Windows.Forms;

/// Implements the shared line protocol for one-shot calls, persistent workers and previews.
public static partial class OperitUiInput {
    private static readonly JavaScriptSerializer wire = new JavaScriptSerializer { MaxJsonLength = 32 * 1024 * 1024 };
    private static readonly Dictionary<string, ushort> keys = new Dictionary<string, ushort>(StringComparer.OrdinalIgnoreCase) {
        {"ENTER",13}, {"SPACE",32}, {"TAB",9}, {"ESCAPE",27}, {"BACKSPACE",8}, {"DELETE",46}, {"HOME",36},
        {"END",35}, {"LEFT",37}, {"UP",38}, {"RIGHT",39}, {"DOWN",40}
    };

    public sealed class Request {
        public string operation { get; set; }
        public Parameters parameters { get; set; }
    }

    public sealed class Parameters {
        public string window_id { get; set; }
        public bool hosted_window { get; set; }
        public string target_window_id { get; set; }
        public int max_width { get; set; }
        public long quality { get; set; }
        public SurfaceEvent[] inputs { get; set; }
        public string direction { get; set; }
        public double? x { get; set; }
        public double? y { get; set; }
        public double start_x { get; set; }
        public double start_y { get; set; }
        public double end_x { get; set; }
        public double end_y { get; set; }
        public int duration { get; set; }
        public string resource_id { get; set; }
        public string text { get; set; }
        public string key_code { get; set; }
    }

    public sealed class SurfaceEvent {
        public string type { get; set; }
        public double x { get; set; }
        public double y { get; set; }
        public double dx { get; set; }
        public double dy { get; set; }
        public string phase { get; set; }
        public int button { get; set; }
        public int usage { get; set; }
        public bool down { get; set; }
        public string text { get; set; }
        public Request action { get; set; }
    }

    /// Enumerates native metadata without asking another application's accessibility provider.
    private static string ListWindows() {
        var names = ProcessNames();
        var windows = new List<object>();
        var active = GetForegroundWindow();
        var handles = new List<IntPtr>();
        var previews = Previews(handles);
        foreach (var window in handles) {
            IntPtr preview;
            if (!previews.TryGetValue(window, out preview) && !IsWindowVisible(window)) continue;
            uint pid;
            string name;
            GetWindowThreadProcessId(window, out pid);
            if (!names.TryGetValue((int)pid, out name)) continue;
            try {
                windows.Add(new {
                    windowId = window.ToInt64().ToString(), title = Title(window), packageName = name,
                    bounds = VisualBounds(window, preview), inputBounds = PreviewInputBounds(window, preview),
                    isActive = window == active, isFocused = window == active,
                    isMinimized = IsIconic(window)
                });
            } catch (InvalidOperationException) {
                // A closed window is no longer part of this enumeration.
                if (IsWindow(window)) throw;
            }
        }
        return wire.Serialize(windows);
    }

    /// Uses the complete virtual desktop only when no target was supplied.
    private static string Screenshot(IntPtr window, int[] frame) {
        using (var bitmap = new Bitmap(frame[2], frame[3]))
        using (var stream = new MemoryStream()) {
            CapturePixels(window, frame, bitmap);
            bitmap.Save(stream, ImageFormat.Png);
            return "{\"pngBase64\":\"" + Convert.ToBase64String(stream.ToArray()) + "\"}";
        }
    }

    /// Binds every event in a device batch to its explicit surface.
    private static async Task<string> Surface(string operation, Parameters p) {
        var id = p.target_window_id;
        var display = id != null && id.StartsWith("display:", StringComparison.Ordinal) ? id.Substring(8) : null;
        var target = IntPtr.Zero;
        if (display != null) {
            if (display.Length == 0) throw new ArgumentException("Missing display identity");
            DisplayFrame(display);
        } else if (id != null) {
            target = SelectedWindow(id);
            if (IsIconic(target)) throw new InvalidOperationException("The requested window is minimized");
        }
        if (operation == "capture_surface") return SurfaceFrame(target, p.max_width, p.quality, display);
        ValidateSurfaceWindow(target);
        foreach (var e in p.inputs) {
            switch (e.type) {
                case "pointer": SurfacePointer(target, Convert.ToInt32(e.x), Convert.ToInt32(e.y), e.phase, e.button, display); break;
                case "key": SurfaceKey(target, e.usage, e.down); break;
                case "scroll": SurfaceScroll(target, Convert.ToInt32(e.x), Convert.ToInt32(e.y), Convert.ToInt32(e.dx), Convert.ToInt32(e.dy), display); break;
                case "text": SurfaceText(target, e.text); break;
                case "release": ReleaseSurfaceInput(); break;
                case "action":
                    if (target != IntPtr.Zero) {
                        e.action.parameters.window_id = id;
                        e.action.parameters.hosted_window = true;
                    }
                    await WindowAction(e.action.operation, e.action.parameters);
                    break;
                default: throw new ArgumentException("Unknown device surface input");
            }
        }
        return "{}";
    }

    /// Rejects invalid explicit targets before attempting any desktop input or capture.
    private static IntPtr SelectedWindow(string id) {
        var window = id == null ? GetForegroundWindow() : new IntPtr(Int64.Parse(id));
        if (window == IntPtr.Zero || !IsWindow(window))
            throw new InvalidOperationException("The selected window is unavailable or no longer exists");
        return window;
    }

    /// Resolve focus inside the selected UIA tree. Virtual editors can share their container HWND.
    private static Action<string> WritableField(IntPtr window, Parameters p) {
        Condition condition;
        if (p.resource_id != null) {
            if (String.IsNullOrWhiteSpace(p.resource_id))
                throw new InvalidOperationException("Missing input resource ID");
            condition = new PropertyCondition(AutomationElement.AutomationIdProperty, p.resource_id);
        } else {
            condition = new PropertyCondition(AutomationElement.HasKeyboardFocusProperty, true);
            if (p.hosted_window) {
                var focus = FocusedWindow(window);
                if (focus != window)
                    condition = new OrCondition(condition, new AndCondition(
                        new PropertyCondition(AutomationElement.NativeWindowHandleProperty, focus.ToInt32()),
                        new PropertyCondition(AutomationElement.ControlTypeProperty, ControlType.Edit)));
            }
            condition = new AndCondition(condition,
                new PropertyCondition(AutomationElement.IsKeyboardFocusableProperty, true),
                new PropertyCondition(AutomationElement.IsValuePatternAvailableProperty, true),
                new PropertyCondition(ValuePattern.IsReadOnlyProperty, false));
        }
        var root = AutomationElement.FromHandle(window);
        if (root == null) throw new ElementNotAvailableException();
        var matches = root.FindAll(TreeScope.Subtree, condition);
        if (matches.Count != 1) throw new InvalidOperationException("Select one unique input field");
        var element = matches[0];
        object pattern;
        if (!element.Current.IsEnabled || !element.TryGetCurrentPattern(ValuePattern.Pattern, out pattern) ||
            ((ValuePattern)pattern).Current.IsReadOnly)
            throw new InvalidOperationException("The selected control has no writable value");
        if (!p.hosted_window) return ((ValuePattern)pattern).SetValue;

        // Bind the exact observed control to a client that never requests foreground focus.
        var ui = (UIAutomationClient.IUIAutomation2)new UIAutomationClient.CUIAutomation8();
        ui.AutoSetFocus = 0;
        var id = ui.CreatePropertyCondition(AutomationElement.RuntimeIdProperty.Id, element.GetRuntimeId());
        var target = ui.ElementFromHandle(window).FindFirst(UIAutomationClient.TreeScope.TreeScope_Subtree, id);
        if (target == null) throw new ElementNotAvailableException();

        // Accessibility proxies may activate their HWND through ValuePattern even with AutoSetFocus off.
        const int UIA_LegacyIAccessiblePatternId = 10018;
        var accessible = target.GetCurrentPattern(UIA_LegacyIAccessiblePatternId)
            as UIAutomationClient.IUIAutomationLegacyIAccessiblePattern;
        if (accessible != null) return accessible.SetValue;
        var value = target.GetCurrentPattern(ValuePattern.Pattern.Id) as UIAutomationClient.IUIAutomationValuePattern;
        if (value == null || value.CurrentIsReadOnly != 0)
            throw new InvalidOperationException("The input field is no longer writable");
        return value.SetValue;
    }

    /// Only failures before SetValue prove that no input was sent.
    private static void SetText(IntPtr window, Parameters p) {
        Action<string> field;
        try { field = WritableField(window, p); }
        catch (ElementNotAvailableException) {
            throw new InvalidOperationException("UI_TARGET_NOT_FOUND: The input field disappeared");
        }
        catch (InvalidOperationException error) {
            throw new InvalidOperationException("UI_INPUT_REJECTED: " + error.Message);
        }
        catch (System.Runtime.InteropServices.COMException error) {
            throw new InvalidOperationException("UI_INPUT_REJECTED: " + error.Message);
        }
        field(p.text);
    }

    /// Delivers a gesture in physical pixels, releasing its button on completion or error.
    private static async Task Gesture(string operation, Parameters p, IntPtr window, int[] frame, int ox, int oy) {
        Action<double, double, uint> send = (px, py, flags) => {
            int x = Convert.ToInt32(px), y = Convert.ToInt32(py);
            if (p.hosted_window) { WindowMouse(window, x, y, flags); return; }
            if (p.window_id != null && (x < 0 || y < 0 || x >= frame[2] || y >= frame[3]))
                throw new ArgumentOutOfRangeException("Input coordinate is outside the selected window");
            if (!SetCursorPos(x + ox, y + oy)) throw new InvalidOperationException("SetCursorPos failed");
            if (flags != 1) Mouse(flags);
        };
        bool swipe = operation == "swipe";
        send(swipe ? p.start_x : p.x.Value, swipe ? p.start_y : p.y.Value, 2);
        try {
            if (operation == "long_press") await Task.Delay(600);
            if (swipe) for (int step = 1; step <= 30; step++) {
                send(p.start_x + (p.end_x - p.start_x) * step / 30, p.start_y + (p.end_y - p.start_y) * step / 30, 1);
                await Task.Delay(Convert.ToInt32(p.duration / 30.0));
            }
        } finally {
            send(swipe ? p.end_x : p.x.Value, swipe ? p.end_y : p.y.Value, 4);
        }
    }

    /// Keeps hosted actions local to the selected HWND without activating the source.
    private static async Task<string> WindowAction(string operation, Parameters p) {
        var selected = p.window_id != null;
        var desktop = SystemInformation.VirtualScreen;
        if (operation == "capture_screenshot" && !selected)
            return Screenshot(IntPtr.Zero, new[] {desktop.Left, desktop.Top, desktop.Width, desktop.Height});
        var window = SelectedWindow(p.window_id);
        if (operation == "focus_window") {
            if (IsIconic(window)) ShowWindow(window, p.hosted_window ? 4 : 9);
            if (!p.hosted_window) {
                SetForegroundWindow(window);
                if (GetForegroundWindow() != window) throw new InvalidOperationException("Windows denied foreground activation of the selected window");
            }
            return "{}";
        }
        if (selected && IsIconic(window)) throw new InvalidOperationException("Focus the minimized window before inspecting or operating it");
        var frame = Frame(window);
        int ox = selected ? frame[0] : desktop.Left, oy = selected ? frame[1] : desktop.Top;
        if (operation == "capture_screenshot") return Screenshot(window, frame);
        if (operation == "get_page_info") return OperitUiTree.Read(window, ox, oy, selected);
        if (selected && !p.hosted_window && GetForegroundWindow() != window)
            throw new InvalidOperationException("Focus the selected window before sending input");
        switch (operation) {
            case "tap":
                if (p.hosted_window)
                    OperitUiTree.Tap(window, Convert.ToInt32(p.x.Value), Convert.ToInt32(p.y.Value), ox, oy);
                else await Gesture(operation, p, window, frame, ox, oy);
                break;
            case "scroll":
                if (p.x.HasValue != p.y.HasValue) throw new ArgumentException("Scroll requires both coordinates");
                int x = p.x.HasValue ? Convert.ToInt32(p.x.Value) + ox - frame[0] : frame[2] / 2;
                int y = p.y.HasValue ? Convert.ToInt32(p.y.Value) + oy - frame[1] : frame[3] / 2;
                switch (p.direction) {
                    case "down": Scroll(window, x, y, 0, 360); break;
                    case "up": Scroll(window, x, y, 0, -360); break;
                    case "right": Scroll(window, x, y, 360, 0); break;
                    case "left": Scroll(window, x, y, -360, 0); break;
                    default: throw new ArgumentException("Invalid scroll direction");
                }
                break;
            case "long_press":
            case "swipe": await Gesture(operation, p, window, frame, ox, oy); break;
            case "set_input_text": SetText(window, p); break;
            case "press_key":
                ushort key;
                if (!keys.TryGetValue(p.key_code, out key)) throw new ArgumentException("Unsupported key. Use " + String.Join(", ", keys.Keys));
                if (p.hosted_window) WindowKey(window, key);
                else Key(key);
                break;
            default: throw new ArgumentException("Unknown UI operation: " + operation);
        }
        return "{}";
    }

    /// Routes requests using the same operation names and result shapes as the other hosts.
    private static async Task<string> Invoke(Request request) {
        switch (request.operation) {
            case "list_windows": return ListWindows();
            case "list_displays":
                return wire.Serialize(new { displays = Array.ConvertAll(Screen.AllScreens, screen => new {
                    displayId = screen.DeviceName, title = screen.DeviceName, width = screen.Bounds.Width,
                    height = screen.Bounds.Height, isPrimary = screen.Primary
                }) });
            case "surface_capabilities":
                return wire.Serialize(new { maxFps = 120, physicalKeyboard = true, systemKeys = keys.Keys, textMode = "insert" });
            case "capture_surface":
            case "interact_surface": return await Surface(request.operation, request.parameters);
            default: return await WindowAction(request.operation, request.parameters);
        }
    }

    /// Preserves native exception identity even for localized provider errors.
    private static string Failure(string operation, Exception error) {
        var cause = error.GetBaseException();
        return String.Format("{0}: {1} [0x{2:X8}] {3}", operation, cause.GetType().Name, cause.HResult, cause.Message);
    }

    /// Publishes a single JSON readiness frame on the preview's lifetime pipe.
    public static void PreviewReply(object response) {
        Console.WriteLine(wire.Serialize(response));
    }

    /// Uses the same error frame before and after native form creation.
    public static void PreviewFailed(Exception error) {
        PreviewReply(new { ready = false, error = Failure("preview_window", error) });
    }

    /// Sends one complete response per line, releasing held input on failure.
    private static async Task Serve(StreamReader input) {
        string line;
        while ((line = await input.ReadLineAsync()) != null) {
            Request request = null;
            string response;
            try {
                request = wire.Deserialize<Request>(line);
                response = "{\"result\":" + await Invoke(request) + "}";
                if (Encoding.UTF8.GetByteCount(response) + 2 > wire.MaxJsonLength)
                    throw new InvalidDataException("Surface response exceeds limit");
            } catch (Exception error) {
                var message = Failure(request == null ? "request" : request.operation, error);
                ReleaseSurfaceInput();
                response = wire.Serialize(new { error = message });
            }
            Console.WriteLine(response);
        }
    }

    /// Starts exactly one lifetime on the STA message loop and preserves the buffered owner pipe.
    private static async void Start(object sender, EventArgs args) {
        Application.Idle -= Start;
        try {
            var input = new StreamReader(Console.OpenStandardInput(), Encoding.UTF8);
            var request = wire.Deserialize<Request>(await input.ReadLineAsync());
            if (request.operation == "preview_window") {
                try {
                    var preview = new OperitWindowPreview(SelectedWindow(request.parameters.window_id), input);
                    preview.FormClosed += (s, e) => Application.ExitThread();
                    preview.Show();
                    return;
                } catch (Exception error) { PreviewFailed(error); }
            } else {
                try {
                    if (request.operation == "surface_worker") await Serve(input);
                    else Console.WriteLine(await Invoke(request));
                } finally { ReleaseSurfaceInput(); }
            }
        } catch (Exception error) {
            Console.Error.WriteLine(error);
            Environment.ExitCode = 1;
        }
        Application.ExitThread();
    }

    /// Runs the precompiled provider with UTF-8 pipes, including when launched without a console.
    [STAThread]
    public static void Main() {
        Console.SetOut(new StreamWriter(Console.OpenStandardOutput(), new UTF8Encoding(false)) { AutoFlush = true });
        Console.SetError(new StreamWriter(Console.OpenStandardError(), new UTF8Encoding(false)) { AutoFlush = true });
        if (SetThreadDpiAwarenessContext(new IntPtr(-4)) == IntPtr.Zero)
            throw new InvalidOperationException("Windows could not enable physical desktop coordinates for UI automation");
        Application.Idle += Start;
        Application.Run();
    }
}
