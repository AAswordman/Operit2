// ignore_for_file: file_names
part of 'MossResultCards.dart';

String _ext(MossArtifact f) => f.name.split('.').last.toLowerCase();
int _fileCategory(MossArtifact file) {
  if (file.image) return 3;
  if (file.mime == 'text/html') return 2;
  if (file.mime.startsWith('video/') || file.mime.startsWith('audio/')) {
    return 4;
  }
  return 1;
}

Color _hue(MossArtifact f) => switch (_fileCategory(f)) {
  2 => mossMint,
  3 => mossLilac,
  4 => mossGold,
  _ => switch (_ext(f)) {
    'pdf' || 'pptx' => mossRose,
    'xlsx' || 'csv' || 'tsv' => mossMint,
    _ => mossSky,
  },
};
IconData _glyph(MossArtifact f) => switch (_fileCategory(f)) {
  2 => Icons.language_rounded,
  3 => Icons.image_outlined,
  4 =>
    f.mime.startsWith('audio/')
        ? Icons.graphic_eq_rounded
        : Icons.movie_outlined,
  _ => switch (_ext(f)) {
    'pdf' => Icons.picture_as_pdf_outlined,
    'xlsx' || 'csv' || 'tsv' => Icons.table_chart_outlined,
    'pptx' => Icons.slideshow_rounded,
    'zip' || 'tar' || 'gz' => Icons.folder_zip_outlined,
    'json' || 'xml' || 'js' || 'py' || 'dart' => Icons.code_rounded,
    _ => Icons.article_outlined,
  },
};
String _byteSize(int n) => n < 1024
    ? '$n B'
    : n < 1048576
    ? '${(n / 1024).toStringAsFixed(1)} KB'
    : '${(n / 1048576).toStringAsFixed(1)} MB';

class _Cover {
  const _Cover({
    this.title = '',
    this.lines = const [],
    this.image,
    this.paper,
    this.headline,
  });
  final Color? paper, headline;
  final String title;
  final List<String> lines;
  final Uint8List? image;
}

// Queue only the cards close to the viewport. Discard queued work when the
// underlying occurrence scrolls away or the results page is refreshed.
class _CoverQueue {
  int _active = 0;
  final _pending = Queue<void Function()>();
  Future<_Cover?> run(Future<_Cover?> Function() work) {
    final result = Completer<_Cover?>();
    void start() {
      _active++;
      work().then(result.complete, onError: result.completeError).whenComplete(
        () {
          _active--;
          if (_pending.isNotEmpty) _pending.removeFirst()();
        },
      );
    }

    if (_active < 2) {
      start();
    } else {
      _pending.add(start);
    }
    return result.future;
  }

  int epoch = 0;
  void clear() {
    epoch++;
  }
}

class _CoverRequest {
  const _CoverRequest(this.queue, this.clients, this.local, this.at);
  final _CoverQueue queue;
  final GeneratedCoreProxyClients clients;
  final String local;
  final int at;
  Future<_Cover?> load(MossArtifact file, bool Function() attached) {
    final epoch = queue.epoch;
    return queue.run(() async {
      if (!attached() ||
          epoch != queue.epoch ||
          file.bytes == null ||
          file.bytes! > 16 * 1024 * 1024) {
        return null;
      }
      if (!(file.mime.startsWith('text/') ||
          file.image && _ext(file) != 'svg' ||
          const {
            'json',
            'xml',
            'md',
            'txt',
            'docx',
            'xlsx',
            'pptx',
            'yaml',
            'tsv',
            'py',
            'js',
            'dart',
          }.contains(_ext(file)))) {
        return null;
      }
      final Object? reply;
      try {
        reply = await clients.chatRuntimeHolderMain.manageMossNodeSettings(
          command: {
            'kind': 'delivery_preview',
            'nodeId': local,
            'timestamp': at,
            'artifactId': file.artifactId,
            'version': file.version,
          },
        );
      } on CoreLinkError catch (error) {
        const reasons = [
          'Invalid delivery',
          'Missing path',
          'No output library',
          'Not materialized',
          'Different delivery',
          'Incomplete delivery',
          'Delivery source unavailable',
          'This delivery has changed',
          'Invalid node settings command',
          'Reopen results on the current device',
          'Execution permission is no longer available',
        ];
        final reason = reasons
            .where((s) => error.message.contains(s))
            .firstOrNull;
        ClientLogger.w(
          'Result cover rejected (${error.code}, $reason)',
          tag: 'MossCover',
        );
        rethrow;
      }
      if (!attached() ||
          queue.epoch != epoch ||
          reply is! Map ||
          reply['nodeId'] != local ||
          reply['version'] != file.version) {
        return null;
      }
      final data = reply['preview'];
      if (data case {
        'image': String content,
      } when file.image && content.length <= 1400000) {
        return _Cover(image: base64Decode(content));
      }
      if (data case {'sample': String sample} when sample.length <= 24576) {
        return _documentCover(file, sample);
      }
      return null;
    });
  }
}

