// ignore_for_file: file_names

import 'dart:typed_data';
import '../proxy/generated/CoreProxyClients.g.dart';

/// Core owns address resolution, peer routing and local file availability.
Future<Uint8List> readRuntimeFileBytes(
  GeneratedCoreProxyClients clients,
  String path, {
  String? directory,
  String? sourceNode,
  bool localOnly = false,
  bool preferLocal = false,
}) => clients.application.workspaceService().readFileBytes(
  path: path,
  directory: directory,
  sourceNode: sourceNode,
  localOnly: localOnly,
  preferLocal: preferLocal,
);
