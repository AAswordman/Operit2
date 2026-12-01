"""AT-SPI window discovery, exact X11 surfaces and desktop input."""
import json
import sys
import time
import pyatspi


def windows(excluded_pid=None):
    """Enumerate native accessibility windows with process-qualified identities."""
    desktop = pyatspi.Registry.getDesktop(0)
    for app in desktop:
        if app.get_process_id() == excluded_pid:
            continue
        for window in app:
            yield f"{app.get_process_id()}:{window.path}", app, window


def window_bounds(window):
    """Read screen bounds only when the accessible object exposes Component."""
    if "Component" not in window.get_interfaces():
        return None
    rect = window.queryComponent().getExtents(pyatspi.DESKTOP_COORDS)
    return f"[{rect.x},{rect.y}][{rect.x + rect.width},{rect.y + rect.height}]"


def describe_window(identity, app, window):
    """Describe one top-level accessible window without traversing its children."""
    state = window.getState()
    return {
        "windowId": identity, "title": window.name, "packageName": app.name,
        "bounds": window_bounds(window), "isActive": state.contains(pyatspi.STATE_ACTIVE),
        "isFocused": state.contains(pyatspi.STATE_ACTIVE),
        "isMinimized": state.contains(pyatspi.STATE_ICONIFIED),
    }


def selected_surface(identity):
    """Resolve an explicit native identity or the session's active window."""
    for window_id, app, window in windows():
        if (identity is not None and window_id == identity) or (identity is None and window.getState().contains(pyatspi.STATE_ACTIVE)):
            return window_id, app, window
    raise RuntimeError("The selected AT-SPI window is unavailable; enable accessibility and refresh list_windows")


def read_node(node, origin=(0, 0)):
    """Preserve every exposed descendant and its native role and states."""
    interfaces = node.get_interfaces()
    text = None
    if node.getRole() != pyatspi.ROLE_PASSWORD_TEXT:
        parts = [node.name] if node.name else []
        if "Text" in interfaces:
            content = node.queryText().getText(0, -1)
            if content and content != node.name:
                parts.append(content)
        text = "\n".join(parts) or None
    bounds = None
    if "Component" in interfaces:
        rect = node.queryComponent().getExtents(pyatspi.DESKTOP_COORDS)
        if rect.width > 0 and rect.height > 0:
            bounds = f"[{rect.x - origin[0]},{rect.y - origin[1]}][{rect.x + rect.width - origin[0]},{rect.y + rect.height - origin[1]}]"
    children = [read_node(child, origin) for child in node if child is not None]
    state = node.getState()
    return {
        "className": node.getRoleName(),
        "text": text,
        "contentDesc": node.description,
        "resourceId": str(node.path),
        "bounds": bounds,
        "isClickable": "Action" in interfaces and node.queryAction().nActions > 0,
        "properties": {
            "role": node.getRoleName(), "isEnabled": state.contains(pyatspi.STATE_ENABLED),
            "isFocused": state.contains(pyatspi.STATE_FOCUSED),
            "isFocusable": state.contains(pyatspi.STATE_FOCUSABLE),
            "isEditable": state.contains(pyatspi.STATE_EDITABLE),
            "isShowing": state.contains(pyatspi.STATE_SHOWING), "interfaces": list(interfaces),
        },
        "children": children,
    }


def find_inputs(node, resource_id, matches):
    """Collect matching editable nodes throughout the selected window."""
    selected = str(node.path) == resource_id if resource_id is not None else node.getState().contains(pyatspi.STATE_FOCUSED)
    if selected and "EditableText" in node.get_interfaces():
        matches.append(node)
    for child in node:
        if child is not None:
            find_inputs(child, resource_id, matches)


def pointer_action(node, x, y):
    """Resolve the deepest native click action at the selected source coordinate."""
    interfaces = node.get_interfaces()
    if "Component" not in interfaces:
        return None
    rect = node.queryComponent().getExtents(pyatspi.DESKTOP_COORDS)
    if not (rect.x <= x < rect.x + rect.width and rect.y <= y < rect.y + rect.height):
        return None
    for child in node:
        if child is not None:
            action = pointer_action(child, x, y)
            if action is not None:
                return action
    if "Action" in interfaces:
        actions = node.queryAction()
        for index in range(actions.nActions):
            if actions.getName(index).casefold() in ("click", "press", "activate"):
                if not node.getState().contains(pyatspi.STATE_ENABLED):
                    raise RuntimeError("The selected accessible control is disabled")
                return actions, index
    return None