String _plain(String s, int limit) => s
    .replaceAll(RegExp(r'[\u0000-\u001f\u202a-\u202e\u2066-\u2069\s]+'), ' ')
    .trim()
    .characters
    .take(limit)
    .toString();

_Cover _documentCover(MossArtifact file, String text) {
  String title = '';
  final lines = <String>[];
  if (_fileCategory(file) == 2) {
    final doc = html.parse(text);
    // Sample literal colours, never execute or resolve any CSS resources.
    Color? sample(RegExp re) {
      for (final style in doc.querySelectorAll('style')) {
        final hex = re.firstMatch(style.text)?.group(1);
        if (hex == null) continue;
        final rgb = hex.length == 3
            ? hex.split('').map((s) => '$s$s').join()
            : hex;
        return Color(0xff000000 | int.parse(rgb, radix: 16));
      }
      return null;
    }

    final paper = sample(
      RegExp(
        r'(?:body|html)\s*\{[^}]*?\bbackground(?:-color)?\s*:\s*#([a-f0-9]{6}|[a-f0-9]{3})\b',
        caseSensitive: false,
      ),
    );
    final headingColor = sample(
      RegExp(
        r'\bh1\s*\{[^}]*?\bcolor\s*:\s*#([a-f0-9]{6}|[a-f0-9]{3})\b',
        caseSensitive: false,
      ),
    );
    for (final hidden in doc.querySelectorAll(
      'script, style, template, noscript, [hidden], svg, iframe',
    )) {
      hidden.remove();
    }
    title = _plain(doc.querySelector('title')?.text ?? '', 120);
    final heading = _plain(doc.querySelector('h1')?.text ?? '', 100);
    if (title.isEmpty) title = heading;
    for (final element in doc.querySelectorAll('h1,h2,h3,p,li,th,td,summary')) {
      final value = _plain(element.text, 96);
      if (value.isNotEmpty && value != title && !lines.contains(value)) {
        lines.add(value);
      }
      if (lines.length == 6) break;
    }
    if (lines.isEmpty && doc.body != null) {
      lines.add(_plain(doc.body!.text, 145));
    }
    return _Cover(
      title: title,
      lines: lines,
      paper: paper,
      headline: headingColor,
    );
  } else {
    final md = const {'md', 'markdown'}.contains(_ext(file));
    for (final raw in const LineSplitter().convert(text)) {
      final line = raw.trim();
      if (line.isEmpty) continue;
      if (title.isEmpty && md && line.startsWith('# ')) {
        title = _plain(line.substring(2), 110);
        continue;
      }
      if (title.isEmpty && const {'docx', 'pptx'}.contains(_ext(file))) {
        title = _plain(line, 90);
        continue;
      }
      if (lines.length < 6) {
        lines.add(_plain(line.replaceFirst(RegExp(r'^#{1,6}\s+'), ''), 110));
      }
      if (lines.length >= 6 && (!md || title.isNotEmpty)) break;
    }
  }
  return _Cover(title: title, lines: lines);
}

