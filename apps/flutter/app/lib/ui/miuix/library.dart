import 'package:flutter/widgets.dart';
import 'package:flutter_miuix/miuix.dart';
import '../../core/proxy/generated/CoreProxyModels.g.dart' as core;
import '../../l10n/AppLocalization.dart';
import '../features/chat/viewmodel/ChatViewModel.dart';
import 'controls.dart';
import 'editor.dart';

class HistoryPage extends StatefulWidget {
  const HistoryPage({
    super.key,
    required this.model,
    required this.items,
    required this.select,
  });
  final ChatViewModel model;
  final List<core.ChatHistoryListItem>? items;
  final ValueChanged<String?> select;
  @override
  State<HistoryPage> createState() => _HistoryState();
}

class _HistoryState extends State<HistoryPage> {
  final search = TextEditingController();
  @override
  void dispose() {
    search.dispose();
    super.dispose();
  }

  Future<void> actions(core.ChatHistoryListItem item) async {
    final api = widget.model.chatCore;
    final l = context.l10n;
    final action = await osSheet<String>(
      context,
      item.title,
      (ctx) => Column(
        children: [
          MiuixBasicComponent(
            title: item.pinned ? l.unpin : l.pin,
            onClick: () => Navigator.pop(ctx, 'pin'),
          ),
          MiuixBasicComponent(
            title: item.locked ? l.unlock : l.lock,
            onClick: () => Navigator.pop(ctx, 'lock'),
          ),
          MiuixBasicComponent(
            title: l.workspaceFileRename,
            onClick: () => Navigator.pop(ctx, 'rename'),
          ),
          if (!item.locked)
            MiuixBasicComponent(
              title: l.delete,
              onClick: () => Navigator.pop(ctx, 'delete'),
            ),
        ],
      ),
    );
    if (!mounted) return;
    switch (action) {
      case 'pin':
        await api.updateChatPinned(chatId: item.id, pinned: !item.pinned);
      case 'rename':
        final title = await editValue(
          context,
          l.workspaceFileRename,
          initial: item.title,
        );
        if (title != null) {
          await api.updateChatTitle(chatId: item.id, title: title);
        }
      case 'lock':
        await api.updateChatLocked(chatId: item.id, locked: !item.locked);
      case 'delete':
        if (await confirmAction(context, item.title, l.delete)) {
          await api.deleteChatHistory(chatId: item.id);
        }
    }
  }

  @override
  Widget build(BuildContext context) {
    final list = widget.items;
    if (list == null) {
      return const Center(child: MiuixCircularProgressIndicator());
    }
    final l = context.l10n;
    final query = search.text.trim().toLowerCase();
    final rows = list
        .where(
          (item) =>
              '${item.title} ${item.group ?? ''}'.toLowerCase().contains(query),
        )
        .toList();
    return Column(
      children: [
        Padding(
          padding: const EdgeInsets.all(12),
          child: OsEditor(search, l.search, onChanged: (_) => setState(() {})),
        ),
        Expanded(
          child: rows.isEmpty
              ? Center(child: MiuixText(l.noData))
              : ListView.builder(
                  padding: const EdgeInsets.symmetric(horizontal: 12),
                  itemCount: rows.length,
                  itemBuilder: (ctx, i) {
                    final item = rows[i];
                    return Padding(
                      padding: const EdgeInsets.only(bottom: 8),
                      child: MiuixCard(
                        cornerRadius: 22,
                        feedbackType: MiuixPressFeedbackType.sink,
                        onPressed: () => widget.select(item.id),
                        onLongPress: () => guard(context, () => actions(item)),
                        child: Padding(
                          padding: const EdgeInsets.fromLTRB(15, 12, 8, 12),
                          child: Row(
                            children: [
                              MiuixIcon(
                                vector: item.pinned
                                    ? MiuixIcons.os4.pin
                                    : MiuixIcons.os4.messages,
                                size: 23,
                              ),
                              const SizedBox(width: 12),
                              Expanded(
                                child: Column(
                                  crossAxisAlignment: CrossAxisAlignment.start,
                                  children: [
                                    MiuixText(
                                      item.title.isEmpty
                                          ? l.aiChat
                                          : item.title,
                                      maxLines: 1,
                                      overflow: TextOverflow.ellipsis,
                                    ),
                                    MiuixText(
                                      [
                                        ?item.group,
                                        item.updatedAt.split('T').first,
                                      ].join(' · '),
                                      style: MiuixTheme.of(
                                        ctx,
                                      ).textStyles.footnote1,
                                      color: MiuixTheme.of(
                                        ctx,
                                      ).colors.onSurfaceSecondary,
                                      maxLines: 1,
                                      overflow: TextOverflow.ellipsis,
                                    ),
                                  ],
                                ),
                              ),
                              OsAction(
                                MiuixIcons.os4.more,
                                l.extensionsMore,
                                () => guard(context, () => actions(item)),
                              ),
                            ],
                          ),
                        ),
                      ),
                    );
                  },
                ),
        ),
      ],
    );
  }
}

