// ignore_for_file: file_names
import 'package:flutter/material.dart';
import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../moss/MossPress.dart';
import '../components/SettingsSatinControls.dart';

/// One discovery pass feeds both sections. Each kind has its own default.
class GenerationModelSections extends StatefulWidget {
  const GenerationModelSections({
    super.key,
    required this.clients,
    required this.revision,
  });

  final GeneratedCoreProxyClients clients;
  final Object revision;

  @override
  State<GenerationModelSections> createState() =>
      _GenerationModelSectionsState();
}

class _GenerationModelSectionsState extends State<GenerationModelSections> {
  Map _data = const {};
  Object? _error;
  String? _busy;
  int _revision = 0;

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void didUpdateWidget(GenerationModelSections oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.revision != widget.revision ||
        oldWidget.clients.bridge != widget.clients.bridge) {
      _load();
    }
  }

  Future<void> _load() async {
    final revision = ++_revision;
    try {
      final result = await widget.clients.application.generationModels() as Map;
      if (mounted && revision == _revision) {
        setState(() {
          _data = result;
          _error = null;
        });
      }
    } catch (error) {
      if (mounted && revision == _revision) setState(() => _error = error);
    }
  }

  Future<void> _change(String id, Future<void> Function() action) async {
    if (_busy != null) return;
    setState(() {
      _busy = id;
      _error = null;
    });
    try {
      await action();
      if (mounted) await _load();
    } catch (error) {
      if (mounted) setState(() => _error = error);
    } finally {
      if (mounted) setState(() => _busy = null);
    }
  }

  String _tr(String zh, String en) =>
      Localizations.localeOf(context).languageCode == 'zh' ? zh : en;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [_section('image'), _section('video')],
  );

  Widget _section(String kind) {
    final palette = Theme.of(context).colorScheme;
    final video = kind == 'video';
    final selected = _data[kind] as Map?;
    final providers = (_data['providers'] as List? ?? const [])
        .whereType<Map>();
    final groups = <Widget>[];
    String? summary;
    for (final provider in providers) {
      final id = provider['id'] as String;
      final models = (provider['models'] as List)
          .whereType<Map>()
          .where((m) => m['kind'] == kind)
          .toList();
      final options = <Widget>[];
      for (final model in models) {
        final name = model['id'] as String;
        final active =
            selected?['providerId'] == id && selected?['modelId'] == name;
        if (active) summary = name;
        options.add(
          MossPress(
            key: ValueKey((kind, id, name)),
            label: name,
            selected: active,
            minimumSize: 36,
            onTap: _busy != null
                ? null
                : () => _change(
                    kind,
                    () => widget.clients.application.selectGenerationModel(
                      kind: kind,
                      providerId: active ? '' : id,
                      modelId: active ? '' : name,
                    ),
                  ),
            child: Container(
              padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
              decoration: BoxDecoration(
                color: palette.primary.withValues(alpha: active ? .15 : .035),
                borderRadius: BorderRadius.circular(18),
                border: Border.all(
                  color: active
                      ? palette.primary.withValues(alpha: .65)
                      : palette.outlineVariant,
                ),
              ),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  if (active) ...[
                    Icon(Icons.check_rounded, size: 16, color: palette.primary),
                    const SizedBox(width: 5),
                  ],
                  Flexible(
                    child: Text(
                      name,
                      style: TextStyle(
                        color: active ? palette.primary : palette.onSurface,
                        fontSize: 13,
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
        );
      }
      if (options.isEmpty) continue;
      final refresh = _tr('拉取模型', 'Fetch models');
      groups.add(
        Padding(
          padding: const EdgeInsets.only(bottom: 10),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Row(
                children: [
                  Expanded(
                    child: Text(
                      provider['name'] as String,
                      style: Theme.of(context).textTheme.titleSmall,
                    ),
                  ),
                  MossPress(
                    label: refresh,
                    minimumSize: 38,
                    onTap: _busy != null
                        ? null
                        : () => _change(id, () async {
                            await widget.clients.application
                                .getAvailableProviderModels(providerId: id);
                          }),
                    child: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Icon(
                          Icons.refresh_rounded,
                          size: 16,
                          color: palette.primary,
                        ),
                        const SizedBox(width: 4),
                        Text(
                          _busy == id ? _tr('拉取中…', 'Loading…') : refresh,
                          style: TextStyle(
                            color: palette.primary,
                            fontSize: 12,
                          ),
                        ),
                      ],
                    ),
                  ),
                ],
              ),
              Wrap(spacing: 7, runSpacing: 7, children: options),
            ],
          ),
        ),
      );
    }
    return SatinCollapsibleSectionCard(
      key: ValueKey('generation-$kind'),
      title: video
          ? _tr('生视频模型', 'Video generation')
          : _tr('生图模型', 'Image generation'),
      initiallyExpanded: false,
      summaryChip: summary == null || MediaQuery.sizeOf(context).width < 420
          ? null
          : summary.length > 22
          ? '…${summary.substring(summary.length - 21)}'
          : summary,
      leadingBuilder: (_, expanded, hovered) => SatinAiGlyph(
        kind: video
            ? SatinAiGlyphKind.videoGeneration
            : SatinAiGlyphKind.imageGeneration,
        active: expanded,
        hovered: hovered,
      ),
      children: [
        if (_error != null)
          Text('$_error', style: TextStyle(color: palette.error)),
        if (_data.isNotEmpty && providers.isEmpty)
          Text(_tr('先添加兼容的 LLM 供应商', 'Add a compatible LLM provider first.')),
        if (providers.isNotEmpty && groups.isEmpty)
          Text(
            _tr(
              '暂无匹配模型，请从 LLM 供应商拉取模型。',
              'No matches. Fetch models from an LLM provider.',
            ),
          ),
        if (selected != null && summary == null)
          Text(
            _tr(
              '原模型已不可用，请重新选择',
              'The selected model is unavailable. Choose another.',
            ),
          ),
        ...groups,
      ],
    );
  }
}
