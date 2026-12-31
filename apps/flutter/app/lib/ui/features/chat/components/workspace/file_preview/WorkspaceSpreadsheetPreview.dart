// ignore_for_file: file_names

import 'dart:math';

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:operit2/l10n/AppLocalization.dart';

import 'WorkspaceDocumentPreviewParsers.dart';

import 'package:operit_ui/operit_ui.dart' show showOperitDialog;

typedef _Sheet = ({List<List<String>> rows, int columns});

/// Measure the sheet in the same worker that decodes the file.
_Sheet _decode((Uint8List, String) input) {
  final rows = workspaceSpreadsheetPreviewRows(input.$1, input.$2);
  return (
    rows: rows,
    columns: rows.fold<int>(0, (n, row) => max(n, row.length)),
  );
}

class WorkspaceSpreadsheetPreview extends StatefulWidget {
  const WorkspaceSpreadsheetPreview({
    super.key,
    required this.bytes,
    required this.fileName,
  });
  final Uint8List bytes;
  final String fileName;

  /// Own the decode request for the lifetime of the file.
  @override
  State<WorkspaceSpreadsheetPreview> createState() => _PreviewState();
}

class _PreviewState extends State<WorkspaceSpreadsheetPreview> {
  late Future<_Sheet> _sheet = compute(_decode, (
    widget.bytes,
    widget.fileName,
  ));

  /// Invalidate only when the source changes.
  @override
  void didUpdateWidget(WorkspaceSpreadsheetPreview oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.bytes != oldWidget.bytes ||
        widget.fileName != oldWidget.fileName) {
      _sheet = compute(_decode, (widget.bytes, widget.fileName));
    }
  }

  /// Keep selection and scroll state scoped to one file.
  @override
  Widget build(BuildContext context) => FutureBuilder<_Sheet>(
    key: ObjectKey(_sheet),
    future: _sheet,
    builder: (context, snapshot) {
      if (snapshot.hasError) {
        return Center(
          child: Text('${context.l10n.cannotPreview}\n${snapshot.error}'),
        );
      }
      if (!snapshot.hasData) {
        return const Center(child: CircularProgressIndicator());
      }
      final sheet = snapshot.requireData;
      if (sheet.columns == 0) {
        return Center(child: Text(context.l10n.emptySpreadsheet));
      }
      return _Grid(sheet);
    },
  );
}

typedef _Query = ({
  List<String>? sort,
  bool descending,
  List<(String, List<String>)> filters,
  int count,
});

/// Sort source indices using precomputed keys, keeping ties in file order.
List<int> _order(_Query query) {
  final indices = <int>[];
  for (var i = 1; i < query.count; i++) {
    if (query.filters.every((f) => f.$2[i].toLowerCase().contains(f.$1))) {
      indices.add(i);
    }
  }
  final sort = query.sort;
  if (sort != null) {
    final numbers = sort.map(num.tryParse).toList(growable: false);
    final text = sort.map((s) => s.toLowerCase()).toList(growable: false);
    indices.sort((a, b) {
      final x = numbers[a], y = numbers[b];
      final result = x != null && y != null
          ? x.compareTo(y)
          : x != null
          ? -1
          : y != null
          ? 1
          : text[a].compareTo(text[b]);
      if (result == 0) return a.compareTo(b);
      return query.descending ? -result : result;
    });
  }
  return indices;
}

class _Grid extends StatefulWidget {
  const _Grid(this.sheet);
  final _Sheet sheet;

  /// Create the viewport state.
  @override
  State<_Grid> createState() => _GridState();
}

class _GridState extends State<_Grid> {
  static const _width = 160.0, _height = 32.0, _gutter = 64.0;
  final _x = ScrollController(keepScrollOffset: false);
  final _y = ScrollController(keepScrollOffset: false);
  final _focus = FocusNode();
  final _filters = <int, String>{};
  int? _sort;
  bool _descending = false, _busy = false;
  List<int>? _indices;
  Point<int>? _anchor, _extent;
  int? _drag;
  int _first = 0;

