// ignore_for_file: file_names
part of 'MossResultCards.dart';

extension _OpenDocument on _OutputStripState {
  Future<void> _openFile(
    Uint8List bytes,
    String viewer,
    _MossFileWorkspaceState? workspace,
  ) async {
    final f = file;
    final clients = widget.clients;
    if (f.image) {
      return showOutputImagePreview(
        context,
        read: () => bytes,
        name: f.name,
        mime: f.mime,
        title: _title,
        authorizeExport: () => _checkExport(context, clients, f, viewer),
        prepareDisplay: (data) => readImageDisplayBytes(data, clients: clients),
      );
    }
    // Markdown already renders its own heading at the top of the page.
    final sample = _html
        ? _documentCover(
            f,
            utf8.decode(
              Uint8List.sublistView(bytes, 0, bytes.length.clamp(0, 24576)),
              allowMalformed: true,
            ),
          )
        : null;
    final title = sample != null && sample.title.isNotEmpty ? sample.title : f.name;
    final lang = _label(
      context,
      '此格式暂不支持直接预览，可下载后打开。',
      'Download this file to open it in a supported app.',
      'Téléchargez ce fichier pour l’ouvrir.',
    );
    final ext = _ext(f);
    final Widget body;
    if (ext == 'pdf') {
      body = WorkspacePdfPreview(bytes: bytes);
    } else if (const {'docx', 'pptx', 'xlsx', 'csv', 'tsv'}.contains(ext)) {
      body = _OfficeViewer(bytes: bytes, file: f);
    } else if (_text ||
        const {
          'js',
          'ts',
          'py',
          'rs',
          'dart',
          'css',
          'toml',
          'sql',
        }.contains(ext)) {
      final preview = _ReportPreview(
        bytes: bytes,
        html: _html,
        split: _markdown ? widget.split : null,
      );
      body = _html ? preview : _Paper(child: preview);
    } else if (f.mime.startsWith('audio/')) {
      body = WorkspaceAudioPreview.memory(bytes: bytes, title: title);
    } else if (f.mime.startsWith('video/')) {
      body = WorkspaceVideoPreview(uri: Uri.dataFromBytes(bytes, mimeType: f.mime));
    } else {
      body = Center(
        child: SingleChildScrollView(
          padding: const EdgeInsets.all(24),
          child: Column(
            children: [
              Icon(_glyph(f), size: 60, color: _hue(f)),
              const SizedBox(height: 18),
              SelectableText(
                f.name,
                textAlign: TextAlign.center,
                style: const TextStyle(
                  fontSize: 20,
                  fontWeight: FontWeight.w600,
                ),
              ),
              const SizedBox(height: 12),
              Text(
                lang,
                textAlign: TextAlign.center,
                style: TextStyle(color: MossChrome.of(context).muted),
              ),
            ],
          ),
        ),
      );
    }
    final reading = _Reading(
      file: f,
      clients: clients,
      at: widget.library?.at ?? widget.at,
      title: title,
      viewer: viewer,
      bytes: bytes,
      child: body,
    );
    if (workspace != null) {
      workspace.open(reading);
      return;
    }
    await Navigator.of(context).push<void>(
      MaterialPageRoute<void>(
        builder: (page) => _FileStage(
          reading: reading,
          close: () => Navigator.of(page).pop(),
        ),
      ),
    );
  }
}

class _OfficeViewer extends StatefulWidget {
  const _OfficeViewer({required this.bytes, required this.file});
  final Uint8List bytes;
  final MossArtifact file;
  @override
  State<_OfficeViewer> createState() => _OfficeViewerState();
}

