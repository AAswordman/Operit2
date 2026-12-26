// ignore_for_file: file_names

import 'dart:convert';
import 'package:archive/archive.dart';
import 'package:file_selector_platform_interface/file_selector_platform_interface.dart';
import 'package:flutter/services.dart';

import '../host/FileSaveService.dart';

/// Saves one bounded diagnostic ZIP without requiring an active Core connection.
Future<({String path, bool partial})?> saveDiagnosticArchive({
  required Map<String, String> logs,
  required Map<String, String> errors,
}) async {
  const mib = 1024 * 1024;
  final archive = Archive();
  final warnings = <String>[
    for (final error in errors.entries) '${error.key}: ${error.value}',
  ];
  for (final log in logs.entries) {
    final limit = log.key == 'diagnostics.log' ? 2 * mib : mib;
    final text = log.value;
    final bytes = utf8.encode(
      text.length > limit ? text.substring(text.length - limit) : text,
    );
    var start = bytes.length > limit ? bytes.length - limit : 0;
    while (start < bytes.length && bytes[start] & 0xc0 == 0x80) {
      start++;
    }
    archive.addFile(
      ArchiveFile.bytes(log.key, Uint8List.sublistView(bytes, start)),
    );
  }
  const host = OptionalMethodChannel('operit/runtime');
  try {
    final files = await host.invokeMapMethod<String, Uint8List>(
      'recentCrashFiles',
    );
    // Leave up to 4 MiB for Core, client, startup and rescue logs.
    var remaining = 26 * mib;
    final name = RegExp(r'^[a-zA-Z0-9_-]+\.(dmp|txt|pb|ips|crash)$');
    if (files != null) {
      for (final entry in files.entries) {
        if (!name.hasMatch(entry.key) ||
            entry.value.length > remaining ||
            entry.value.isEmpty) {
          continue;
        }
        archive.addFile(ArchiveFile.bytes('crashes/${entry.key}', entry.value));
        remaining -= entry.value.length;
      }
    }
  } on PlatformException catch (error) {
    warnings.add('Crash reports: ${error.code}');
  }
  if (archive.isEmpty) throw StateError(warnings.join('\n'));
  archive.addFile(
    ArchiveFile.string(
      'README.txt',
      [
        'Operit diagnostics ${DateTime.now().toUtc().toIso8601String()}',
        'Recent log tails and available local crash reports (last 7 days).',
        'Logs and dumps may contain sensitive data. Review before sharing.',
        for (final warning in warnings)
          warning.length > 4096 ? warning.substring(0, 4096) : warning,
      ].join('\n'),
    ),
  );
  final path = await FileSaveService.saveBytes(
    bytes: ZipEncoder().encodeBytes(archive),
    name: 'operit-diagnostics-${DateTime.now().millisecondsSinceEpoch}.zip',
    mimeType: 'application/zip',
    acceptedTypeGroups: const [
      XTypeGroup(
        label: 'ZIP',
        extensions: ['zip'],
        mimeTypes: ['application/zip'],
        uniformTypeIdentifiers: ['public.zip-archive'],
      ),
    ],
  );
  return path == null ? null : (path: path, partial: warnings.isNotEmpty);
}
