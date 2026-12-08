// ignore_for_file: file_names

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../../core/logging/ClientLogger.dart';

/// Replaces the release-mode grey ErrorWidget box with a readable, copyable
/// error card so field failures stay diagnosable without a debug build.
///
/// Debug builds keep Flutter's default red screen; this override only changes
/// the presentation in profile/release where the framework would otherwise
/// render an opaque grey rectangle.
void installVisibleErrorWidget() {
  if (kDebugMode) {
    return;
  }
  ErrorWidget.builder = (FlutterErrorDetails details) {
    return _VisibleErrorCard(details: details);
  };
}

/// Shows one build failure with its exception and an expandable stack trace.
class _VisibleErrorCard extends StatefulWidget {
  const _VisibleErrorCard({required this.details});

  final FlutterErrorDetails details;

  @override
  State<_VisibleErrorCard> createState() => _VisibleErrorCardState();
}

class _VisibleErrorCardState extends State<_VisibleErrorCard> {
  bool _expanded = false;
  bool _copied = false;

  String get _exceptionText => widget.details.exceptionAsString();

  String get _stackText => widget.details.stack?.toString() ?? '(no stack trace)';

  String get _library => widget.details.library ?? 'rendering';

  Future<void> _copyDetails() async {
    await Clipboard.setData(
      ClipboardData(text: '$_exceptionText\n\n$_stackText'),
    );
    ClientLogger.i(
      'visible error card copied library=$_library',
      tag: 'VisibleErrorWidget',
    );
    // The failing subtree may sit outside any Scaffold, so acknowledge the
    // copy inside the card instead of relying on a ScaffoldMessenger.
    if (mounted) {
      setState(() => _copied = true);
    }
  }

  @override
  Widget build(BuildContext context) {
    // The failing subtree may lack Directionality/MediaQuery ancestors, so the
    // card supplies its own minimal text direction and avoids theme lookups
    // that could throw again inside the error builder.
    return Directionality(
      textDirection: TextDirection.ltr,
      child: Container(
        margin: const EdgeInsets.all(4),
        padding: const EdgeInsets.all(8),
        decoration: BoxDecoration(
          color: const Color(0xFF2B1B1B),
          border: Border.all(color: const Color(0xFFB3261E)),
          borderRadius: BorderRadius.circular(8),
        ),
        child: DefaultTextStyle(
          style: const TextStyle(color: Color(0xFFF2B8B5), fontSize: 12),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              Text(
                '组件渲染出错（$_library）',
                style: const TextStyle(
                  color: Color(0xFFF2B8B5),
                  fontSize: 12,
                  fontWeight: FontWeight.bold,
                ),
              ),
              const SizedBox(height: 4),
              Text(
                _exceptionText,
                maxLines: _expanded ? null : 3,
                overflow: _expanded ? TextOverflow.visible : TextOverflow.ellipsis,
              ),
              if (_expanded) ...<Widget>[
                const SizedBox(height: 6),
                Text(
                  _stackText,
                  maxLines: 40,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(
                    color: Color(0xFFCF9C97),
                    fontSize: 10,
                    fontFamily: 'monospace',
                  ),
                ),
              ],
              const SizedBox(height: 4),
              Row(
                mainAxisSize: MainAxisSize.min,
                children: <Widget>[
                  _ErrorCardAction(
                    label: _expanded ? '收起' : '展开堆栈',
                    onTap: () => setState(() => _expanded = !_expanded),
                  ),
                  const SizedBox(width: 12),
                  _ErrorCardAction(
                    label: _copied ? '已复制' : '复制详情',
                    onTap: _copyDetails,
                  ),
                ],
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// One tappable inline action that works without Material ink ancestors.
class _ErrorCardAction extends StatelessWidget {
  const _ErrorCardAction({required this.label, required this.onTap});

  final String label;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return GestureDetector(
      onTap: onTap,
      behavior: HitTestBehavior.opaque,
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: 4),
        child: Text(
          label,
          style: const TextStyle(
            color: Color(0xFFFFB4AB),
            fontSize: 12,
            fontWeight: FontWeight.w600,
            decoration: TextDecoration.underline,
            decorationColor: Color(0xFFFFB4AB),
          ),
        ),
      ),
    );
  }
}