class _OfficeViewerState extends State<_OfficeViewer> {
  late final Widget _doc = _read();
  Widget _read() {
    final ext = _ext(widget.file);
    try {
      if (ext == 'docx' || ext == 'pptx') {
        final text = ext == 'docx'
            ? workspaceDocxPreviewText(widget.bytes)
            : workspacePptxPreviewText(widget.bytes);
        return SingleChildScrollView(
          padding: const EdgeInsets.all(22),
          child: SelectableText(
            text,
            style: const TextStyle(height: 1.8, fontSize: 16),
          ),
        );
      }
      final rows = workspaceSpreadsheetPreviewRows(
        widget.bytes,
        widget.file.name,
      ).take(300).toList();
      if (rows.isEmpty) throw const FormatException();
      final columns = rows
          .fold<int>(0, (n, row) => row.length > n ? row.length : n)
          .clamp(1, 48);
      return SingleChildScrollView(
        scrollDirection: Axis.horizontal,
        child: SizedBox(
          width: columns * 158.0,
          child: ListView.builder(
            itemCount: rows.length,
            itemBuilder: (context, i) => Row(
              children: [
                for (int col = 0; col < columns; col++)
                  Container(
                    width: 158,
                    height: 48,
                    padding: const EdgeInsets.all(8),
                    decoration: BoxDecoration(
                      color: i == 0
                          ? const Color(0x222cddb4)
                          : Colors.transparent,
                      border: Border.all(
                        color: const Color(0x22a8c6de),
                        width: .5,
                      ),
                    ),
                    child: SelectableText(
                      col < rows[i].length ? rows[i][col] : '',
                      maxLines: 1,
                      style: TextStyle(color: i == 0
                          ? MossChrome.of(context).accent
                          : MossChrome.of(context).ink),
                    ),
                  ),
              ],
            ),
          ),
        ),
      );
    } catch (_) {
      return Center(
        child: Text(
          _label(
            context,
            '无法解析文档，请下载原件查看。',
            'Cannot parse this document. Download the original.',
            'Téléchargez le document original.',
          ),
        ),
      );
    }
  }

  @override
  Widget build(BuildContext context) => _doc;
}

class _Paper extends StatelessWidget {
  const _Paper({required this.child});
  final Widget child;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) {
      final margin = box.maxWidth < 480 ? 16.0 : 28.0;
      final theme = Theme.of(context);
      final colors = MossChrome.of(context);
      return Align(
        alignment: Alignment.topCenter,
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 896),
          child: Padding(
            padding: EdgeInsets.fromLTRB(margin, 12, margin, 0),
            child: Theme(
              data: theme.copyWith(
                textTheme: theme.textTheme.copyWith(
                  bodySmall: theme.textTheme.bodySmall?.copyWith(
                    fontSize: 13.5, height: 1.55, color: colors.text,
                  ),
                  bodyMedium: theme.textTheme.bodyMedium?.copyWith(
                    fontSize: 15.5, height: 1.7, color: colors.ink,
                  ),
                ),
              ),
              child: child,
            ),
          ),
        ),
      );
    },
  );
}

/// Own the reading session above the lazy message list. Scrolling the source
/// bubble out of view must not invalidate an open document or its export.
class MossFileWorkspace extends StatefulWidget {
  const MossFileWorkspace({super.key, required this.child});
  final Widget child;

  @override
  State<MossFileWorkspace> createState() => _MossFileWorkspaceState();
}

class _MossFileWorkspaceState extends State<MossFileWorkspace> {
  int ticket = 0;
  int beginOpen() => ++ticket;
  _Reading? _reading;
  bool _expanded = false;
  double _fraction = .57;

  void open(_Reading reading) => setState(() {
    _reading = reading;
    _expanded = false;
  });