  /// Count visible records including the pinned first record.
  int get _count =>
      _indices == null ? widget.sheet.rows.length : _indices!.length + 1;

  /// Read a cell by its current display position.
  String _value(int row, int col) {
    final source = row == 0 || _indices == null ? row : _indices![row - 1];
    final cells = widget.sheet.rows[source];
    return col < cells.length ? cells[col] : '';
  }

  /// Update the column window only at cell boundaries.
  @override
  void initState() {
    super.initState();
    _x.addListener(() {
      final first = max(0, ((_x.offset - _gutter) / _width).floor());
      if (first != _first) setState(() => _first = first);
    });
  }

  /// Release both axes and keyboard focus.
  @override
  void dispose() {
    _x.dispose();
    _y.dispose();
    _focus.dispose();
    super.dispose();
  }

  /// Send just the active columns to the ordering worker.
  Future<void> _apply() async {
    setState(() {
      _busy = true;
      _anchor = _extent = null;
    });
    final columns = <int, List<String>>{};

    /// Share one key vector between sorting and filtering.
    List<String> column(int c) => columns.putIfAbsent(
      c,
      () => [for (final row in widget.sheet.rows) c < row.length ? row[c] : ''],
    );
    final result = _sort == null && _filters.isEmpty
        ? null
        : await compute(_order, (
            count: widget.sheet.rows.length,
            sort: _sort == null ? null : column(_sort!),
            descending: _descending,
            filters: [
              for (final f in _filters.entries)
                (f.value.toLowerCase(), column(f.key)),
            ],
          ));
    if (!mounted) return;
    _y.jumpTo(0);
    setState(() {
      _indices = result;
      _busy = false;
    });
  }

  /// Cycle through ascending, descending and original order.
  void _cycle(int col) {
    if (_sort != col) {
      _sort = col;
      _descending = false;
    } else if (!_descending) {
      _descending = true;
    } else {
      _sort = null;
      _descending = false;
    }
    _apply();
  }