class _CoverArt extends StatelessWidget {
  const _CoverArt(this.file, this.cover);
  final MossArtifact file;
  final _Cover? cover;
  @override
  Widget build(BuildContext context) {
    final c = cover;
    final tint = _hue(file);
    final web = _fileCategory(file) == 2;
    final paper = web
        ? c?.paper ?? const Color(0xff0e2235)
        : const Color(0xffe3edf7);
    final light = paper.computeLuminance() > .42;
    final ink = light ? const Color(0xff253d50) : mossWhite;
    final headline = c?.headline;
    final accent =
        headline != null &&
            (headline.computeLuminance() - paper.computeLuminance()).abs() > .38
        ? headline
        : light
        ? const Color(0xff163451)
        : mossMint;
    final caption = c != null && c.title.isNotEmpty ? c.title : file.name;
    final detail = c?.lines ?? const <String>[];
    return ExcludeSemantics(
      child: ClipRRect(
        borderRadius: BorderRadius.circular(15),
        child: DecoratedBox(
          decoration: BoxDecoration(
            gradient: RadialGradient(
              center: const Alignment(.35, -.25),
              radius: 1.1,
              colors: [
                Color.alphaBlend(
                  tint.withValues(alpha: .34),
                  const Color(0xff163048),
                ),
                const Color(0xff081628),
              ],
            ),
          ),
          child: Stack(
            fit: StackFit.expand,
            children: [
              if (c?.image != null)
                Image.memory(
                  c!.image!,
                  fit: BoxFit.cover,
                  alignment: Alignment.topCenter,
                  cacheWidth: 480,
                  errorBuilder: (_, _, _) =>
                      Icon(_glyph(file), color: tint, size: 52),
                )
              else if (detail.isNotEmpty || c != null && web)
                Padding(
                  padding: const EdgeInsets.fromLTRB(12, 12, 12, 0),
                  child: FittedBox(
                    fit: BoxFit.cover,
                    alignment: Alignment.topCenter,
                    clipBehavior: Clip.hardEdge,
                    child: Container(
                      width: 370,
                      height: 255,
                      clipBehavior: Clip.antiAlias,
                      decoration: BoxDecoration(
                        color: paper,
                        borderRadius: const BorderRadius.vertical(
                          top: Radius.circular(14),
                        ),
                        border: Border.all(
                          color: tint.withValues(alpha: .52),
                          width: 2,
                        ),
                      ),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          if (web)
                            Container(
                              height: 32,
                              color: const Color(0xff29465d),
                              padding: const EdgeInsets.only(left: 15),
                              child: Row(
                                children: [
                                  for (final dot in [
                                    mossRose,
                                    mossGold,
                                    mossMint,
                                  ])
                                    Padding(
                                      padding: const EdgeInsets.only(right: 6),
                                      child: Icon(
                                        Icons.circle,
                                        size: 8,
                                        color: dot,
                                      ),
                                    ),
                                  const SizedBox(width: 18),
                                  Container(
                                    width: 212,
                                    height: 15,
                                    decoration: BoxDecoration(
                                      color: const Color(0xff182f42),
                                      borderRadius: BorderRadius.circular(9),
                                    ),
                                  ),
                                ],
                              ),
                            ),
                          Padding(
                            padding: const EdgeInsets.fromLTRB(20, 18, 20, 10),
                            child: Text.rich(
                              TextSpan(text: caption),
                              maxLines: 2,
                              overflow: TextOverflow.ellipsis,
                              textScaler: TextScaler.noScaling,
                              style: TextStyle(
                                color: accent,
                                fontSize: 23,
                                height: 1.28,
                                fontWeight: FontWeight.w700,
                              ),
                            ),
                          ),
                          Expanded(
                            child: Padding(
                              padding: const EdgeInsets.symmetric(
                                horizontal: 20,
                              ),
                              child: Text(
                                detail.join('\n'),
                                maxLines: 6,
                                overflow: TextOverflow.clip,
                                textScaler: TextScaler.noScaling,
                                style: TextStyle(
                                  color: ink,
                                  height: 1.5,
                                  fontSize: 16,
                                ),
                              ),
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),
                )
              else ...[
                for (final (i, d) in [-.3, -.12, .09].indexed)
                  Center(
                    child: Transform.rotate(
                      angle: d,
                      child: Container(
                        width: 78,
                        height: 92,
                        decoration: BoxDecoration(
                          borderRadius: BorderRadius.circular(15),
                          border: Border.all(
                            color: tint.withValues(alpha: .48),
                          ),
                          gradient: LinearGradient(
                            begin: Alignment.topLeft,
                            end: Alignment.bottomRight,
                            colors: [
                              Color.alphaBlend(
                                tint.withValues(alpha: .21 + i * .12),
                                const Color(0xff18334c),
                              ),
                              const Color(0xff152640),
                            ],
                          ),
                        ),
                        child: i < 2
                            ? null
                            : Icon(_glyph(file), color: tint, size: 38),
                      ),
                    ),
                  ),
              ],
            ],
          ),
        ),
      ),
    );
  }
}

extension _GalleryTile on _OutputStripState {
  Widget _libraryCard() {
    final hue = _hue(file);
    return FutureBuilder<_Cover?>(
      future: _art,
      builder: (context, snapshot) {
        final art = snapshot.data;
        final title = art != null && art.title.isNotEmpty ? art.title : _title;
        final cover = _CoverArt(file, art);
        final info = Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: [
            Wrap(
              spacing: 10,
              runSpacing: 6,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                MossTag(
                  _ext(file).characters.take(10).toString().toUpperCase(),
                  hue,
                  icon: _glyph(file),
                ),
                if (file.bytes != null)
                  Text(
                    _byteSize(file.bytes!),
                    style: const TextStyle(color: mossMuted, fontSize: 12),
                  ),
              ],
            ),
            const SizedBox(height: 9),
            Tooltip(
              message: file.path,
              ignorePointer: true,
              child: Text(
                title,
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
                style: const TextStyle(
                  color: mossWhite,
                  fontSize: 18,
                  fontWeight: FontWeight.w600,
                  height: 1.4,
                ),
              ),
            ),
            if (title != file.name)
              Padding(
                padding: const EdgeInsets.only(top: 5),
                child: Text(
                  file.name,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(fontSize: 12, color: mossMuted),
                ),
              ),
            const SizedBox(height: 9),
            Row(
              children: [
                const Icon(Icons.devices_rounded, size: 15, color: mossMuted),
                const SizedBox(width: 5),
                if (file.worker case final String worker)
                  Flexible(
                    child: _SourceDevice(
                      space: DeviceSpaceState.of(widget.clients),
                      worker: worker,
                      compact: true,
                    ),
                  ),
                if (file.version case final String version) ...[
                  const SizedBox(width: 9),
                  Tooltip(
                    message: version,
                    child: Text(
                      '·  v ${version.substring(0, 8)}',
                      style: const TextStyle(color: mossMuted, fontSize: 11),
                    ),
                  ),
                ],
              ],
            ),
          ],
        );
        return Container(
          decoration: mossPlate(hue),
          clipBehavior: Clip.antiAlias,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Builder(
                builder: (context) {
                  final width = MediaQuery.sizeOf(context).width;
                  final wide = width >= 752;
                  return MossPress(
                    onTap: () => _open(),
                    child: Padding(
                      padding: EdgeInsets.all(wide ? 16 : 12),
                      child: wide
                          ? Row(
                              children: [
                                SizedBox(
                                  width: (width * .21).clamp(172, 250),
                                  height: 136,
                                  child: cover,
                                ),
                                const SizedBox(width: 20),
                                Expanded(child: info),
                                const SizedBox(width: 10),
                                Icon(
                                  Icons.north_east_rounded,
                                  size: 19,
                                  color: hue,
                                ),
                              ],
                            )
                          : Column(
                              crossAxisAlignment: CrossAxisAlignment.stretch,
                              children: [
                                AspectRatio(aspectRatio: 1.94, child: cover),
                                const SizedBox(height: 13),
                                info,
                              ],
                            ),
                    ),
                  );
                },
              ),
              SizedBox(
                height: 2,
                child:
                    _busy || snapshot.connectionState == ConnectionState.waiting
                    ? const MemoryProgress()
                    : null,
              ),
              Padding(
                padding: const EdgeInsets.fromLTRB(14, 0, 14, 7),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    const Divider(height: 1, color: Color(0x29b8d8f3)),
                    if (_failure != null)
                      Padding(
                        padding: const EdgeInsets.symmetric(vertical: 8),
                        child: Text(
                          _failure!,
                          style: const TextStyle(color: mossRose, fontSize: 13),
                        ),
                      ),
                    if (_copyViewer case final viewer?)
                      MemoryPill(
                        onPressed: _busy
                            ? null
                            : () => _open(copyViewer: viewer),
                        child: Text(
                          _label(
                            context,
                            '验证并打开本机副本',
                            'Verify and open local copy',
                            'Vérifier et ouvrir la copie locale',
                          ),
                        ),
                      ),
                    Row(
                      children: [
                        Expanded(
                          child: Text(
                            _opening
                                ? _label(
                                    context,
                                    '正在核对文件…',
                                    'Checking file…',
                                    'Vérification…',
                                  )
                                : _status,
                            style: const TextStyle(
                              color: mossMuted,
                              fontSize: 12,
                            ),
                          ),
                        ),
                        MemoryTool(
                          icon: const Icon(Icons.file_download_outlined),
                          tooltip: context.l10n.chatShareSaveFile,
                          onPressed: _busy ? null : () => _export(),
                        ),
                        Builder(
                          builder: (button) => MemoryTool(
                            icon: const Icon(Icons.ios_share_rounded),
                            tooltip: _label(
                              context,
                              '分享文件',
                              'Share file',
                              'Partager le fichier',
                            ),
                            onPressed: _busy
                                ? null
                                : () {
                                    final b =
                                        button.findRenderObject()! as RenderBox;
                                    _export(
                                      shareOrigin:
                                          b.localToGlobal(Offset.zero) & b.size,
                                    );
                                  },
                          ),
                        ),
                      ],
                    ),
                  ],
                ),
              ),
            ],
          ),
        );
      },
    );
  }
}