  void _close() => setState(() {
    ++ticket;
    _reading = null;
    _expanded = false;
  });

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) {
      final reading = _reading;
      final wide = box.maxWidth >= 900;
      final split = reading != null && wide && !_expanded;
      final hidden = reading != null && !split;
      final width = split
          ? (box.maxWidth * _fraction).clamp(480.0, box.maxWidth - 400).toDouble()
          : box.maxWidth;
      final colors = MossChrome.of(context);
      return PopScope(
        canPop: reading == null,
        onPopInvokedWithResult: (popped, _) {
          if (!popped && _reading != null) _close();
        },
        child: CallbackShortcuts(
          bindings: {
            if (reading != null)
              const SingleActivator(LogicalKeyboardKey.escape): _close,
          },
          child: Stack(
            fit: StackFit.expand,
            children: [
              Positioned.fill(
                right: split ? width : 0,
                child: Offstage(
                  offstage: hidden,
                  child: ExcludeFocus(
                    excluding: hidden,
                    child: TickerMode(enabled: !hidden, child: widget.child),
                  ),
                ),
              ),
              if (reading != null)
                Positioned(
                  right: 0, top: 0, bottom: 0, width: width,
                  child: DecoratedBox(
                    decoration: BoxDecoration(
                      border: Border(left: BorderSide(color: colors.edge)),
                    ),
                    child: Padding(
                      padding: EdgeInsets.only(left: split ? 1 : 0),
                      child: _FileStage(
                        key: ObjectKey(reading),
                        reading: reading,
                        expanded: _expanded,
                        toggle: wide
                            ? () => setState(() => _expanded = !_expanded)
                            : null,
                        close: _close,
                      ),
                    ),
                  ),
                ),
              if (split)
                Positioned(
                  right: width - 5, top: 0, bottom: 0, width: 10,
                  child: MouseRegion(
                    cursor: SystemMouseCursors.resizeColumn,
                    child: GestureDetector(
                      key: const ValueKey('moss-reader-divider'),
                      behavior: HitTestBehavior.opaque,
                      onHorizontalDragUpdate: (event) => setState(() {
                        _fraction = ((box.maxWidth * _fraction)
                            .clamp(480.0, box.maxWidth - 400) - event.delta.dx)
                            .clamp(480.0, box.maxWidth - 400) / box.maxWidth;
                      }),
                      onDoubleTap: () => setState(() => _fraction = .57),
                      child: Center(
                        child: Container(
                          width: 3, height: 34,
                          decoration: BoxDecoration(
                            color: colors.muted.withValues(alpha: .48),
                            borderRadius: BorderRadius.circular(3),
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
            ],
          ),
        ),
      );
    },
  );
}

class _Reading {
  const _Reading({
    required this.file,
    required this.clients,
    required this.at,
    required this.title,
    required this.viewer,
    required this.bytes,
    required this.child,
  });

  final MossArtifact file;
  final GeneratedCoreProxyClients clients;
  final int? at;
  final String title, viewer;
  final Uint8List bytes;
  final Widget child;
}

class _FileStage extends StatefulWidget {
  const _FileStage({
    super.key,
    required this.reading,
    required this.close,
    this.toggle,
    this.expanded = false,
  });

  final _Reading reading;
  final VoidCallback close;
  final VoidCallback? toggle;
  final bool expanded;

  @override
  State<_FileStage> createState() => _FileStageState();
}

class _FileStageState extends State<_FileStage> {
  bool _info = false;
  final _progress = ValueNotifier<double>(0);

  @override
  void dispose() {
    _progress.dispose();
    super.dispose();
  }

  String tr(String zh, String en, String fr) => _label(context, zh, en, fr);

  Widget _details(MossChrome colors) {
    final doc = widget.reading;
    final file = doc.file;
    Widget field(String label, String text) => Padding(
      padding: const EdgeInsets.only(top: 20),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(label, style: TextStyle(color: colors.muted, fontSize: 12)),
          const SizedBox(height: 5),
          SelectableText(text, style: TextStyle(color: colors.text, height: 1.55)),
        ],
      ),
    );
    return SingleChildScrollView(
      primary: false,
      padding: const EdgeInsets.all(24),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SelectableText(file.name, style: TextStyle(
            color: colors.ink, fontSize: 17, fontWeight: FontWeight.w600,
          )),
          const SizedBox(height: 10),
          Text('${_ext(file).toUpperCase()}   ·   ${_byteSize(doc.bytes.length)}',
              style: TextStyle(color: colors.accent)),
          if (file.worker case final String worker) ...[
            const SizedBox(height: 14),
            _SourceDevice(space: DeviceSpaceState.of(doc.clients), worker: worker),
          ],
          if (doc.at case final int at)
            field(tr('消息时间', 'Message date', 'Date du message'),
                '${mossDay(context, at)} · ${mossClock(at)}'),
          field(tr('原始路径', 'Source path', 'Chemin source'), file.path),
          if (file.version case final String version)
            field(tr('交付版本 · SHA-256', 'Version · SHA-256', 'Version · SHA-256'), version),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final doc = widget.reading;
    final file = doc.file;
    final colors = MossChrome.of(context);
    final tint = colors.dark ? _hue(file) : colors.accent;
    final detail = tr('文件信息', 'File details', 'Détails du fichier');
    Widget control(String label, IconData icon, VoidCallback tap, {bool active = false}) =>
        Tooltip(
          message: label,
          child: MossPress(
            label: label,
            minimumSize: 38,
            onTap: tap,
            child: DecoratedBox(
              decoration: BoxDecoration(
                shape: BoxShape.circle,
                color: active ? colors.selected : Colors.transparent,
              ),
              child: Icon(icon, size: 20, color: active ? colors.accent : colors.text),
            ),
          ),
        );
    final actions = OutputFileActions(
      name: file.name,
      mime: file.mime,
      color: colors.text,
      read: () async {
        await _checkExport(context, doc.clients, file, doc.viewer);
        return doc.bytes;
      },
    );
    return CallbackShortcuts(
      bindings: {const SingleActivator(LogicalKeyboardKey.escape): widget.close},
      child: Focus(
        autofocus: true,
        child: ScaffoldMessenger(
          child: Scaffold(
            key: const ValueKey('moss-file-reader'),
            backgroundColor: colors.canvas,
            body: SafeArea(
              child: LayoutBuilder(builder: (context, box) {
                final compact = box.maxWidth < 470;
                return Column(children: [
                  Container(
                    padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 9),
                    decoration: BoxDecoration(
                      gradient: LinearGradient(colors: [
                        Color.alphaBlend(tint.withValues(alpha: .065), colors.sidebar),
                        colors.sidebar,
                      ]),
                    ),
                    child: Row(children: [
                      if (!compact) ...[
                        Container(
                          width: 34, height: 34,
                          decoration: BoxDecoration(
                            borderRadius: BorderRadius.circular(10),
                            color: tint.withValues(alpha: .12),
                          ),
                          child: Icon(_glyph(file), color: tint, size: 19),
                        ),
                        const SizedBox(width: 10),
                      ],
                      Expanded(
                        child: Tooltip(
                          message: file.name,
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Text(doc.title, maxLines: 1, overflow: TextOverflow.ellipsis,
                                style: TextStyle(color: colors.ink, fontSize: 14,
                                    fontWeight: FontWeight.w600)),
                              if (!compact)
                                Text('${_ext(file).toUpperCase()}  ·  ${_byteSize(doc.bytes.length)}',
                                  maxLines: 1, overflow: TextOverflow.ellipsis,
                                  style: TextStyle(color: colors.muted, fontSize: 11)),
                            ],
                          ),
                        ),
                      ),
                      const SizedBox(width: 4),
                      if (!compact) actions,
                      control(detail, Icons.info_outline_rounded,
                          () => setState(() => _info = !_info), active: _info),
                      if (widget.toggle case final VoidCallback toggle)
                        control(
                          widget.expanded
                              ? tr('还原', 'Restore', 'Restaurer')
                              : tr('全屏阅读', 'Full screen', 'Plein écran'),
                          widget.expanded ? Icons.fullscreen_exit_rounded : Icons.fullscreen_rounded,
                          toggle,
                        ),
                      control(MaterialLocalizations.of(context).closeButtonTooltip,
                          Icons.close_rounded, widget.close),
                    ]),
                  ),
                  SizedBox(
                    height: 2,
                    child: ColoredBox(
                      color: colors.edge,
                      child: Align(
                        alignment: Alignment.centerLeft,
                        child: ValueListenableBuilder<double>(
                          valueListenable: _progress,
                          builder: (_, progress, bar) => FractionallySizedBox(
                            widthFactor: progress,
                            child: bar,
                          ),
                          child: ColoredBox(color: tint, child: const SizedBox.expand()),
                        ),
                      ),
                    ),
                  ),
                  Expanded(
                    child: Stack(fit: StackFit.expand, children: [
                      NotificationListener<ScrollNotification>(
                        onNotification: (event) {
                          final metrics = event.metrics;
                          if (event.depth == 0 && metrics.axis == Axis.vertical &&
                              metrics.maxScrollExtent > 0 && metrics.maxScrollExtent.isFinite) {
                            final p = (metrics.pixels / metrics.maxScrollExtent).clamp(0.0, 1.0).toDouble();
                            _progress.value = p;
                          }
                          return false;
                        },
                        child: Offstage(
                          offstage: _info,
                          child: ExcludeFocus(excluding: _info, child: doc.child),
                        ),
                      ),
                      if (_info)
                        ColoredBox(color: colors.sidebar, child: _details(colors)),
                    ]),
                  ),
                  if (compact) ...[
                    Divider(height: 1, color: colors.edge),
                    Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 14),
                      child: Row(children: [
                        Expanded(
                          child: Text('${_ext(file).toUpperCase()}   ·   ${_byteSize(doc.bytes.length)}',
                            maxLines: 1, overflow: TextOverflow.ellipsis,
                            style: TextStyle(color: tint, fontSize: 12)),
                        ),
                        actions,
                      ]),
                    ),
                  ],
                ]);
              }),
            ),
          ),
        ),
      ),
    );
  }
}
