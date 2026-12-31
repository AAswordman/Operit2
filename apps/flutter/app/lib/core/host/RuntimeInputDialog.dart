// ignore_for_file: file_names

import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show operitDialogRoute;
import '../../l10n/generated/app_localizations.dart';

typedef _Json = Map<String, dynamic>;

/// Presents input requests on the owning application's navigator.
class RuntimeInputDialog extends StatefulWidget {
  const RuntimeInputDialog._(this.requestData);
  final Map<String, dynamic> requestData;
  static final anchor = GlobalKey();

  static final _dialogs = <String, RawDialogRoute<_Json>>{};

  /// Removes the specific route even if another request is on top of it.
  static void dismiss(String requestId) {
    final route = _dialogs.remove(requestId);
    if (route != null && route.isActive) route.navigator!.removeRoute(route);
  }

  /// Closes the previous owner's prompts before a new subscription starts.
  static void dismissAll() {
    for (final id in _dialogs.keys.toList()) {
      dismiss(id);
    }
  }

  /// Resolves a dismissed or expired request without granting consent.
  static Future<_Json> request(String requestId, _Json data) async {
    if (data['kind'] == 'form' && !_validForm(data['data'])) {
      return {'action': 'decline'};
    }
    final context = anchor.currentContext;
    if (context == null) return {'action': 'cancel'};
    final navigator = Navigator.of(context, rootNavigator: true);
    final route = operitDialogRoute<_Json>(
      navigator: navigator,
      context: context,
      barrierDismissible: false,
      builder: (_) => RuntimeInputDialog._(data),
    );
    _dialogs[requestId] = route;
    final timer = Timer(const Duration(seconds: 110), () => dismiss(requestId));
    try {
      return await navigator.push(route) ?? {'action': 'cancel'};
    } finally {
      timer.cancel();
      _dialogs.remove(requestId);
    }
  }

  /// Rejects malformed or nested schemas before they reach typed Flutter controls.
  static bool _validForm(dynamic data) {
    if (data is! _Json || data['message'] is! String) return false;
    final schema = data['schema'];
    if (schema is! _Json || schema['type'] != 'object') return false;
    final fields = schema['properties'];
    final required = schema['required'] ?? [];
    if (fields is! _Json ||
        required is! List ||
        !required.every(fields.containsKey)) {
      return false;
    }
    for (final field in fields.values) {
      if (field is! _Json) return false;
      final type = field['type'];
      final initial = field['default'];
      if (field['format'] == 'password' || field['writeOnly'] == true) {
        return false;
      }
      for (final key in [
        'minimum',
        'maximum',
        'minLength',
        'maxLength',
        'minItems',
        'maxItems',
      ]) {
        if (field.containsKey(key) && field[key] is! num) return false;
      }
      final multiple = type == 'array';
      final items = multiple ? field['items'] : field;
      if (items is! _Json) return false;
      final options = items['enum'] ?? items['oneOf'] ?? items['anyOf'];
      if (multiple && options == null) return false;
      if (options != null) {
        if (options is! List ||
            options.isEmpty ||
            (!multiple && type != 'string')) {
          return false;
        }
        final values = options
            .map((option) => option is Map ? option['const'] : option)
            .toSet();
        if (values.any((value) => value is! String)) return false;
        if (initial != null &&
            (multiple
                ? initial is! List || !initial.every(values.contains)
                : !values.contains(initial))) {
          return false;
        }
      } else if (!(switch (type) {
        'string' => initial == null || initial is String,
        'boolean' => initial == null || initial is bool,
        'integer' => initial == null || initial is int,
        'number' => initial == null || initial is num,
        _ => false,
      })) {
        return false;
      }
    }
    return true;
  }

  /// Builds form state scoped to a single input request.
  @override
  State<RuntimeInputDialog> createState() => _InputState();
}

class _InputState extends State<RuntimeInputDialog> {
  final _form = GlobalKey<FormState>();
  final _values = <String, dynamic>{};
  late final _Json _request = widget.requestData;
  late final _isForm = _request['kind'] == 'form';
  late final _Json _schema = _isForm ? _request['data']['schema'] : {};
  late final _Json _properties = _schema['properties'] ?? {};
  late final List _required = _schema['required'] ?? [];
  AppLocalizations get _copy => AppLocalizations.of(context)!;

  /// Validates bounds on the typed result, preserving absent optional values.
  String? _validate(String name, _Json spec, dynamic value) {
    if (value == null) return _required.contains(name) ? _copy.required : null;
    final invalid = _copy.mcpInvalidValue;
    if (value is num &&
        (!value.isFinite ||
            value < (spec['minimum'] ?? double.negativeInfinity) ||
            value > (spec['maximum'] ?? double.infinity))) {
      return invalid;
    }
    if (value is List &&
        (value.length < (spec['minItems'] ?? 0) ||
            value.length > (spec['maxItems'] ?? double.infinity))) {
      return invalid;
    }
    if (value is String) {
      if (value.runes.length < (spec['minLength'] ?? 0) ||
          value.runes.length > (spec['maxLength'] ?? double.infinity)) {
        return invalid;
      }
      switch (spec['format']) {
        case 'email':
          if (!RegExp(r'^[^\s@]+@[^\s@]+\.[^\s@]+$').hasMatch(value)) {
            return invalid;
          }
        case 'uri':
          if (Uri.tryParse(value)?.hasScheme != true) return invalid;
        case 'date':
          final date = DateTime.tryParse(value);
          if (date == null ||
              date.toIso8601String().split('T').first != value) {
            return invalid;
          }
        case 'date-time':
          if (!value.contains('T') || DateTime.tryParse(value) == null) {
            return invalid;
          }
      }
    }
    return null;
  }