  /// Edit the substring constraint for one field.
  Future<void> _filter(int col) async {
    var value = _filters[col] ?? '';
    final result = await showOperitDialog<String>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text('${_columnName(col)}  ${_value(0, col)}'),
        content: TextFormField(
          initialValue: value,
          autofocus: true,
          decoration: InputDecoration(labelText: context.l10n.search),
          onChanged: (s) => value = s,
          onFieldSubmitted: (s) => Navigator.pop(context, s),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, ''),
            child: Text(context.l10n.clear),
          ),
          TextButton(
            onPressed: () => Navigator.pop(context, value),
            child: Text(context.l10n.ok),
          ),
        ],
      ),
    );
    if (!mounted || result == null) return;
    if (result.isEmpty) {
      _filters.remove(col);
    } else {
      _filters[col] = result;
    }
    await _apply();
  }

  /// Select an inclusive rectangle using display coordinates.
  void _select(Point<int> start, Point<int> end) {
    _focus.requestFocus();
    setState(() {
      _anchor = start;
      _extent = end;
    });
  }

  /// Normalize drag direction for painting and copying.
  Rectangle<int> get _range => Rectangle.fromPoints(_anchor!, _extent!);

  /// Preserve embedded tabs, quotes and newlines in clipboard TSV.
  Future<void> _copy() async {
    if (_anchor == null) return;
    final r = _range;
    final out = StringBuffer();
    final special = RegExp('["\t\r\n]');
    for (var row = r.top; row <= r.bottom; row++) {
      if (row > r.top) out.write('\n');
      for (var col = r.left; col <= r.right; col++) {
        if (col > r.left) out.write('\t');
        final s = _value(row, col);
        out.write(
          (r.width != 0 || r.height != 0) && special.hasMatch(s)
              ? '"${s.replaceAll('"', '""')}"'
              : s,
        );
      }
    }
    await Clipboard.setData(ClipboardData(text: out.toString()));
  }

  /// Map a drag in the viewport to the nearest data cell.
  void _move(PointerMoveEvent event) {
    if (_drag != event.pointer || _anchor == null) return;
    final p = event.localPosition;
    final col = ((p.dx + _x.offset - _gutter) / _width).floor().clamp(
      0,
      widget.sheet.columns - 1,
    );
    final row = ((p.dy + _y.offset) / _height).floor().clamp(1, _count - 1);
    final end = Point(col, row);
    if (_extent != end) setState(() => _extent = end);
  }

  /// Extend with Shift or start a new selection.
  void _pick(int col, int row) {
    final p = Point(col, row);
    _select(
      HardwareKeyboard.instance.isShiftPressed && _anchor != null
          ? _anchor!
          : p,
      p,
    );
  }

  /// Paint only the columns intersecting the horizontal window.
  Widget _row(int row, int last) {
    final colors = Theme.of(context).colorScheme;
    final range = _anchor == null ? null : _range;
    final header = row == 0;
    final source = header || _indices == null ? row : _indices![row - 1];
    return Row(
      children: [
        if (_first == 0)
          SizedBox(
            width: _gutter,
            child: InkWell(
              onTap: () =>
                  _select(Point(0, row), Point(widget.sheet.columns - 1, row)),
              child: Center(
                child: Text(
                  '${source + 1}',
                  style: Theme.of(context).textTheme.labelSmall,
                ),
              ),
            ),
          )
        else
          SizedBox(width: _gutter + _first * _width),
        for (var c = _first; c < last; c++)
          Container(
            width: _width,
            height: _height,
            decoration: BoxDecoration(
              color: range?.containsPoint(Point(c, row)) == true
                  ? colors.primary.withValues(alpha: .19)
                  : header
                  ? colors.surfaceContainerHigh
                  : null,
              border: Border(
                left: BorderSide(color: colors.outlineVariant, width: 0),
                bottom: BorderSide(color: colors.outlineVariant, width: 0),
              ),
            ),
            child: header
                ? Row(
                    children: [
                      Expanded(
                        child: InkWell(
                          onTap: () =>
                              _select(Point(c, 0), Point(c, _count - 1)),
                          child: Padding(
                            padding: const EdgeInsets.only(left: 6),
                            child: Align(
                              alignment: Alignment.centerLeft,
                              child: Text(
                                '${_columnName(c)}  ${_value(0, c)}',
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: Theme.of(context).textTheme.labelMedium,
                              ),
                            ),
                          ),
                        ),
                      ),
                      IconButton(
                        padding: EdgeInsets.zero,
                        constraints: const BoxConstraints.tightFor(
                          width: 30,
                          height: 32,
                        ),
                        visualDensity: VisualDensity.compact,
                        tooltip: context.l10n.marketFilterSort,
                        iconSize: 16,
                        color: _sort == c ? colors.primary : null,
                        onPressed: () => _cycle(c),
                        icon: Icon(
                          _sort != c
                              ? Icons.unfold_more
                              : _descending
                              ? Icons.arrow_downward
                              : Icons.arrow_upward,
                        ),
                      ),
                      IconButton(
                        padding: EdgeInsets.zero,
                        constraints: const BoxConstraints.tightFor(
                          width: 30,
                          height: 32,
                        ),
                        visualDensity: VisualDensity.compact,
                        tooltip: context.l10n.search,
                        iconSize: 16,
                        color: _filters.containsKey(c) ? colors.primary : null,
                        onPressed: () => _filter(c),
                        icon: Icon(
                          _filters.containsKey(c)
                              ? Icons.filter_alt
                              : Icons.filter_alt_outlined,
                        ),
                      ),
                    ],
                  )
                : Listener(
                    behavior: HitTestBehavior.opaque,
                    onPointerDown: (e) {
                      if (e.kind == PointerDeviceKind.mouse &&
                          e.buttons == kPrimaryMouseButton) {
                        _drag = e.pointer;
                        _pick(c, row);
                      }
                    },
                    child: GestureDetector(
                      behavior: HitTestBehavior.opaque,
                      onTapUp: (e) {
                        if (e.kind != PointerDeviceKind.mouse) _pick(c, row);
                      },
                      child: Padding(
                        padding: const EdgeInsets.symmetric(horizontal: 7),
                        child: Align(
                          alignment: Alignment.centerLeft,
                          child: Text(
                            _value(row, c),
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                          ),
                        ),
                      ),
                    ),
                  ),
          ),
      ],
    );
  }

  /// Select all records in the current view.
  void _all() =>
      _select(const Point(0, 0), Point(widget.sheet.columns - 1, _count - 1));

  /// Keep the header fixed while lazily building fixed-height rows.
  @override
  Widget build(BuildContext context) {
    final r = _anchor == null ? null : _range;
    final label = r == null
        ? '${_count - 1} × ${widget.sheet.columns}'
        : '${_columnName(r.left)}${r.top + 1}:${_columnName(r.right)}${r.bottom + 1}   ${_value(r.top, r.left)}';
    return CallbackShortcuts(
      bindings: {
        for (final meta in [false, true]) ...{
          SingleActivator(LogicalKeyboardKey.keyC, control: !meta, meta: meta):
              _copy,
          SingleActivator(LogicalKeyboardKey.keyA, control: !meta, meta: meta):
              _all,
        },
      },
      child: Focus(
        focusNode: _focus,
        child: AbsorbPointer(
          absorbing: _busy,
          child: Column(
            children: [
              SizedBox(
                height: 36,
                child: Row(
                  children: [
                    IconButton(
                      icon: const Icon(Icons.select_all, size: 18),
                      tooltip: MaterialLocalizations.of(
                        context,
                      ).selectAllButtonLabel,
                      onPressed: _all,
                    ),
                    Expanded(
                      child: Tooltip(
                        message: label,
                        child: Text(
                          label,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                        ),
                      ),
                    ),
                    if (_sort != null || _filters.isNotEmpty)
                      IconButton(
                        tooltip: context.l10n.marketFilterReset,
                        icon: const Icon(Icons.restart_alt, size: 18),
                        onPressed: () {
                          _filters.clear();
                          _sort = null;
                          _apply();
                        },
                      ),
                    IconButton(
                      tooltip: MaterialLocalizations.of(
                        context,
                      ).copyButtonLabel,
                      icon: const Icon(Icons.copy, size: 18),
                      onPressed: r == null ? null : _copy,
                    ),
                  ],
                ),
              ),
              if (_busy) const LinearProgressIndicator(minHeight: 2),
              Expanded(
                child: LayoutBuilder(
                  builder: (context, box) {
                    final last = min(
                      widget.sheet.columns,
                      _first + (box.maxWidth / _width).ceil() + 2,
                    );
                    return Listener(
                      onPointerMove: _move,
                      onPointerUp: (_) => _drag = null,
                      onPointerCancel: (_) => _drag = null,
                      child: ScrollConfiguration(
                        behavior: ScrollConfiguration.of(
                          context,
                        ).copyWith(scrollbars: false),
                        child: Scrollbar(
                          controller: _y,
                          notificationPredicate: (n) =>
                              n.metrics.axis == Axis.vertical,
                          child: Scrollbar(
                            controller: _x,
                            notificationPredicate: (n) =>
                                n.metrics.axis == Axis.horizontal,
                            child: SingleChildScrollView(
                              controller: _x,
                              scrollDirection: Axis.horizontal,
                              child: SizedBox(
                                width: _gutter + widget.sheet.columns * _width,
                                child: Column(
                                  children: [
                                    SizedBox(
                                      height: _height,
                                      child: _row(0, last),
                                    ),
                                    Expanded(
                                      child: ListView.builder(
                                        controller: _y,
                                        primary: false,
                                        padding: EdgeInsets.zero,
                                        itemExtent: _height,
                                        itemCount: _count - 1,
                                        itemBuilder: (context, index) =>
                                            _row(index + 1, last),
                                      ),
                                    ),
                                  ],
                                ),
                              ),
                            ),
                          ),
                        ),
                      ),
                    );
                  },
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Convert zero-based column indices to spreadsheet letters.
String _columnName(int index) {
  var value = index + 1;
  final chars = <String>[];
  while (value > 0) {
    value--;
    chars.add(String.fromCharCode(65 + value % 26));
    value ~/= 26;
  }
  return chars.reversed.join();
}
