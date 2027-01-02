// ignore_for_file: file_names

import 'dart:ui' show SemanticsRole;

import 'package:flutter/material.dart';

/// Isolates a floating modal surface and exposes its outside area as Close.
class OperitModalOverlay extends StatelessWidget {
  /// Keeps popup placement owned by the caller while sharing modal behavior.
  const OperitModalOverlay({
    super.key,
    required this.semanticLabel,
    required this.onDismiss,
    required this.children,
  });

  final String semanticLabel;
  final VoidCallback onDismiss;
  final List<Widget> children;

  /// Hides covered semantics until removal and handles assistive dismissal.
  @override
  Widget build(BuildContext context) => BlockSemantics(
    child: FocusScope(
      autofocus: true,
      child: Actions(
        actions: <Type, Action<Intent>>{
          DismissIntent: CallbackAction<DismissIntent>(
            onInvoke: (_) {
              onDismiss();
              return null;
            },
          ),
        },
        child: Semantics(
          // OverlayEntry does not create a DialogRoute. Expose one named scope.
          scopesRoute: true,
          namesRoute: true,
          explicitChildNodes: true,
          role: SemanticsRole.dialog,
          label: semanticLabel,
          child: Stack(
            children: <Widget>[
              Positioned.fill(
                child: Semantics(
                  container: true,
                  button: true,
                  label: MaterialLocalizations.of(context).closeButtonTooltip,
                  onTap: onDismiss,
                  onDismiss: onDismiss,
                  child: Listener(
                    behavior: HitTestBehavior.opaque,
                    onPointerDown: (_) => onDismiss(),
                    child: const SizedBox.expand(),
                  ),
                ),
              ),
              ...children,
            ],
          ),
        ),
      ),
    ),
  );
}
