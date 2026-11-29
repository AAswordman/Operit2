// ignore_for_file: file_names
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:operit2/core/device/DeviceSurfaceController.dart';

/// Connects the system IME directly to the controlled surface without a local editor.
class DeviceSurfaceKeyboard extends ChangeNotifier with TextInputClient {
  /// Keeps keyboard input on the artifact's existing ordered input stream.
  DeviceSurfaceKeyboard(this.controller) {
    controller.addListener(_controlChanged);
  }

  final DeviceSurfaceController controller;
  TextInputConnection? _connection;
  static const _anchor = '\u200b';
  static const _empty = TextEditingValue(
    text: _anchor,
    selection: TextSelection.collapsed(offset: 1),
  );
  TextEditingValue _value = _empty;

  /// Reports connection ownership independently of keyboard animation visibility.
  bool get attached => _connection?.attached == true;

  /// Keeps physical editing keys local while the IME is still choosing a candidate.
  bool get composing =>
      _value.composing.isValid && !_value.composing.isCollapsed;

  /// Opens the native keyboard while the video remains the visible editing surface.
  void show({required int viewId, required Brightness brightness}) {
    if (!controller.controlling) return;
    if (!attached) {
      _value = _empty;
      _connection = TextInput.attach(
        this,
        TextInputConfiguration(
          viewId: viewId,
          inputType: TextInputType.multiline,
          inputAction: TextInputAction.newline,
          keyboardAppearance: brightness,
          autocorrect: false,
          enableSuggestions: true,
          enableIMEPersonalizedLearning: false,
          smartDashesType: SmartDashesType.disabled,
          smartQuotesType: SmartQuotesType.disabled,
        ),
      )..setEditingState(_value);
      notifyListeners();
    }
    _connection!.show();
  }

  /// Discards local composing state when the user changes the remote caret or field.
  void reset() {
    _value = _empty;
    if (attached) _connection!.setEditingState(_value);
  }

  /// Closes input before control is released, hidden, or moved to another target.
  void close() {
    final connection = _connection;
    _connection = null;
    connection?.close();
    _value = _empty;
    if (connection != null) notifyListeners();
  }

  /// Ends keyboard ownership when the remote control stream is no longer writable.
  void _controlChanged() {
    if (!controller.controlling) close();
  }

  /// Gives the IME one deletion anchor without retaining a copy of remote field contents.
  @override
  TextEditingValue get currentTextEditingValue => _value;

  /// Disables autofill for a remote input connection.
  @override
  AutofillScope? get currentAutofillScope => null;

  /// Keeps composition local and forwards each committed string or backward deletion once.
  @override
  void updateEditingValue(TextEditingValue value) {
    if (!attached || !controller.controlling) return;
    if (value == _value) return;
    final wasComposing =
        _value.composing.isValid && !_value.composing.isCollapsed;
    _value = value;
    if (value.composing.isValid && !value.composing.isCollapsed) return;
    final hasAnchor = value.text.startsWith(_anchor);
    final text = hasAnchor ? value.text.substring(_anchor.length) : value.text;
    if (text.isNotEmpty) {
      final lines = text.split('\n');
      for (var index = 0; index < lines.length; index++) {
        if (index > 0) sendKey(40);
        if (lines[index].isNotEmpty) {
          controller.send({'type': 'text', 'text': lines[index]});
        }
      }
    } else if (!hasAnchor && !wasComposing) {
      sendKey(42);
    }
    reset();
  }

  /// Sends paired HID key transitions through the same route as text and pointer input.
  void sendKey(int usage) {
    controller.send({'type': 'key', 'usage': usage, 'down': true});
    controller.send({'type': 'key', 'usage': usage, 'down': false});
  }

  /// Maps action buttons to Enter; multiline newlines already arrive as editing values.
  @override
  void performAction(TextInputAction action) {
    if (action == TextInputAction.done ||
        action == TextInputAction.go ||
        action == TextInputAction.send ||
        action == TextInputAction.search) {
      sendKey(40);
    }
  }

  /// Drops the closed native connection without disposing the viewer or its video.
  @override
  void connectionClosed() {
    _connection?.connectionClosedReceived();
    _connection = null;
    _value = _empty;
    notifyListeners();
  }

  /// Keeps keyboard visibility consistent when Flutter replaces its input control.
  @override
  void didChangeInputControl(
    TextInputControl? oldControl,
    TextInputControl? newControl,
  ) {
    if (!attached) return;
    oldControl?.hide();
    newControl?.show();
  }

  /// Leaves private IME commands local because they have no remote input representation.
  @override
  void performPrivateCommand(String action, Map<String, dynamic> data) {}

  /// Keeps floating-cursor gestures local to the IME composing buffer.
  @override
  void updateFloatingCursor(RawFloatingCursorPoint point) {}

  /// Does not draw a second autocorrection surface over the remote video.
  @override
  void showAutocorrectionPromptRect(int start, int end) {}

  /// Releases the native keyboard connection together with its owning artifact viewer.
  @override
  void dispose() {
    controller.removeListener(_controlChanged);
    _connection?.close();
    _connection = null;
    super.dispose();
  }
}