  /// Converts flat schema fields to typed responses without submitting untouched optional fields.
  Widget _field(String name, _Json spec) {
    final type = spec['type'];
    final multiple = type == 'array';
    final _Json options = multiple ? spec['items'] : spec;
    final List? choices =
        options['enum'] ?? options['oneOf'] ?? options['anyOf'];
    final label =
        '${spec['title'] ?? name}${_required.contains(name) ? ' *' : ''}';
    final initial = spec['default'];

    /// Omits optional fields when no value was selected.
    void save(dynamic value) {
      if (value != null) _values[name] = value;
    }

    if (type == 'boolean' || choices != null) {
      return FormField<dynamic>(
        initialValue: initial,
        validator: (value) => _validate(name, spec, value),
        onSaved: save,
        builder: (field) => Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            if (type == 'boolean')
              CheckboxListTile(
                contentPadding: EdgeInsets.zero,
                title: Text(label),
                tristate: true,
                value: field.value,
                onChanged: field.didChange,
              )
            else ...[
              Text(label),
              Wrap(
                spacing: 6,
                children: [
                  for (final option in choices!)
                    Builder(
                      builder: (_) {
                        final value = option is Map ? option['const'] : option;
                        final title = option is Map
                            ? option['title'] ?? value
                            : value;
                        final selected = multiple
                            ? (field.value as List?)?.contains(value) == true
                            : field.value == value;
                        return FilterChip(
                          label: Text('$title'),
                          selected: selected,
                          onSelected: (on) {
                            if (multiple) {
                              final next = List.of(field.value as List? ?? []);
                              if (on) {
                                next.add(value);
                              } else {
                                next.remove(value);
                              }
                              field.didChange(next);
                            } else {
                              field.didChange(on ? value : null);
                            }
                          },
                        );
                      },
                    ),
                ],
              ),
            ],
            if (field.hasError)
              Text(
                field.errorText!,
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
          ],
        ),
      );
    }

    /// Parses numbers without converting a failed parse to a submitted string.
    dynamic parse(String? raw) {
      if (raw == null || raw.isEmpty) return null;
      return switch (type) {
        'integer' => int.tryParse(raw),
        'number' => num.tryParse(raw),
        'string' => raw,
        _ => null,
      };
    }

    return TextFormField(
      initialValue: initial?.toString(),
      decoration: InputDecoration(labelText: label),
      validator: (raw) {
        final value = parse(raw);
        if (value == null && raw?.isNotEmpty == true) {
          return _copy.mcpInvalidValue;
        }
        return _validate(name, spec, value);
      },
      onSaved: (raw) => save(parse(raw)),
    );
  }

  /// Returns a protocol action only after validation succeeds.
  void _finish(String action) {
    if (action == 'accept' && _isForm) {
      if (!_form.currentState!.validate()) return;
      _form.currentState!.save();
    }
    Navigator.pop(context, {
      'action': action,
      if (action == 'accept' && _isForm) 'content': _values,
    });
  }

  /// Keeps the requester and disclosure warning separate from server-provided text.
  @override
  Widget build(BuildContext context) {
    final data = _request['data'];
    final prompt = switch (_request['kind']) {
      'roots' => _copy.mcpShareRoots,
      'sampling' => _copy.mcpAllowSampling,
      'result' => _copy.mcpShareResult,
      _ => _copy.mcpFormWarning,
    };
    return AlertDialog(
      scrollable: true,
      title: Text('MCP - ${_request['server']}'),
      content: Form(
        key: _form,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(prompt, style: Theme.of(context).textTheme.titleSmall),
            const SizedBox(height: 12),
            SelectableText(
              _isForm
                  ? data['message']
                  : const JsonEncoder.withIndent('  ').convert(data),
            ),
            for (final entry in _properties.entries) ...[
              const SizedBox(height: 12),
              _field(entry.key, entry.value),
              if (entry.value['description'] is String)
                Text(entry.value['description']),
            ],
          ],
        ),
      ),
      actions: [
        if (_isForm)
          TextButton(
            onPressed: () => _finish('cancel'),
            child: Text(_copy.cancel),
          ),
        TextButton(
          onPressed: () => _finish('decline'),
          child: Text(_copy.mcpDecline),
        ),
        FilledButton(
          onPressed: () => _finish('accept'),
          child: Text(_copy.mcpAllow),
        ),
      ],
    );
  }
}
