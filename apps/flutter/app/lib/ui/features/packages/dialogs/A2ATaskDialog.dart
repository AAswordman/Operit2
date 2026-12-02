// ignore_for_file: file_names

import 'dart:convert';
import 'package:flutter/material.dart';
import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../l10n/generated/app_localizations.dart';

/// Manual invocation uses the same send/get/cancel operations as AI package calls.
class A2ATaskDialog extends StatefulWidget {
  const A2ATaskDialog({super.key, required this.clients, required this.id});
  final GeneratedCoreProxyClients clients;
  final String id;
  @override
  State<A2ATaskDialog> createState() => _A2ATaskDialogState();
}

class _A2ATaskDialogState extends State<A2ATaskDialog> {
  final _message = TextEditingController();
  final _task = TextEditingController();
  final _context = TextEditingController();
  bool _busy = false;
  String _result = '';

  @override
  void dispose() {
    _message.dispose();
    _task.dispose();
    _context.dispose();
    super.dispose();
  }

  Future<void> _invoke(String operation) async {
    setState(() => _busy = true);
    try {
      final text = await widget.clients.application.invokeA2A(
        id: widget.id,
        operation: operation,
        argumentsJson: jsonEncode({
          'message': _message.text,
          'task_id': _task.text.trim(),
          'context_id': _context.text.trim(),
        }),
      );
      final result = jsonDecode(text) as Map<String, dynamic>;
      final payload =
          (result['task'] ?? result['message'] ?? result)
              as Map<String, dynamic>;
      if (!mounted) return;
      setState(() {
        _result = const JsonEncoder.withIndent('  ').convert(result);
        _task.text =
            '${payload['taskId'] ?? (payload['status'] != null ? payload['id'] : null) ?? _task.text}';
        _context.text = '${payload['contextId'] ?? _context.text}';
      });
    } catch (error) {
      if (mounted) setState(() => _result = '$error');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return AlertDialog(
      title: Text(l10n.a2aTaskTitle),
      content: SizedBox(
        width: 600,
        child: SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              TextField(
                controller: _message,
                enabled: !_busy,
                minLines: 3,
                maxLines: 6,
                decoration: InputDecoration(labelText: l10n.a2aTaskMessage),
              ),
              TextField(
                controller: _task,
                enabled: !_busy,
                decoration: InputDecoration(labelText: l10n.a2aTaskIdOptional),
              ),
              TextField(
                controller: _context,
                enabled: !_busy,
                decoration: InputDecoration(
                  labelText: l10n.a2aContextIdOptional,
                ),
              ),
              const SizedBox(height: 12),
              Wrap(
                spacing: 8,
                runSpacing: 8,
                children: [
                  FilledButton(
                    onPressed: _busy ? null : () => _invoke('send_message'),
                    child: Text(l10n.send),
                  ),
                  OutlinedButton(
                    onPressed: _busy ? null : () => _invoke('get_task'),
                    child: Text(l10n.a2aQueryTask),
                  ),
                  OutlinedButton(
                    onPressed: _busy ? null : () => _invoke('cancel_task'),
                    child: Text(l10n.a2aRequestCancel),
                  ),
                ],
              ),
              if (_busy)
                const Padding(
                  padding: EdgeInsets.only(top: 12),
                  child: LinearProgressIndicator(),
                ),
              if (_result.isNotEmpty)
                Padding(
                  padding: const EdgeInsets.only(top: 16),
                  child: SelectableText(_result),
                ),
            ],
          ),
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: Text(l10n.close),
        ),
      ],
    );
  }
}
