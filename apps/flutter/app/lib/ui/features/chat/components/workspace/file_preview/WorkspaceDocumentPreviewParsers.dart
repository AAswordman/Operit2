import 'package:operit2/l10n/AppLocalization.dart';
// ignore_for_file: file_names

import 'dart:convert';
import 'dart:typed_data';

import 'package:archive/archive.dart';
import 'package:xml/xml.dart';

String workspaceDocxPreviewText(Uint8List bytes) {
  final archive = ZipDecoder().decodeBytes(bytes);
  final document = archive.findFile('word/document.xml');
  if (document == null) {
    throw FormatException(
      AppLocalizationContext.current.uiWorkspaceDocumentPreviewParsersMessage,
    );
  }
  final xml = XmlDocument.parse(utf8.decode(document.content as List<int>));
  final paragraphs = xml
      .findAllElements('w:p')
      .map(_docxParagraphText)
      .where((line) => line.trim().isNotEmpty)
      .toList(growable: false);
  return paragraphs.join('\n');
}

String workspacePptxPreviewText(Uint8List bytes) {
  final archive = ZipDecoder().decodeBytes(bytes);
  final slideFiles =
      archive.files
          .where((file) {
            return file.name.startsWith('ppt/slides/slide') &&
                file.name.endsWith('.xml');
          })
          .toList(growable: false)
        ..sort((a, b) => a.name.compareTo(b.name));
  if (slideFiles.isEmpty) {
    throw FormatException(
      AppLocalizationContext.current.uiWorkspaceDocumentPreviewParsersMessage2,
    );
  }
  final buffer = StringBuffer();
  for (var index = 0; index < slideFiles.length; index++) {
    final xml = XmlDocument.parse(
      utf8.decode(slideFiles[index].content as List<int>),
    );
    final lines = xml
        .findAllElements('a:t')
        .map((node) => node.innerText)
        .where((line) => line.trim().isNotEmpty)
        .toList(growable: false);
    if (lines.isEmpty) {
      continue;
    }
    if (buffer.isNotEmpty) {
      buffer.writeln();
    }
    buffer.writeln(
      AppLocalizationContext.current.uiWorkspaceDocumentPreviewParsersMessage3(
        (index + 1).toString(),
      ),
    );
    buffer.write(lines.join('\n'));
  }
  return buffer.toString();
}

List<List<String>> workspaceSpreadsheetPreviewRows(
  Uint8List bytes,
  String fileName,
) {
  final lowerName = fileName.toLowerCase();
  if (lowerName.endsWith('.csv')) {
    return _delimitedRows(utf8.decode(bytes, allowMalformed: true), ',');
  }
  if (lowerName.endsWith('.tsv')) {
    return _delimitedRows(utf8.decode(bytes, allowMalformed: true), '\t');
  }
  final archive = ZipDecoder().decodeBytes(bytes);
  final sharedStrings = _xlsxSharedStrings(archive);
  final sheet = archive.findFile('xl/worksheets/sheet1.xml');
  if (sheet == null) {
    throw FormatException(
      AppLocalizationContext.current.uiWorkspaceDocumentPreviewParsersMessage4,
    );
  }
  final xml = XmlDocument.parse(utf8.decode(sheet.content as List<int>));
  return xml
      .findAllElements('row')
      .map((row) {
        final cells = <String>[];
        for (final cell in row.findElements('c')) {
          final columnIndex = _xlsxColumnIndex(cell.getAttribute('r'));
          while (columnIndex != null && cells.length < columnIndex) {
            cells.add('');
          }
          cells.add(_xlsxCellText(cell, sharedStrings));
        }
        return cells;
      })
      .toList(growable: false);
}

String _docxParagraphText(XmlElement paragraph) {
  final buffer = StringBuffer();
  for (final child in paragraph.descendants.whereType<XmlElement>()) {
    if (child.name.qualified == 'w:t') {
      buffer.write(child.innerText);
    } else if (child.name.qualified == 'w:tab') {
      buffer.write('\t');
    } else if (child.name.qualified == 'w:br') {
      buffer.write('\n');
    }
  }
  return buffer.toString();
}

List<String> _xlsxSharedStrings(Archive archive) {
  final file = archive.findFile('xl/sharedStrings.xml');
  if (file == null) {
    return const <String>[];
  }
  final xml = XmlDocument.parse(utf8.decode(file.content as List<int>));
  return xml
      .findAllElements('si')
      .map(
        (item) =>
            item.findAllElements('t').map((node) => node.innerText).join(),
      )
      .toList(growable: false);
}

String _xlsxCellText(XmlElement cell, List<String> sharedStrings) {
  final type = cell.getAttribute('t');
  final values = cell.findElements('v').toList(growable: false);
  final rawValue = values.isEmpty ? '' : values.first.innerText;
  if (type == 's') {
    final index = int.tryParse(rawValue);
    if (index != null && index >= 0 && index < sharedStrings.length) {
      return sharedStrings[index];
    }
  }
  if (type == 'inlineStr') {
    return cell.findAllElements('t').map((node) => node.innerText).join();
  }
  return rawValue;
}

int? _xlsxColumnIndex(String? reference) {
  if (reference == null || reference.isEmpty) {
    return null;
  }
  var value = 0;
  for (var index = 0; index < reference.length; index++) {
    final code = reference.codeUnitAt(index);
    if (code < 65 || code > 90) {
      break;
    }
    value = value * 26 + code - 64;
  }
  return value == 0 ? null : value - 1;
}

/// Slice fields directly and keep line breaks inside quoted fields.
List<List<String>> _delimitedRows(String content, String delimiter) {
  final separator = delimiter.codeUnitAt(0);
  final rows = <List<String>>[];
  var row = <String>[];
  var start = 0;
  var quoted = false;
  var escaped = false;
  for (var i = 0; i <= content.length; i++) {
    final end = i == content.length;
    final code = end ? -1 : content.codeUnitAt(i);
    if (code == 34) {
      if (i == start) {
        quoted = true;
      } else if (quoted &&
          i + 1 < content.length &&
          content.codeUnitAt(i + 1) == 34) {
        escaped = true;
        i++;
      } else {
        quoted = false;
      }
      continue;
    }
    if (!end && (quoted || (code != separator && code != 10 && code != 13))) {
      continue;
    }
    if (end && row.isEmpty && start == i) break;
    final wrapped =
        i - start >= 2 &&
        content.codeUnitAt(start) == 34 &&
        content.codeUnitAt(i - 1) == 34;
    final field = wrapped
        ? content.substring(start + 1, i - 1)
        : content.substring(start, i);
    row.add(escaped ? field.replaceAll('""', '"') : field);
    escaped = false;
    if (code != separator) {
      rows.add(row);
      row = <String>[];
      if (code == 13 &&
          i + 1 < content.length &&
          content.codeUnitAt(i + 1) == 10) {
        i++;
      }
    }
    start = i + 1;
  }
  return rows;
}