def capture_surface(window):
    """Read the selected XComposite surface, including when another window covers it."""
    from window_surface import screenshot
    if window is None:
        return screenshot()
    rect = window.queryComponent().getExtents(pyatspi.DESKTOP_COORDS)
    return screenshot(window.get_process_id(), (rect.x, rect.y, rect.width, rect.height))


_surface_connection = None
_surface_capture = None
_surface_capture_id = None
_surface_keys = set()
_surface_buttons = set()


def insert_surface_text(target, text):
    """Insert Unicode at the focused AT-SPI caret without replacing the entire field."""
    _, _, window = selected_surface(target)
    matches = []
    find_inputs(window, None, matches)
    if len(matches) != 1:
        raise RuntimeError("Select one unique focused editable accessible element")
    field = matches[0]
    contents = field.queryText()
    editable = field.queryEditableText()
    selections = contents.getNSelections()
    if selections > 1:
        raise RuntimeError("Remote text insertion requires a single caret or selection")
    if selections == 1:
        start, end = contents.getSelection(0)
        if not 0 <= start <= end <= contents.characterCount:
            raise RuntimeError("AT-SPI did not expose a valid focused selection")
        if not editable.deleteText(start, end):
            raise RuntimeError("AT-SPI rejected deleting the selected text")
    else:
        start = contents.caretOffset
    if not 0 <= start <= contents.characterCount:
        raise RuntimeError("AT-SPI did not expose a valid focused caret")
    if not editable.insertText(start, text, len(text.encode("utf-8"))):
        raise RuntimeError("AT-SPI rejected remote text insertion")
    if not contents.setCaretOffset(start + len(text)):
        raise RuntimeError("AT-SPI rejected the remote caret position")


