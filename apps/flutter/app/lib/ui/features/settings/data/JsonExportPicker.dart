// ignore_for_file: file_names

part of 'DataSettingsPanel.dart';

/// Lets the user select conversations to export as JSON.
Future<List<ChatHistoryListItem>?> _pickJsonChats(
  BuildContext context,
  List<ChatHistoryListItem> items,
) {
  final l10n = context.l10n;
  final localizations = MaterialLocalizations.of(context);
  return _pickJsonItems(
    context,
    items,
    title: l10n.settingsDataExportChatJson,
    icon: Icons.chat_bubble_outline_rounded,
    label: (chat) => chat.title,
    detail: (chat) {
      final date = DateTime.fromMillisecondsSinceEpoch(
        int.parse(chat.updatedAt),
      );
      return [
        ?chat.workspaceName,
        localizations.formatMediumDate(date),
        l10n.settingsDataJsonMessageCount(chat.messageCount),
      ].join(' · ');
    },
  );
}

/// Lets the user select provider models to export as JSON.
Future<List<JsonModelOption>?> _pickJsonModels(
  BuildContext context,
  List<JsonModelOption> items,
) => _pickJsonItems(
  context,
  items,
  title: context.l10n.settingsDataExportModelJson,
  icon: Icons.smart_toy_outlined,
  label: (model) => model.selection.modelId,
  detail: (model) => model.providerName,
);

/// Keeps selections across searches and returns them in the original order.
Future<List<T>?> _pickJsonItems<T>(
  BuildContext context,
  List<T> items, {
  required String title,
  required IconData icon,
  required String Function(T) label,
  required String Function(T) detail,
}) {
  final l10n = context.l10n;
  final rows = items.indexed
      .map((entry) {
        final (index, item) = entry;
        final name = label(item);
        final subtitle = detail(item);
        return (
          index: index,
          item: item,
          name: name,
          subtitle: subtitle,
          searchText: '$name\n$subtitle'.toLowerCase(),
        );
      })
      .toList(growable: false);
  final selected = <int>{};
  var visible = rows;

  return showDialog<List<T>>(
    context: context,
    builder: (dialogContext) => Dialog(
      backgroundColor: Colors.transparent,
      elevation: 0,
      insetPadding: EdgeInsets.zero,
      child: SatinModalShell(
        semanticLabel: title,
        width: 440,
        height: 480,
        animateDimensions: false,
        child: StatefulBuilder(
          builder: (context, setState) {
            final theme = Theme.of(context);
            final satin = SettingsSatinPalette.of(theme);
            final canSelectAll = visible.any(
              (row) => !selected.contains(row.index),
            );
            return Padding(
              padding: const EdgeInsets.all(16),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Expanded(
                    child: CustomScrollView(
                      slivers: [
                        SliverToBoxAdapter(
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            children: [
                              Text(title, style: theme.textTheme.titleMedium),
                              const SizedBox(height: 12),
                              TextField(
                                decoration:
                                    satinFieldDecoration(
                                      context,
                                      label: l10n.search,
                                      satin: satin,
                                    ).copyWith(
                                      prefixIcon: const Icon(
                                        Icons.search_rounded,
                                      ),
                                    ),
                                onChanged: (value) => setState(() {
                                  final query = value.trim().toLowerCase();
                                  visible = rows
                                      .where(
                                        (row) => row.searchText.contains(query),
                                      )
                                      .toList(growable: false);
                                }),
                              ),
                              const SizedBox(height: 8),
                              Wrap(
                                spacing: 8,
                                runSpacing: 8,
                                children: [
                                  SatinModalActionButton(
                                    label: l10n.settingsDataJsonSelectAll,
                                    onPressed: canSelectAll
                                        ? () => setState(
                                            () => selected.addAll(
                                              visible.map((row) => row.index),
                                            ),
                                          )
                                        : null,
                                  ),
                                  SatinModalActionButton(
                                    label: l10n.settingsDataJsonClear,
                                    onPressed: selected.isEmpty
                                        ? null
                                        : () => setState(selected.clear),
                                  ),
                                ],
                              ),
                              const SizedBox(height: 8),
                            ],
                          ),
                        ),
                        if (visible.isEmpty)
                          SliverToBoxAdapter(
                            child: Padding(
                              padding: const EdgeInsets.symmetric(vertical: 24),
                              child: Text(
                                l10n.settingsDataJsonNothingFound,
                                textAlign: TextAlign.center,
                              ),
                            ),
                          )
                        else
                          SliverList.separated(
                            itemCount: visible.length,
                            separatorBuilder: (_, _) =>
                                const SizedBox(height: 6),
                            itemBuilder: (context, index) {
                              final row = visible[index];
                              final checked = selected.contains(row.index);
                              return MergeSemantics(
                                key: ValueKey(row.index),
                                child: Semantics(
                                  checked: checked,
                                  child: SatinActionTile(
                                    icon: icon,
                                    title: row.name,
                                    subtitle: row.subtitle,
                                    selected: checked,
                                    trailing: Icon(
                                      checked
                                          ? Icons.check_box_rounded
                                          : Icons
                                                .check_box_outline_blank_rounded,
                                      color: checked
                                          ? theme.colorScheme.primary
                                          : theme.colorScheme.onSurfaceVariant,
                                      size: 18,
                                    ),
                                    onTap: () => setState(() {
                                      if (!selected.add(row.index)) {
                                        selected.remove(row.index);
                                      }
                                    }),
                                  ),
                                ),
                              );
                            },
                          ),
                      ],
                    ),
                  ),
                  const SizedBox(height: 12),
                  Wrap(
                    alignment: WrapAlignment.end,
                    spacing: 8,
                    runSpacing: 8,
                    children: [
                      SatinModalActionButton(
                        label: l10n.cancel,
                        onPressed: () => Navigator.of(dialogContext).pop(),
                      ),
                      SatinModalActionButton(
                        label: l10n.settingsDataJsonExportSelected(
                          selected.length,
                        ),
                        primary: true,
                        onPressed: selected.isEmpty
                            ? null
                            : () => Navigator.of(dialogContext).pop([
                                for (final row in rows)
                                  if (selected.contains(row.index)) row.item,
                              ]),
                      ),
                    ],
                  ),
                ],
              ),
            );
          },
        ),
      ),
    ),
  );
}