class ToolLibrary extends StatefulWidget {
  const ToolLibrary({super.key, required this.model});
  final ChatViewModel model;
  @override
  State<ToolLibrary> createState() => _ToolsState();
}

class _ToolsState extends State<ToolLibrary> {
  final search = TextEditingController();
  @override
  void dispose() {
    search.dispose();
    super.dispose();
  }

  late final packages = widget.model.clients.application.packageManager();
  late var loaded = load();
  final changing = <String>{};
  Future<(Map<String, core.ToolPackage>, Set<String>)> load() async => (
    await packages.getTopLevelAvailablePackages(),
    (await packages.getEnabledPackageNames()).toSet(),
  );
  String localized(core.LocalizedText text) {
    final values = text.values;
    return values[Localizations.localeOf(context).languageCode] ??
        values['en'] ??
        values.values.firstOrNull ??
        '';
  }

  void reload() {
    setState(() {
      loaded = load();
    });
  }

  Future<void> toggle(String name, bool enabled) async {
    if (!changing.add(name)) return;
    setState(() {});
    try {
      if (enabled) {
        await packages.enablePackage(packageName: name);
      } else {
        await packages.disablePackage(packageName: name);
      }
    } finally {
      changing.remove(name);
      if (mounted) {
        reload();
      }
    }
  }

  Future<void> details(core.ToolPackage item) => osSheet<void>(
    context,
    localized(item.displayName).isEmpty
        ? item.name
        : localized(item.displayName),
    (ctx) => Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        MiuixText(localized(item.description)),
        const SizedBox(height: 10),
        MiuixText(
          [
            item.isBuiltIn ? ctx.l10n.builtIn : ctx.l10n.external,
            if (item.category.isNotEmpty) item.category,
          ].join(' · '),
          style: MiuixTheme.of(ctx).textStyles.footnote1,
        ),
        if (item.supportedPlatforms case final platforms?
            when platforms.isNotEmpty)
          MiuixText(platforms.join(' · ')),
        const SizedBox(height: 10),
        MiuixText(
          '${ctx.l10n.tools} · ${item.tools.length}',
          style: MiuixTheme.of(ctx).textStyles.subtitle,
        ),
        for (final tool in item.tools)
          MiuixBasicComponent(
            title:
                tool.display?.label[Localizations.localeOf(ctx).languageCode] ??
                tool.name,
            summary: localized(tool.description),
          ),
        if (item.author.isNotEmpty)
          MiuixText(
            item.author.join(' · '),
            style: MiuixTheme.of(ctx).textStyles.footnote1,
          ),
      ],
    ),
  );

  @override
  Widget build(BuildContext context) => FutureBuilder(
    future: loaded,
    builder: (context, snapshot) {
      final data = snapshot.data;
      if (snapshot.hasError) {
        return Center(
          child: MiuixTextButton(context.l10n.retry, onPressed: reload),
        );
      }
      if (data == null) {
        return const Center(child: MiuixCircularProgressIndicator());
      }
      if (data.$1.isEmpty) return Center(child: MiuixText(context.l10n.noData));
      final query = search.text.trim().toLowerCase();
      final names = data.$1.keys.where((name) {
        if (query.isEmpty) return true;
        final item = data.$1[name]!;
        return [
          name,
          localized(item.displayName),
          localized(item.description),
          for (final tool in item.tools) tool.name,
        ].any((value) => value.toLowerCase().contains(query));
      }).toList()..sort();
      return Column(
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(12, 8, 12, 0),
            child: OsEditor(
              search,
              context.l10n.attachmentPackageSearchPlaceholder,
              onChanged: (_) => setState(() {}),
            ),
          ),
          Expanded(
            child: names.isEmpty
                ? Center(
                    child: MiuixText(context.l10n.attachmentPackageSearchEmpty),
                  )
                : ListView.builder(
                    padding: const EdgeInsets.all(12),
                    itemCount: names.length,
                    itemBuilder: (ctx, i) {
                      final name = names[i];
                      final item = data.$1[name]!;
                      final title = localized(item.displayName);
                      return Padding(
                        padding: const EdgeInsets.only(bottom: 10),
                        child: Row(
                          children: [
                            Expanded(
                              child: MiuixCard(
                                child: MiuixSwitchPreference(
                                  title: title.isEmpty ? name : title,
                                  summary: localized(item.description),
                                  value: data.$2.contains(name),
                                  enabled: !changing.contains(name),
                                  onChanged: (value) =>
                                      guard(ctx, () => toggle(name, value)),
                                ),
                              ),
                            ),
                            OsAction(
                              MiuixIcons.os4.info,
                              context.l10n.toolDetailsExpandHint,
                              () => details(item),
                            ),
                          ],
                        ),
                      );
                    },
                  ),
          ),
        ],
      );
    },
  );
}
