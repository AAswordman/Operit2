// ignore_for_file: file_names

import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:printing/printing.dart';

export 'WorkspaceSpreadsheetPreview.dart';
import 'WorkspaceDocumentPreviewParsers.dart';
import 'WorkspaceTextPreview.dart';

class WorkspacePdfPreview extends StatelessWidget {
  const WorkspacePdfPreview({super.key, required this.bytes});

  final Uint8List bytes;

  @override
  Widget build(BuildContext context) {
    return PdfPreview(
      build: (_) async => bytes,
      allowPrinting: false,
      allowSharing: false,
      canChangeOrientation: false,
      canChangePageFormat: false,
      canDebug: false,
      pdfPreviewPageDecoration: const BoxDecoration(),
    );
  }
}

class WorkspaceWordPreview extends StatelessWidget {
  const WorkspaceWordPreview({super.key, required this.bytes});

  final Uint8List bytes;

  @override
  Widget build(BuildContext context) {
    return WorkspaceTextBody(
      text: workspaceDocxPreviewText(bytes),
      monospace: false,
    );
  }
}

class WorkspacePresentationPreview extends StatelessWidget {
  const WorkspacePresentationPreview({super.key, required this.bytes});

  final Uint8List bytes;

  @override
  Widget build(BuildContext context) {
    return WorkspaceTextBody(
      text: workspacePptxPreviewText(bytes),
      monospace: false,
    );
  }
}