def remote_surface(request):
    """Capture persistent XComposite surfaces or inject physical XTest input explicitly."""
    global _surface_connection, _surface_capture, _surface_capture_id
    import ctypes as C
    from window_surface import X11, WindowSurface
    from gi.repository import Gdk, GdkPixbuf
    params = request["parameters"]
    target = params.get("target_window_id")
    if _surface_connection is None:
        _surface_connection = X11()
    connection = _surface_connection
    window = None
    is_display = target is not None and target.startswith("display:")
    if target is not None and not is_display:
        _, app, window = selected_surface(target)
        rect = window.queryComponent().getExtents(pyatspi.DESKTOP_COORDS)
    else:
        rect = connection.display_frame(None if target is None else target[8:])
    if request["operation"] == "capture_surface":
        if _surface_capture_id != target:
            if _surface_capture is not None:
                _surface_capture.close()
                _surface_capture = None
            if window is not None:
                _surface_capture = WindowSurface(connection, window.get_process_id(), (rect.x, rect.y, rect.width, rect.height))
            _surface_capture_id = target
        if _surface_capture is None:
            width, height = rect.width, rect.height
            image = connection.image(connection.root, width, height, connection.root, rect.x, rect.y)
        else:
            image = _surface_capture.frame()
            width, height = image.get_width(), image.get_height()
        pixbuf = Gdk.pixbuf_get_from_surface(image, 0, 0, width, height)
        scaled_width = min(width, int(params["max_width"]))
        scaled_height = max(1, height * scaled_width // width)
        if scaled_width != width:
            pixbuf = pixbuf.scale_simple(scaled_width, scaled_height, GdkPixbuf.InterpType.BILINEAR)
        success, encoded = pixbuf.save_to_bufferv("jpeg", ["quality"], [str(params["quality"])])
        if not success:
            raise RuntimeError("GdkPixbuf could not encode the device frame")
        return {"width": scaled_width, "height": scaled_height, "sourceWidth": width, "sourceHeight": height,
                "jpegBase64": base64.b64encode(encoded).decode("ascii")}
    xtest = C.CDLL("libXtst.so.6")
    xtest.XTestFakeMotionEvent.argtypes = [C.c_void_p, C.c_int, C.c_int, C.c_int, C.c_ulong]
    xtest.XTestFakeButtonEvent.argtypes = [C.c_void_p, C.c_uint, C.c_int, C.c_ulong]
    xtest.XTestFakeKeyEvent.argtypes = [C.c_void_p, C.c_uint, C.c_int, C.c_ulong]
    connection.lib.XFlush.argtypes = [C.c_void_p]
    if window is not None and any(event["type"] != "release" for event in params["inputs"]):
        client, _ = connection.resolve(window.get_process_id(), (rect.x, rect.y, rect.width, rect.height))
        connection.lib.XSetInputFocus.argtypes = [C.c_void_p, C.c_ulong, C.c_int, C.c_ulong]
        connection.lib.XSetInputFocus(connection.display, client, 1, 0)
        connection.sync()
    letters = [30,48,46,32,18,33,34,35,23,36,37,38,50,49,24,25,16,19,31,20,22,47,17,45,21,44]
    keycodes = dict(enumerate(letters, 4))
    keycodes.update(dict(enumerate(range(2, 12), 30)))
    keycodes.update(dict(enumerate(range(59, 69), 58)))
    keycodes.update({40:28,41:1,42:14,43:15,44:57,45:12,46:13,47:26,48:27,49:43,51:39,52:40,53:41,54:51,55:52,56:53,57:58,
        68:87,69:88,73:110,74:102,75:104,76:111,77:107,78:109,79:106,80:105,81:108,82:103,
        224:29,225:42,226:56,227:125,228:97,229:54,230:100,231:126})
    for event in params["inputs"]:
        kind = event["type"]
        if kind in ("pointer", "scroll"):
            x, y = event["x"], event["y"]
            if not 0 <= x < rect.width or not 0 <= y < rect.height:
                raise ValueError("Input coordinate is outside the requested surface")
            x, y = x + rect.x, y + rect.y
            if not xtest.XTestFakeMotionEvent(connection.display, -1, int(x), int(y), 0):
                raise RuntimeError("XTest rejected pointer input")
        if kind == "pointer" and event["phase"] != "move":
            button = [1, 3, 2][event["button"]]
            down = event["phase"] == "down"
            if not xtest.XTestFakeButtonEvent(connection.display, button, int(down), 0):
                raise RuntimeError("XTest rejected the pointer button")
            if down: _surface_buttons.add(button)
            else: _surface_buttons.discard(button)
        elif kind == "key":
            if event["usage"] not in keycodes:
                raise ValueError("Unsupported physical USB keyboard usage")
            code = keycodes[event["usage"]] + 8
            if not xtest.XTestFakeKeyEvent(connection.display, code, int(event["down"]), 0):
                raise RuntimeError("XTest rejected the key transition")
            if event["down"]: _surface_keys.add(code)
            else: _surface_keys.discard(code)
        elif kind == "scroll":
            for delta, negative, positive in ((event["dy"],4,5),(event["dx"],6,7)):
                for _ in range(min(24, int(abs(delta) / 40 + 0.5))):
                    button = positive if delta > 0 else negative
                    xtest.XTestFakeButtonEvent(connection.display, button, 1, 0)
                    xtest.XTestFakeButtonEvent(connection.display, button, 0, 0)
        elif kind == "release":
            for code in _surface_keys: xtest.XTestFakeKeyEvent(connection.display, code, 0, 0)
            for button in _surface_buttons: xtest.XTestFakeButtonEvent(connection.display, button, 0, 0)
            _surface_keys.clear()
            _surface_buttons.clear()
        elif kind == "text":
            connection.sync()
            insert_surface_text(None if is_display else target, event["text"])
        elif kind == "action":
            action = event["action"]
            action["parameters"] = dict(action["parameters"])
            if target is not None and not is_display: action["parameters"]["window_id"] = target
            execute(action)
    connection.lib.XFlush(connection.display)
    return {}


def execute(request):
    """Execute a single structured request without interpreting shell source."""
    operation, params = request["operation"], dict(request["parameters"])
    if operation == "list_displays":
        from window_surface import X11
        connection = X11()
        try:
            return {"displays": connection.displays()}
        finally:
            connection.close()
    if operation == "surface_capabilities":
        return {"maxFps": 30, "physicalKeyboard": True, "systemKeys": ["ENTER", "TAB", "ESCAPE", "BACKSPACE", "DELETE", "HOME", "END", "LEFT", "UP", "RIGHT", "DOWN"], "textMode": "insert"}
    if operation in ("capture_surface", "interact_surface"):
        return remote_surface(request)
    if operation == "list_windows":
        result = [describe_window(*entry) for entry in windows(params.get("preview_process_id"))]
        if params.get("preview_process_id"):
            from window_surface import preview_bounds
            bounds = preview_bounds(params["preview_process_id"])
            for entry in result:
                if bounds is not None and entry["windowId"] == params["preview_window_id"]:
                    entry["bounds"] = bounds
        return result
    if operation == "capture_screenshot" and "window_id" not in params:
        return capture_surface(None)
    identity, app, window = selected_surface(params.get("window_id"))
    if operation == "preview_window":
        from window_surface import show_preview
        rect = window.queryComponent().getExtents(pyatspi.DESKTOP_COORDS)
        show_preview(app.get_process_id(), (rect.x, rect.y, rect.width, rect.height))
        return None
    if operation == "focus_window":
        # Selection is owned by the Host; only the preview's explicit menu raises the original.
        return {}
    selected = "window_id" in params
    if selected and window.getState().contains(pyatspi.STATE_ICONIFIED):
        raise RuntimeError("Focus the minimized window before inspecting or operating it")
    rect = window.queryComponent().getExtents(pyatspi.DESKTOP_COORDS) if selected else None
    origin = (rect.x, rect.y) if selected else (0, 0)
    if operation == "get_page_info":
        tree = read_node(window, origin)
        return {"windowId": identity, "packageName": app.name, "activityName": window.name, "uiElements": tree, "scope": "window" if selected else "desktop", "truncated": False}
    if operation == "capture_screenshot":
        return capture_surface(window)
    for xkey, ykey in (("x", "y"), ("start_x", "start_y"), ("end_x", "end_y")):
        if xkey in params:
            if selected and not (0 <= params[xkey] < rect.width and 0 <= params[ykey] < rect.height):
                raise ValueError("Input coordinate is outside the selected window")
            params[xkey], params[ykey] = params[xkey] + origin[0], params[ykey] + origin[1]
    if selected and operation in ("tap", "long_press", "swipe", "press_key"):
        action = pointer_action(window, params["x"], params["y"]) if operation == "tap" else None
        if action is not None:
            actions, index = action
            if not actions.doAction(index):
                raise RuntimeError("AT-SPI rejected the selected control's click action")
            return {}
        from window_surface import send_window_input
        send_window_input(app.get_process_id(), (rect.x, rect.y, rect.width, rect.height), operation, params)
        return {}
    if operation in ("tap", "long_press"):
        x, y = int(params["x"]), int(params["y"])
        if operation == "tap":
            pyatspi.Registry.generateMouseEvent(x, y, "b1c")
        else:
            pyatspi.Registry.generateMouseEvent(x, y, "b1p")
            try:
                time.sleep(0.6)
            finally:
                pyatspi.Registry.generateMouseEvent(x, y, "b1r")
    elif operation == "swipe":
        sx, sy, ex, ey = [float(params[key]) for key in ("start_x", "start_y", "end_x", "end_y")]
        pyatspi.Registry.generateMouseEvent(int(sx), int(sy), "b1p")
        try:
            for step in range(1, 31):
                pyatspi.Registry.generateMouseEvent(int(sx + (ex - sx) * step / 30), int(sy + (ey - sy) * step / 30), "abs")
                time.sleep(params["duration"] / 30000)
        finally:
            pyatspi.Registry.generateMouseEvent(int(ex), int(ey), "b1r")
    elif operation == "set_input_text":
        matches = []
        find_inputs(window, params.get("resource_id"), matches)
        if len(matches) != 1:
            raise RuntimeError("Select one unique editable accessible element")
        if not matches[0].queryEditableText().setTextContents(params["text"]):
            raise RuntimeError("AT-SPI rejected text input")
    elif operation == "press_key":
        keys = {"ENTER": 0xFF0D, "TAB": 0xFF09, "ESCAPE": 0xFF1B, "BACKSPACE": 0xFF08, "DELETE": 0xFFFF, "HOME": 0xFF50, "END": 0xFF57, "LEFT": 0xFF51, "UP": 0xFF52, "RIGHT": 0xFF53, "DOWN": 0xFF54}
        pyatspi.Registry.generateKeyboardEvent(keys[params["key_code"].upper()], None, pyatspi.KEY_SYM)
    else:
        raise ValueError(f"Unknown UI operation: {operation}")
    return {}


if __name__ == "__main__":
    request = json.loads(sys.stdin.readline())
    if request["operation"] == "surface_worker":
        try:
            for line in sys.stdin:
                try:
                    print(json.dumps({"result": execute(json.loads(line))}, ensure_ascii=False), flush=True)
                except Exception as error:
                    try:
                        remote_surface({"operation": "interact_surface", "parameters": {"target_window_id": None, "inputs": [{"type": "release"}]}})
                    except Exception as cleanup_error:
                        print(str(cleanup_error), file=sys.stderr)
                    print(json.dumps({"error": str(error)}), flush=True)
        finally:
            if _surface_keys or _surface_buttons:
                remote_surface({"operation": "interact_surface", "parameters": {"target_window_id": None, "inputs": [{"type": "release"}]}})
            if _surface_capture is not None: _surface_capture.close()
            if _surface_connection is not None: _surface_connection.close()
        sys.exit(0)
    try:
        result = execute(request)
        if request["operation"] != "preview_window":
            json.dump(result, sys.stdout, ensure_ascii=False)
    except Exception as error:
        if request["operation"] == "preview_window":
            print(json.dumps({"ready": False, "error": str(error)}), flush=True)
        else:
            raise
