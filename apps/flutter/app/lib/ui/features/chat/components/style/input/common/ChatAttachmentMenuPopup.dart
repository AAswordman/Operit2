// ignore_for_file: file_names

import 'package:operit2/l10n/legacy_ru_ui.dart';
import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/physics.dart';
import 'package:flutter/services.dart';
import 'package:operit_ui/operit_ui.dart';

import '../../../../../../../core/application/PluginHotReload.dart';
import '../../../../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../../../../core/proxy/generated/CoreProxyModels.g.dart'
    as core_proxy;
import '../../../../../../../l10n/generated/app_localizations.dart';
import '../../../../viewmodel/ChatViewModel.dart';
import '../../../../../../common/contributions/ContributionPresentationResult.dart';
import '../../../../../../common/contributions/EmbeddedContributionDialog.dart';
import '../../../../../../common/icons/MaterialIconNameResolver.dart';
import '../../../../../../main/navigation/ToolPkgCatalogChangeBus.dart';
import 'MentionPackageOptions.dart';

/// Delivers a generic attachment completion to the chat that requested it.
typedef ChatAttachmentCompletion =
    Future<void> Function(Object? value, String? expectedChatId);

enum _AttachmentMenuPage { root, packages, workspace, liveContext }

enum _QuickInputKind { file, photo, camera }

class _CachedAttachmentEntries {
  const _CachedAttachmentEntries({required this.entries, required this.routes});

  final List<core_proxy.ToolPkgNavigationEntry> entries;
  final List<core_proxy.ToolPkgUiRoute> routes;
}

class _QuickInputOption {
  const _QuickInputOption({
    required this.kind,
    required this.label,
    required this.onTap,
  });

  final _QuickInputKind kind;
  final String label;
  final VoidCallback onTap;
}

class _LiveContextOption {
  const _LiveContextOption({
    required this.icon,
    required this.title,
    required this.subtitle,
    required this.onTap,
  });

  final IconData icon;
  final String title;
  final String subtitle;
  final VoidCallback onTap;
}

final Expando<Map<String, _CachedAttachmentEntries>>
_cachedAttachmentEntriesByClients =
    Expando<Map<String, _CachedAttachmentEntries>>('attachmentEntries');

final Expando<List<MentionPackageOption>> _cachedPackageOptionsByClients =
    Expando<List<MentionPackageOption>>('attachmentPackageOptions');

final Expando<Map<String, List<core_proxy.WorkspaceFileEntry>>>
_cachedWorkspaceEntriesByClients =
    Expando<Map<String, List<core_proxy.WorkspaceFileEntry>>>(
      'attachmentWorkspaceEntries',
    );

/// Renders context-organized attachment, capability, and extension actions.
class ChatAttachmentMenuPopup extends StatefulWidget {
  /// Creates the shared plus-menu without retaining any plugin business fields.
  const ChatAttachmentMenuPopup({
    super.key,
    required this.clients,
    required this.chatId,
    required this.onDismiss,
    required this.onAttachmentResult,
    required this.onAttachImage,
    required this.onTakePhoto,
    required this.onAttachFile,
    required this.onAttachScreenContent,
    required this.onAttachNotifications,
    required this.onAttachLocation,
    required this.onAttachPackage,
    this.viewModel,
    this.hasBoundWorkspace = false,
    this.onSelectPackage,
    this.onSelectWorkspaceFile,
    this.transitionAnimation,
  });

  final GeneratedCoreProxyClients clients;
  final String? chatId;
  final VoidCallback onDismiss;
  final ChatAttachmentCompletion? onAttachmentResult;
  final VoidCallback? onAttachImage;
  final VoidCallback? onTakePhoto;
  final VoidCallback? onAttachFile;
  final VoidCallback? onAttachScreenContent;
  final VoidCallback? onAttachNotifications;
  final VoidCallback? onAttachLocation;
  final VoidCallback onAttachPackage;
  final ChatViewModel? viewModel;
  final bool hasBoundWorkspace;
  final ValueChanged<String>? onSelectPackage;
  final ValueChanged<String>? onSelectWorkspaceFile;
  final Animation<double>? transitionAnimation;

  /// Creates the state that coordinates inline pages and plugin contributions.
  @override
  State<ChatAttachmentMenuPopup> createState() =>
      _ChatAttachmentMenuPopupState();
}

class _ChatAttachmentMenuPopupState extends State<ChatAttachmentMenuPopup> {
  Future<List<core_proxy.ToolPkgNavigationEntry>>? _entriesFuture;
  List<core_proxy.ToolPkgNavigationEntry>? _cachedEntries;
  List<core_proxy.ToolPkgUiRoute> _registeredRoutes = const [];
  String? _languageCode;
  StreamSubscription<void>? _catalogSubscription;
  bool _opening = false;

  _AttachmentMenuPage _activePage = _AttachmentMenuPage.root;
  bool _navigatingForward = true;

  final TextEditingController _packageSearchController =
      TextEditingController();
  Future<List<MentionPackageOption>>? _packagesFuture;
  List<MentionPackageOption>? _cachedPackages;

  final TextEditingController _workspaceSearchController =
      TextEditingController();
  Future<List<core_proxy.WorkspaceFileEntry>>? _workspaceFuture;
  List<core_proxy.WorkspaceFileEntry>? _cachedWorkspaceEntries;
  Timer? _workspaceSearchDebounce;
  int _workspaceLoadGeneration = 0;

  @override
  void initState() {
    super.initState();
    _catalogSubscription = ToolPkgCatalogChangeBus.listen(_reloadEntries);
    PluginHotReload.revision.addListener(_reloadEntries);
    _packageSearchController.addListener(_onPackageQueryChanged);
    _workspaceSearchController.addListener(_onWorkspaceQueryChanged);
    _cachedPackages = _cachedPackageOptionsByClients[widget.clients];
    if (widget.chatId != null) {
      _cachedWorkspaceEntries =
          _cachedWorkspaceEntriesByClients[widget.clients]?[widget.chatId!];
    }
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final languageCode = Localizations.localeOf(context).languageCode;
    if (_languageCode != languageCode) {
      _languageCode = languageCode;
      final cached =
          _cachedAttachmentEntriesByClients[widget.clients]?[languageCode];
      if (cached != null) {
        _cachedEntries = cached.entries;
        _registeredRoutes = cached.routes;
      }
      _entriesFuture = _loadEntries(languageCode);
    }
  }

  @override
  void didUpdateWidget(covariant ChatAttachmentMenuPopup oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.clients != widget.clients) {
      _cachedEntries = _languageCode == null
          ? null
          : _cachedAttachmentEntriesByClients[widget.clients]?[_languageCode!]
                ?.entries;
      _cachedPackages = _cachedPackageOptionsByClients[widget.clients];
      _packagesFuture = null;
      _reloadEntries();
    }
    if (oldWidget.clients != widget.clients ||
        oldWidget.chatId != widget.chatId) {
      _cachedWorkspaceEntries = widget.chatId == null
          ? null
          : _cachedWorkspaceEntriesByClients[widget.clients]?[widget.chatId!];
      _workspaceFuture = null;
      if (_activePage == _AttachmentMenuPage.workspace) {
        _refreshWorkspaceEntries(_workspaceSearchController.text);
      }
    }
  }

  @override
  void dispose() {
    unawaited(_catalogSubscription?.cancel());
    PluginHotReload.revision.removeListener(_reloadEntries);
    _workspaceSearchDebounce?.cancel();
    _packageSearchController.removeListener(_onPackageQueryChanged);
    _packageSearchController.dispose();
    _workspaceSearchController.removeListener(_onWorkspaceQueryChanged);
    _workspaceSearchController.dispose();
    super.dispose();
  }

  void _onPackageQueryChanged() {
    if (mounted && _activePage == _AttachmentMenuPage.packages) {
      setState(() {});
    }
  }

  void _onWorkspaceQueryChanged() {
    if (!mounted || _activePage != _AttachmentMenuPage.workspace) {
      return;
    }
    _workspaceSearchDebounce?.cancel();
    _workspaceSearchDebounce = Timer(const Duration(milliseconds: 120), () {
      if (mounted && _activePage == _AttachmentMenuPage.workspace) {
        _refreshWorkspaceEntries(_workspaceSearchController.text);
      }
    });
    setState(() {});
  }

  void _openSubpage(_AttachmentMenuPage page) {
    HapticFeedback.selectionClick();
    if (page == _AttachmentMenuPage.packages) {
      _packagesFuture ??= _loadPackageOptions();
    } else if (page == _AttachmentMenuPage.workspace) {
      _refreshWorkspaceEntries(_workspaceSearchController.text);
    }
    setState(() {
      _navigatingForward = true;
      _activePage = page;
    });
  }

  void _returnToRoot() {
    if (_activePage == _AttachmentMenuPage.root) {
      return;
    }
    HapticFeedback.selectionClick();
    setState(() {
      _navigatingForward = false;
      _activePage = _AttachmentMenuPage.root;
    });
  }

  Future<List<MentionPackageOption>> _loadPackageOptions() async {
    final viewModel = widget.viewModel;
    if (viewModel == null) {
      return const <MentionPackageOption>[];
    }
    final options = await loadMentionPackageOptions(viewModel);
    _cachedPackageOptionsByClients[widget.clients] = options;
    _cachedPackages = options;
    return options;
  }

  void _refreshWorkspaceEntries(String rawQuery) {
    final viewModel = widget.viewModel;
    if (viewModel == null) {
      return;
    }
    final query = rawQuery.trim();
    final generation = ++_workspaceLoadGeneration;
    final future = viewModel.listMentionWorkspaceSuggestions(query).then((
      entries,
    ) {
      if (query.isEmpty && widget.chatId != null) {
        final byChat = _cachedWorkspaceEntriesByClients[widget.clients] ??=
            <String, List<core_proxy.WorkspaceFileEntry>>{};
        byChat[widget.chatId!] = entries;
        if (mounted && generation == _workspaceLoadGeneration) {
          _cachedWorkspaceEntries = entries;
        }
      }
      return entries;
    });
    setState(() {
      _workspaceFuture = future;
    });
  }

  /// Reads only the navigation registry's chat_attachments surface.
  Future<List<core_proxy.ToolPkgNavigationEntry>> _loadEntries(
    String languageCode,
  ) async {
    final manager = widget.clients.application.packageManager();
    final results = await Future.wait<Object>(<Future<Object>>[
      manager.getToolPkgNavigationEntries(useEnglish: languageCode == 'en'),
      manager.getToolPkgUiRoutes(
        runtime: 'compose_dsl',
        useEnglish: languageCode == 'en',
      ),
    ]);
    final entries = results[0] as List<core_proxy.ToolPkgNavigationEntry>;
    final routes = results[1] as List<core_proxy.ToolPkgUiRoute>;
    _registeredRoutes = routes;
    final filtered = List<core_proxy.ToolPkgNavigationEntry>.unmodifiable(
      <core_proxy.ToolPkgNavigationEntry>[
        for (final entry in entries)
          if (entry.surface == 'chat_attachments')
            _registeredEntry(entry, routes),
      ],
    );
    final byLanguage = _cachedAttachmentEntriesByClients[widget.clients] ??=
        <String, _CachedAttachmentEntries>{};
    byLanguage[languageCode] = _CachedAttachmentEntries(
      entries: filtered,
      routes: routes,
    );
    return filtered;
  }

  core_proxy.ToolPkgNavigationEntry _registeredEntry(
    core_proxy.ToolPkgNavigationEntry entry,
    List<core_proxy.ToolPkgUiRoute> routes,
  ) {
    final matches = routes.where(
      (route) =>
          route.containerPackageName == entry.containerPackageName &&
          route.routeId == entry.routeId,
    );
    if (matches.length != 1 || entry.action != null) {
      throw StateError(
        'An attachment entry requires exactly one registered UI route: '
        '${entry.containerPackageName}/${entry.entryId}',
      );
    }
    return entry;
  }

  void _reloadEntries() {
    if (!mounted) return;
    final languageCode = _languageCode;
    if (languageCode == null) return;
    setState(() => _entriesFuture = _loadEntries(languageCode));
  }

  Future<void> _presentEntry(core_proxy.ToolPkgNavigationEntry entry) async {
    final receiver = widget.onAttachmentResult;
    if (_opening || receiver == null) return;
    final chatId = widget.chatId;
    final clients = widget.clients;
    final navigator = Navigator.of(context, rootNavigator: true);
    final presentationContext = navigator.overlay!.context;
    final messenger = ScaffoldMessenger.of(context);
    setState(() => _opening = true);
    widget.onDismiss();
    try {
      final route = _registeredRoutes.singleWhere(
        (route) =>
            route.containerPackageName == entry.containerPackageName &&
            route.routeId == entry.routeId,
      );
      if (!presentationContext.mounted) return;
      final result = await showEmbeddedContributionDialog(
        route: route,
        input: entry.params,
        context: presentationContext,
        clients: clients,
        hostState: <String, Object?>{'chatId': chatId},
      );
      if (result?.status == ContributionPresentationStatus.completed) {
        await receiver(result!.value, chatId);
      }
    } catch (error) {
      if (messenger.mounted) {
        messenger.showSnackBar(SnackBar(content: Text((isRussianUi ? 'Не удалось добавить вложение: $error' : '附件操作失败：$error'))));
      }
    } finally {
      if (mounted) setState(() => _opening = false);
    }
  }

  bool _isZh(AppLocalizations l10n) =>
      l10n.localeName.toLowerCase().startsWith('zh');

  List<_QuickInputOption> _availableQuickInputs(AppLocalizations l10n) =>
      <_QuickInputOption>[
        if (widget.onAttachFile != null)
          _QuickInputOption(
            kind: _QuickInputKind.file,
            label: l10n.attachmentFile,
            onTap: widget.onAttachFile!,
          ),
        if (widget.onAttachImage != null)
          _QuickInputOption(
            kind: _QuickInputKind.photo,
            label: l10n.attachmentPhoto,
            onTap: widget.onAttachImage!,
          ),
        if (widget.onTakePhoto != null)
          _QuickInputOption(
            kind: _QuickInputKind.camera,
            label: l10n.attachmentCamera,
            onTap: widget.onTakePhoto!,
          ),
      ];

  List<_LiveContextOption> _availableLiveContexts(AppLocalizations l10n) {
    final zh = _isZh(l10n);
    return <_LiveContextOption>[
      if (widget.onAttachScreenContent != null)
        _LiveContextOption(
          icon: Icons.screenshot_monitor,
          title: l10n.attachmentScreenContent,
          subtitle: (isRussianUi ? 'Сделать снимок экрана и распознать текст' : zh ? '截取当前画面并识别文本' : 'Capture visible screen text'),
          onTap: widget.onAttachScreenContent!,
        ),
      if (widget.onAttachNotifications != null)
        _LiveContextOption(
          icon: Icons.notifications_none_rounded,
          title: l10n.attachmentNotifications,
          subtitle: (isRussianUi ? 'Приложить недавние уведомления устройства' : zh ? '读取当前设备最近通知' : 'Attach recent device notifications'),
          onTap: widget.onAttachNotifications!,
        ),
      if (widget.onAttachLocation != null)
        _LiveContextOption(
          icon: Icons.location_on_outlined,
          title: l10n.attachmentLocation,
          subtitle: (isRussianUi ? 'Получить координаты устройства' : zh ? '获取当前所在位置坐标' : 'Attach current device location'),
          onTap: widget.onAttachLocation!,
        ),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final activeChild = switch (_activePage) {
      _AttachmentMenuPage.root => _buildRootPage(context, l10n),
      _AttachmentMenuPage.packages => _buildPackagesPage(context, l10n),
      _AttachmentMenuPage.workspace => _buildWorkspacePage(context, l10n),
      _AttachmentMenuPage.liveContext => _buildLiveContextPage(context, l10n),
    };

    return CallbackShortcuts(
      bindings: <ShortcutActivator, VoidCallback>{
        if (_activePage != _AttachmentMenuPage.root)
          const SingleActivator(LogicalKeyboardKey.escape): _returnToRoot,
      },
      child: ThemeComposerPopupSurface(
        transitionAnimation: widget.transitionAnimation,
        child: AnimatedSize(
          duration: const Duration(milliseconds: 210),
          curve: Curves.easeOutCubic,
          alignment: Alignment.topCenter,
          child: _InlineMenuPageDeck(
            pageKey: ValueKey<_AttachmentMenuPage>(_activePage),
            forward: _navigatingForward,
            child: activeChild,
          ),
        ),
      ),
    );
  }

  Widget _buildRootPage(BuildContext context, AppLocalizations l10n) {
    final zh = _isZh(l10n);
    final quickInputs = _availableQuickInputs(l10n);
    final liveContexts = _availableLiveContexts(l10n);
    final showWorkspace =
        widget.viewModel != null &&
        widget.hasBoundWorkspace &&
        widget.onSelectWorkspaceFile != null;
    final supportsInlinePackages =
        widget.viewModel != null && widget.onSelectPackage != null;

    return SingleChildScrollView(
      padding: const EdgeInsets.fromLTRB(8, 8, 8, 6),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          if (quickInputs.isNotEmpty) ...<Widget>[
            _sectionLabel(context, (isRussianUi ? 'Ввод' : zh ? '输入' : 'Input')),
            const SizedBox(height: 5),
            _QuickInputTileStrip(
              options: quickInputs,
              transitionAnimation: widget.transitionAnimation,
            ),
            const SizedBox(height: 8),
          ],
          _sectionLabel(context, (isRussianUi ? 'Контекст и инструменты' : zh ? '上下文与能力' : 'Context & Capabilities')),
          const SizedBox(height: 3),
          if (showWorkspace)
            _menuRow(
              index: 1,
              icon: Icons.folder_open_outlined,
              title: (isRussianUi ? 'Файлы проекта' : zh ? '工作区文件' : 'Workspace Files'),
              subtitle: (isRussianUi ? 'Приложить код или документ проекта' : zh ? '引用当前项目代码或文档' : 'Reference bound workspace files'),
              trailingChevron: true,
              action: () => _openSubpage(_AttachmentMenuPage.workspace),
            ),
          _menuRow(
            index: 2,
            icon: Icons.auto_awesome_outlined,
            title: (isRussianUi ? 'Навыки и наборы инструментов' : zh ? '技能与工具包' : 'Packages & Skills'),
            subtitle: 'Package · Skill · MCP',
            accent: true,
            trailingChevron: supportsInlinePackages,
            action: supportsInlinePackages
                ? () => _openSubpage(_AttachmentMenuPage.packages)
                : widget.onAttachPackage,
          ),
          if (liveContexts.isNotEmpty)
            _menuRow(
              index: 3,
              icon: Icons.sensors_outlined,
              title: (isRussianUi ? 'Данные устройства' : zh ? '设备实时感知' : 'Live Device Context'),
              subtitle: liveContexts.map((item) => item.title).join(' · '),
              badgeText: '${liveContexts.length}',
              trailingChevron: true,
              action: () => _openSubpage(_AttachmentMenuPage.liveContext),
            ),
          FutureBuilder<List<core_proxy.ToolPkgNavigationEntry>>(
            future: _entriesFuture,
            initialData: _cachedEntries,
            builder: (context, snapshot) {
              if (snapshot.hasError && snapshot.data == null) {
                return Padding(
                  padding: const EdgeInsets.all(10),
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    children: <Widget>[
                      Text((isRussianUi ? 'Не удалось загрузить вложения плагинов: ${snapshot.error}' : '插件附件入口加载失败：${snapshot.error}')),
                      TextButton(
                        onPressed: _reloadEntries,
                        child:  Text(ruUiText('重试')),
                      ),
                    ],
                  ),
                );
              }
              final entries = snapshot.data;
              if (entries == null) {
                return const _DelayedAttachmentLoadingIndicator();
              }
              _cachedEntries = entries;
              if (entries.isEmpty) {
                return const SizedBox.shrink();
              }
              return Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: <Widget>[
                  Padding(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 4,
                      vertical: 5,
                    ),
                    child: Divider(
                      height: 1,
                      color: Theme.of(
                        context,
                      ).colorScheme.outlineVariant.withValues(alpha: 0.45),
                    ),
                  ),
                  _sectionLabel(context, (isRussianUi ? 'Расширения' : zh ? '扩展' : 'Extensions')),
                  const SizedBox(height: 2),
                  for (var i = 0; i < entries.length; i++)
                    _menuRow(
                      index: 4 + i,
                      key: ValueKey(
                        '${entries[i].containerPackageName}::${entries[i].entryId}',
                      ),
                      icon: entries[i].icon == null
                          ? null
                          : MaterialIconNameResolver.resolve(entries[i].icon!),
                      title: entries[i].title,
                      action: _opening || widget.onAttachmentResult == null
                          ? null
                          : () => _presentEntry(entries[i]),
                    ),
                ],
              );
            },
          ),
        ],
      ),
    );
  }

  Widget _buildPackagesPage(BuildContext context, AppLocalizations l10n) {
    final zh = _isZh(l10n);
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    return Padding(
      padding: const EdgeInsets.fromLTRB(8, 8, 8, 6),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          _SubpageHeader(
            title: (isRussianUi ? 'Навыки и наборы инструментов' : zh ? '技能与工具包' : l10n.attachmentPackageSelectTitle),
            onBack: _returnToRoot,
          ),
          const SizedBox(height: 6),
          _InlineSearchField(
            controller: _packageSearchController,
            hintText: l10n.attachmentPackageSearchPlaceholder,
          ),
          const SizedBox(height: 6),
          FutureBuilder<List<MentionPackageOption>>(
            future: _packagesFuture,
            initialData: _cachedPackages,
            builder: (context, snapshot) {
              if (snapshot.hasError && snapshot.data == null) {
                return _SubpageMessage(
                  message: (isRussianUi ? 'Не удалось загрузить инструменты' : zh ? '加载工具列表失败' : 'Failed to load capabilities'),
                  color: colorScheme.error,
                );
              }
              final options = snapshot.data;
              if (options == null) {
                return const _DelayedAttachmentLoadingIndicator();
              }
              if (options.isEmpty) {
                return _SubpageMessage(
                  message: l10n.attachmentPackageEmpty,
                  color: colorScheme.onSurfaceVariant,
                );
              }
              final filtered = filterMentionPackageOptions(
                options,
                _packageSearchController.text,
              );
              if (filtered.isEmpty) {
                return _SubpageMessage(
                  message: l10n.attachmentPackageSearchEmpty,
                  color: colorScheme.onSurfaceVariant,
                );
              }
              return ConstrainedBox(
                constraints: const BoxConstraints(maxHeight: 224),
                child: ListView.builder(
                  shrinkWrap: true,
                  padding: EdgeInsets.zero,
                  itemCount: filtered.length,
                  itemBuilder: (context, index) {
                    final option = filtered[index];
                    return _PackageOptionRow(
                      option: option,
                      l10n: l10n,
                      onTap: () {
                        HapticFeedback.selectionClick();
                        widget.onSelectPackage?.call(option.packageName);
                      },
                    );
                  },
                ),
              );
            },
          ),
        ],
      ),
    );
  }

  Widget _buildWorkspacePage(BuildContext context, AppLocalizations l10n) {
    final zh = _isZh(l10n);
    final colorScheme = Theme.of(context).colorScheme;
    return Padding(
      padding: const EdgeInsets.fromLTRB(8, 8, 8, 6),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          _SubpageHeader(
            title: (isRussianUi ? 'Файлы проекта' : zh ? '工作区文件' : 'Workspace Files'),
            onBack: _returnToRoot,
          ),
          const SizedBox(height: 6),
          _InlineSearchField(
            controller: _workspaceSearchController,
            hintText: (isRussianUi ? 'Поиск по имени файла или пути…' : zh ? '搜索项目文件名或路径…' : 'Filter workspace files…'),
          ),
          const SizedBox(height: 6),
          FutureBuilder<List<core_proxy.WorkspaceFileEntry>>(
            future: _workspaceFuture,
            initialData: _workspaceSearchController.text.trim().isEmpty
                ? _cachedWorkspaceEntries
                : null,
            builder: (context, snapshot) {
              if (snapshot.hasError && snapshot.data == null) {
                return _SubpageMessage(
                  message: (isRussianUi ? 'Не удалось прочитать папку проекта' : zh ? '无法读取工作区目录' : 'Unable to list workspace files'),
                  color: colorScheme.error,
                );
              }
              final entries = snapshot.data;
              if (entries == null) {
                return const _DelayedAttachmentLoadingIndicator();
              }
              if (entries.isEmpty) {
                return _SubpageMessage(
                  message: (isRussianUi ? 'Подходящих файлов нет' : zh ? '没有匹配的工作区文件' : 'No matching workspace files'),
                  color: colorScheme.onSurfaceVariant,
                );
              }
              return ConstrainedBox(
                constraints: const BoxConstraints(maxHeight: 224),
                child: ListView.builder(
                  shrinkWrap: true,
                  padding: EdgeInsets.zero,
                  itemCount: entries.length,
                  itemBuilder: (context, index) {
                    final entry = entries[index];
                    return _WorkspaceFileRow(
                      entry: entry,
                      onTap: () {
                        HapticFeedback.selectionClick();
                        widget.onSelectWorkspaceFile?.call(entry.relativePath);
                      },
                    );
                  },
                ),
              );
            },
          ),
        ],
      ),
    );
  }

  Widget _buildLiveContextPage(BuildContext context, AppLocalizations l10n) {
    final zh = _isZh(l10n);
    final items = _availableLiveContexts(l10n);
    return Padding(
      padding: const EdgeInsets.fromLTRB(8, 8, 8, 6),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          _SubpageHeader(
            title: (isRussianUi ? 'Данные устройства' : zh ? '设备实时感知' : 'Live Device Context'),
            onBack: _returnToRoot,
            badgeText: '${items.length}',
          ),
          const SizedBox(height: 4),
          for (var i = 0; i < items.length; i++)
            _menuRow(
              index: i,
              icon: items[i].icon,
              title: items[i].title,
              subtitle: items[i].subtitle,
              action: items[i].onTap,
            ),
        ],
      ),
    );
  }

  Widget _sectionLabel(BuildContext context, String label) {
    final colorScheme = Theme.of(context).colorScheme;
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 6),
      child: Text(
        label,
        style: Theme.of(context).textTheme.labelSmall?.copyWith(
          fontSize: 10.5,
          fontWeight: OperitFontWeight.bold,
          letterSpacing: 0.35,
          color: colorScheme.onSurfaceVariant.withValues(alpha: 0.72),
        ),
      ),
    );
  }

  Widget _menuRow({
    required int index,
    required IconData? icon,
    required String title,
    required VoidCallback? action,
    Key? key,
    String? subtitle,
    String? badgeText,
    bool accent = false,
    bool trailingChevron = false,
  }) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final enabled = action != null;
    final textColor = enabled ? colorScheme.onSurface : theme.disabledColor;
    final iconColor = !enabled
        ? theme.disabledColor
        : accent
        ? colorScheme.primary
        : colorScheme.onSurfaceVariant;
    final badgeBackground = !enabled
        ? colorScheme.surfaceContainerLowest.withValues(alpha: 0.35)
        : accent
        ? colorScheme.primary.withValues(alpha: 0.14)
        : colorScheme.surfaceContainerLowest.withValues(
            alpha: isDark ? 0.78 : 0.92,
          );

    Widget row = Padding(
      padding: const EdgeInsets.symmetric(vertical: 1),
      child: ThemeComposerTactilePress(
        pressScale: 0.968,
        enabled: enabled,
        child: InkWell(
          key: key,
          borderRadius: BorderRadius.circular(9),
          hoverColor: colorScheme.onSurface.withValues(alpha: 0.05),
          onTap: action == null
              ? null
              : () {
                  HapticFeedback.selectionClick();
                  action();
                },
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 6),
            child: Row(
              children: <Widget>[
                Container(
                  width: 28,
                  height: 28,
                  decoration: BoxDecoration(
                    color: badgeBackground,
                    borderRadius: BorderRadius.circular(8),
                  ),
                  child: icon == null
                      ? null
                      : Center(child: Icon(icon, size: 15, color: iconColor)),
                ),
                const SizedBox(width: 9),
                Expanded(
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: <Widget>[
                      Text(
                        title,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: theme.textTheme.bodySmall?.copyWith(
                          fontSize: 12.5,
                          fontWeight: OperitFontWeight.medium,
                          color: textColor,
                        ),
                      ),
                      if (subtitle != null && subtitle.isNotEmpty)
                        Text(
                          subtitle,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: theme.textTheme.bodySmall?.copyWith(
                            fontSize: 10.5,
                            color: colorScheme.onSurfaceVariant.withValues(
                              alpha: 0.78,
                            ),
                          ),
                        ),
                    ],
                  ),
                ),
                if (badgeText != null) ...<Widget>[
                  const SizedBox(width: 6),
                  Container(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 6,
                      vertical: 1.5,
                    ),
                    decoration: BoxDecoration(
                      color: colorScheme.primary.withValues(alpha: 0.14),
                      borderRadius: BorderRadius.circular(99),
                    ),
                    child: Text(
                      badgeText,
                      style: theme.textTheme.labelSmall?.copyWith(
                        fontSize: 10,
                        fontWeight: OperitFontWeight.bold,
                        color: colorScheme.primary,
                      ),
                    ),
                  ),
                ],
                if (trailingChevron) ...<Widget>[
                  const SizedBox(width: 4),
                  Icon(
                    Icons.chevron_right_rounded,
                    size: 16,
                    color: colorScheme.onSurfaceVariant.withValues(alpha: 0.65),
                  ),
                ],
              ],
            ),
          ),
        ),
      ),
    );

    final transition = widget.transitionAnimation;
    if (transition == null || _activePage != _AttachmentMenuPage.root) {
      return row;
    }
    final start = (0.06 + index * 0.035).clamp(0.0, 0.45);
    final end = (start + 0.50).clamp(0.1, 1.0);
    return AnimatedBuilder(
      animation: transition,
      child: row,
      builder: (context, child) {
        final localT = Curves.easeOutCubic.transform(
          ((transition.value - start) / (end - start)).clamp(0.0, 1.0),
        );
        return Opacity(
          opacity: localT,
          child: Transform.translate(
            offset: Offset(0, (1.0 - localT) * 7.0),
            child: child,
          ),
        );
      },
    );
  }
}

class _QuickInputTileStrip extends StatelessWidget {
  const _QuickInputTileStrip({required this.options, this.transitionAnimation});

  final List<_QuickInputOption> options;
  final Animation<double>? transitionAnimation;

  @override
  Widget build(BuildContext context) {
    return Row(
      children: <Widget>[
        for (var i = 0; i < options.length; i++) ...<Widget>[
          if (i > 0) const SizedBox(width: 6),
          Expanded(
            child: _QuickInputTileCard(
              index: i,
              option: options[i],
              transitionAnimation: transitionAnimation,
            ),
          ),
        ],
      ],
    );
  }
}

class _QuickInputTileCard extends StatefulWidget {
  const _QuickInputTileCard({
    required this.index,
    required this.option,
    this.transitionAnimation,
  });

  final int index;
  final _QuickInputOption option;
  final Animation<double>? transitionAnimation;

  @override
  State<_QuickInputTileCard> createState() => _QuickInputTileCardState();
}

class _QuickInputTileCardState extends State<_QuickInputTileCard>
    with SingleTickerProviderStateMixin {
  static const SpringDescription _kineticSpring = SpringDescription(
    mass: 1.0,
    stiffness: 520.0,
    damping: 28.0,
  );

  late final AnimationController _kineticController;
  bool _hovered = false;
  bool _pressed = false;

  @override
  void initState() {
    super.initState();
    _kineticController = AnimationController.unbounded(vsync: this, value: 0.0);
  }

  @override
  void dispose() {
    _kineticController.dispose();
    super.dispose();
  }

  void _syncKineticTarget() {
    final target = (_hovered || _pressed) ? 1.0 : 0.0;
    _kineticController.animateWith(
      SpringSimulation(
        _kineticSpring,
        _kineticController.value,
        target,
        _kineticController.velocity,
      ),
    );
  }

  void _setHovered(bool value) {
    if (_hovered == value) return;
    _hovered = value;
    _syncKineticTarget();
  }

  void _setPressed(bool value) {
    if (_pressed == value) return;
    _pressed = value;
    _syncKineticTarget();
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final baseBg = colorScheme.surfaceContainerHighest.withValues(
      alpha: isDark ? 0.50 : 0.70,
    );
    final hoverBg = Color.alphaBlend(
      colorScheme.primary.withValues(alpha: isDark ? 0.08 : 0.06),
      baseBg,
    );
    final baseBorder = colorScheme.outlineVariant.withValues(
      alpha: isDark ? 0.34 : 0.48,
    );
    final hoverBorder = colorScheme.primary.withValues(alpha: 0.46);
    final cardSurface = ThemeComposerPopupSurface.surfaceColorOf(theme);

    Widget card = MouseRegion(
      onEnter: (_) => _setHovered(true),
      onExit: (_) => _setHovered(false),
      child: Listener(
        onPointerDown: (_) => _setPressed(true),
        onPointerUp: (_) => _setPressed(false),
        onPointerCancel: (_) => _setPressed(false),
        child: ThemeComposerTactilePress(
          pressScale: 0.93,
          child: AnimatedBuilder(
            animation: _kineticController,
            builder: (context, child) {
              final raw = _kineticController.value;
              final clamped = raw.clamp(0.0, 1.0);
              return Material(
                color: Color.lerp(baseBg, hoverBg, clamped),
                shape: RoundedRectangleBorder(
                  borderRadius: BorderRadius.circular(11),
                  side: BorderSide(
                    color: Color.lerp(baseBorder, hoverBorder, clamped)!,
                    width: 0.95,
                  ),
                ),
                child: InkWell(
                  borderRadius: BorderRadius.circular(11),
                  hoverColor: Colors.transparent,
                  splashColor: colorScheme.primary.withValues(alpha: 0.10),
                  highlightColor: Colors.transparent,
                  onTap: () {
                    HapticFeedback.selectionClick();
                    widget.option.onTap();
                  },
                  child: Padding(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 6,
                      vertical: 8.5,
                    ),
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      children: <Widget>[
                        SizedBox(
                          width: 26,
                          height: 26,
                          child: CustomPaint(
                            painter: _KineticInputIconPainter(
                              kind: widget.option.kind,
                              progress: raw,
                              foreground: colorScheme.onSurface,
                              accent: colorScheme.primary,
                              secondaryAccent: colorScheme.secondary,
                              cardSurface: cardSurface,
                            ),
                          ),
                        ),
                        const SizedBox(height: 3.5),
                        Text(
                          widget.option.label,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: theme.textTheme.labelSmall?.copyWith(
                            fontSize: 11.5,
                            fontWeight: OperitFontWeight.medium,
                            color: colorScheme.onSurface,
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              );
            },
          ),
        ),
      ),
    );

    final transition = widget.transitionAnimation;
    if (transition == null) {
      return card;
    }
    final start = (0.04 + widget.index * 0.045).clamp(0.0, 0.4);
    final end = (start + 0.52).clamp(0.1, 1.0);
    return AnimatedBuilder(
      animation: transition,
      child: card,
      builder: (context, child) {
        final localT = Curves.easeOutCubic.transform(
          ((transition.value - start) / (end - start)).clamp(0.0, 1.0),
        );
        final scale = 0.94 + localT * 0.06;
        return Opacity(
          opacity: localT,
          child: Transform.translate(
            offset: Offset(0, (1.0 - localT) * 7.0),
            child: Transform.scale(scale: scale, child: child),
          ),
        );
      },
    );
  }
}

class _KineticInputIconPainter extends CustomPainter {
  const _KineticInputIconPainter({
    required this.kind,
    required this.progress,
    required this.foreground,
    required this.accent,
    required this.secondaryAccent,
    required this.cardSurface,
  });

  final _QuickInputKind kind;
  final double progress;
  final Color foreground;
  final Color accent;
  final Color secondaryAccent;
  final Color cardSurface;

  @override
  void paint(Canvas canvas, Size size) {
    final sx = size.width / 28.0;
    final sy = size.height / 28.0;
    canvas.save();
    canvas.scale(sx, sy);
    switch (kind) {
      case _QuickInputKind.file:
        _paintFile(canvas);
      case _QuickInputKind.photo:
        _paintPhoto(canvas);
      case _QuickInputKind.camera:
        _paintCamera(canvas);
    }
    canvas.restore();
  }

  void _paintFile(Canvas canvas) {
    final t = progress;
    final clamped = t.clamp(0.0, 1.0);

    // Tilted secondary background sheet.
    canvas.save();
    canvas.translate(11.5 - 1.4 * t, 14.5 + 0.9 * t);
    canvas.rotate(-0.122 - 0.065 * t);
    canvas.translate(-11.5, -14.5);
    final backRect = RRect.fromRectAndRadius(
      const Rect.fromLTWH(5.0, 6.0, 13.0, 17.0),
      const Radius.circular(2.5),
    );
    canvas.drawRRect(
      backRect,
      Paint()..color = accent.withValues(alpha: 0.16 + 0.08 * clamped),
    );
    canvas.drawRRect(
      backRect,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.2
        ..color = accent.withValues(alpha: 0.45 + 0.22 * clamped),
    );
    canvas.restore();

    // Front folded document lifting on hover/press.
    canvas.save();
    canvas.translate(14.0 + 1.6 * t, 14.2 - 1.6 * t);
    canvas.rotate(0.052 * t);
    canvas.translate(-14.0, -14.2);

    final docPath = Path()
      ..moveTo(9.0, 5.5)
      ..lineTo(16.5, 5.5)
      ..lineTo(21.0, 10.0)
      ..lineTo(21.0, 21.0)
      ..arcToPoint(const Offset(19.0, 23.0), radius: const Radius.circular(2.0))
      ..lineTo(9.0, 23.0)
      ..arcToPoint(const Offset(7.0, 21.0), radius: const Radius.circular(2.0))
      ..lineTo(7.0, 7.5)
      ..arcToPoint(const Offset(9.0, 5.5), radius: const Radius.circular(2.0))
      ..close();

    canvas.drawPath(docPath, Paint()..color = cardSurface);
    canvas.drawPath(
      docPath,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.45
        ..strokeJoin = StrokeJoin.round
        ..color = foreground,
    );

    final foldPath = Path()
      ..moveTo(16.5, 5.5)
      ..lineTo(16.5, 10.0)
      ..lineTo(21.0, 10.0);
    canvas.drawPath(
      foldPath,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.35
        ..strokeCap = StrokeCap.round
        ..strokeJoin = StrokeJoin.round
        ..color = foreground,
    );

    final linePaint = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.5
      ..strokeCap = StrokeCap.round
      ..color = accent;
    canvas.drawLine(
      const Offset(10.5, 14.0),
      const Offset(17.5, 14.0),
      linePaint,
    );
    canvas.drawLine(
      const Offset(10.5, 17.5),
      const Offset(15.0, 17.5),
      linePaint,
    );
    canvas.restore();
  }

  void _paintPhoto(Canvas canvas) {
    final t = progress;
    final clamped = t.clamp(0.0, 1.0);

    // Stacked rear photo card fanning outward on hover/press.
    canvas.save();
    canvas.translate(12.5 - 2.2 * t, 14.0 - 0.8 * t);
    canvas.rotate(-0.157 - 0.095 * t);
    canvas.translate(-12.5, -14.0);
    final backCard = RRect.fromRectAndRadius(
      const Rect.fromLTWH(4.5, 6.5, 16.0, 15.0),
      const Radius.circular(3.0),
    );
    canvas.drawRRect(
      backCard,
      Paint()..color = secondaryAccent.withValues(alpha: 0.22 + 0.12 * clamped),
    );
    canvas.drawRRect(
      backCard,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.2
        ..color = accent.withValues(alpha: 0.50 + 0.22 * clamped),
    );
    canvas.restore();

    // Front photo card with horizon + sun.
    canvas.save();
    canvas.translate(15.0 + 0.9 * t, 14.0 - 0.9 * t);
    canvas.rotate(0.035 * t);
    canvas.translate(-15.0, -14.0);

    final frontCard = RRect.fromRectAndRadius(
      const Rect.fromLTWH(7.0, 6.5, 16.0, 15.0),
      const Radius.circular(3.0),
    );
    canvas.drawRRect(frontCard, Paint()..color = cardSurface);
    canvas.drawRRect(
      frontCard,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.45
        ..color = foreground,
    );

    canvas.drawCircle(
      const Offset(19.0, 11.0),
      1.45 + 0.15 * clamped,
      Paint()..color = accent,
    );

    final mountainPath = Path()
      ..moveTo(8.8, 18.5)
      ..lineTo(12.8, 14.0)
      ..lineTo(15.6, 16.8)
      ..lineTo(17.8, 14.8)
      ..lineTo(21.2, 18.5);
    canvas.drawPath(
      mountainPath,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.4
        ..strokeCap = StrokeCap.round
        ..strokeJoin = StrokeJoin.round
        ..color = foreground,
    );
    canvas.restore();
  }

  void _paintCamera(Canvas canvas) {
    final t = progress;
    final clamped = t.clamp(0.0, 1.0);

    // Viewfinder corner brackets contract softly as if locking focus.
    canvas.save();
    canvas.translate(14.0, 14.0);
    canvas.scale((1.0 - 0.13 * t).clamp(0.82, 1.05));
    canvas.translate(-14.0, -14.0);
    final bracketPaint = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.6
      ..strokeCap = StrokeCap.round
      ..color = foreground;
    final brackets = Path()
      ..moveTo(5.5, 9.5)
      ..lineTo(5.5, 7.5)
      ..arcToPoint(const Offset(7.5, 5.5), radius: const Radius.circular(2.0))
      ..lineTo(9.5, 5.5)
      ..moveTo(18.5, 5.5)
      ..lineTo(20.5, 5.5)
      ..arcToPoint(const Offset(22.5, 7.5), radius: const Radius.circular(2.0))
      ..lineTo(22.5, 9.5)
      ..moveTo(22.5, 18.5)
      ..lineTo(22.5, 20.5)
      ..arcToPoint(const Offset(20.5, 22.5), radius: const Radius.circular(2.0))
      ..lineTo(18.5, 22.5)
      ..moveTo(9.5, 22.5)
      ..lineTo(7.5, 22.5)
      ..arcToPoint(const Offset(5.5, 20.5), radius: const Radius.circular(2.0))
      ..lineTo(5.5, 18.5);
    canvas.drawPath(brackets, bracketPaint);
    canvas.restore();

    // Central shutter lens rings.
    canvas.save();
    canvas.translate(14.0, 14.0);
    canvas.scale((1.0 + 0.09 * t).clamp(0.95, 1.16));
    canvas.translate(-14.0, -14.0);
    canvas.drawCircle(
      const Offset(14.0, 14.0),
      4.8,
      Paint()..color = accent.withValues(alpha: 0.16 + 0.10 * clamped),
    );
    canvas.drawCircle(
      const Offset(14.0, 14.0),
      4.8,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.45
        ..color = foreground,
    );
    canvas.drawCircle(const Offset(14.0, 14.0), 2.05, Paint()..color = accent);
    canvas.restore();

    // Flash / AF indicator spark at top right.
    canvas.drawCircle(
      const Offset(19.5, 9.0),
      1.15 + 0.35 * clamped,
      Paint()..color = accent.withValues(alpha: 0.68 + 0.32 * clamped),
    );
  }

  @override
  bool shouldRepaint(covariant _KineticInputIconPainter oldDelegate) =>
      oldDelegate.kind != kind ||
      oldDelegate.progress != progress ||
      oldDelegate.foreground != foreground ||
      oldDelegate.accent != accent ||
      oldDelegate.secondaryAccent != secondaryAccent ||
      oldDelegate.cardSurface != cardSurface;
}

class _SubpageHeader extends StatelessWidget {
  const _SubpageHeader({
    required this.title,
    required this.onBack,
    this.badgeText,
  });

  final String title;
  final VoidCallback onBack;
  final String? badgeText;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    return Row(
      children: <Widget>[
        ThemeComposerTactilePress(
          pressScale: 0.92,
          child: InkWell(
            borderRadius: BorderRadius.circular(8),
            onTap: onBack,
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 4),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: <Widget>[
                  Icon(
                    Icons.arrow_back_ios_new_rounded,
                    size: 13,
                    color: colorScheme.primary,
                  ),
                  const SizedBox(width: 2),
                  Text(
                    AppLocalizations.of(context)!.back,
                    style: theme.textTheme.labelMedium?.copyWith(
                      fontSize: 12,
                      fontWeight: OperitFontWeight.bold,
                      color: colorScheme.primary,
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
        const SizedBox(width: 8),
        Expanded(
          child: Text(
            title,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            textAlign: TextAlign.right,
            style: theme.textTheme.labelMedium?.copyWith(
              fontSize: 12,
              fontWeight: OperitFontWeight.bold,
              color: colorScheme.onSurface,
            ),
          ),
        ),
        if (badgeText != null) ...<Widget>[
          const SizedBox(width: 6),
          Container(
            padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1),
            decoration: BoxDecoration(
              color: colorScheme.primary.withValues(alpha: 0.14),
              borderRadius: BorderRadius.circular(99),
            ),
            child: Text(
              badgeText!,
              style: theme.textTheme.labelSmall?.copyWith(
                fontSize: 10,
                fontWeight: OperitFontWeight.bold,
                color: colorScheme.primary,
              ),
            ),
          ),
        ],
      ],
    );
  }
}

class _InlineSearchField extends StatelessWidget {
  const _InlineSearchField({required this.controller, required this.hintText});

  final TextEditingController controller;
  final String hintText;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    return SizedBox(
      height: 34,
      child: TextField(
        controller: controller,
        maxLines: 1,
        style: theme.textTheme.bodySmall?.copyWith(
          fontSize: 12,
          color: colorScheme.onSurface,
        ),
        decoration: InputDecoration(
          isDense: true,
          filled: true,
          fillColor: colorScheme.surfaceContainerHighest.withValues(
            alpha: isDark ? 0.45 : 0.65,
          ),
          hintText: hintText,
          hintStyle: theme.textTheme.bodySmall?.copyWith(
            fontSize: 11.5,
            color: colorScheme.onSurfaceVariant.withValues(alpha: 0.7),
          ),
          contentPadding: const EdgeInsets.symmetric(
            horizontal: 8,
            vertical: 7,
          ),
          prefixIcon: Icon(
            Icons.search_rounded,
            size: 16,
            color: colorScheme.onSurfaceVariant,
          ),
          prefixIconConstraints: const BoxConstraints(
            minWidth: 30,
            minHeight: 30,
          ),
          suffixIcon: controller.text.isEmpty
              ? null
              : IconButton(
                  padding: EdgeInsets.zero,
                  constraints: const BoxConstraints(
                    minWidth: 28,
                    minHeight: 28,
                  ),
                  icon: Icon(
                    Icons.close_rounded,
                    size: 14,
                    color: colorScheme.onSurfaceVariant,
                  ),
                  onPressed: controller.clear,
                ),
          border: OutlineInputBorder(
            borderRadius: BorderRadius.circular(9),
            borderSide: BorderSide.none,
          ),
        ),
      ),
    );
  }
}

class _PackageOptionRow extends StatelessWidget {
  const _PackageOptionRow({
    required this.option,
    required this.l10n,
    required this.onTap,
  });

  final MentionPackageOption option;
  final AppLocalizations l10n;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final (accentColor, kindLabel) = switch (option.kind) {
      MentionPackageKind.package => (
        colorScheme.primary,
        l10n.attachmentPackageKindPackage,
      ),
      MentionPackageKind.skill => (
        colorScheme.secondary,
        l10n.attachmentPackageKindSkill,
      ),
      MentionPackageKind.mcp => (
        colorScheme.tertiary,
        l10n.attachmentPackageKindMcp,
      ),
    };
    return ThemeComposerTactilePress(
      pressScale: 0.97,
      child: InkWell(
        borderRadius: BorderRadius.circular(9),
        hoverColor: colorScheme.onSurface.withValues(alpha: 0.05),
        onTap: onTap,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 6),
          child: Row(
            children: <Widget>[
              Container(
                width: 24,
                height: 24,
                decoration: BoxDecoration(
                  color: accentColor.withValues(alpha: 0.14),
                  borderRadius: BorderRadius.circular(7),
                ),
                child: Icon(
                  Icons.auto_awesome_outlined,
                  size: 13.5,
                  color: accentColor,
                ),
              ),
              const SizedBox(width: 8),
              Expanded(
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: <Widget>[
                    Text(
                      option.title,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: theme.textTheme.bodySmall?.copyWith(
                        fontSize: 12,
                        fontWeight: OperitFontWeight.medium,
                        color: colorScheme.onSurface,
                      ),
                    ),
                    if (option.description.trim().isNotEmpty)
                      Text(
                        buildMentionPackageSubtitle(l10n, option),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: theme.textTheme.bodySmall?.copyWith(
                          fontSize: 10.5,
                          color: colorScheme.onSurfaceVariant.withValues(
                            alpha: 0.78,
                          ),
                        ),
                      ),
                  ],
                ),
              ),
              const SizedBox(width: 6),
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
                decoration: BoxDecoration(
                  color: accentColor.withValues(alpha: 0.12),
                  borderRadius: BorderRadius.circular(5),
                ),
                child: Text(
                  kindLabel,
                  style: theme.textTheme.labelSmall?.copyWith(
                    fontSize: 9.5,
                    fontWeight: OperitFontWeight.bold,
                    color: accentColor,
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _WorkspaceFileRow extends StatelessWidget {
  const _WorkspaceFileRow({required this.entry, required this.onTap});

  final core_proxy.WorkspaceFileEntry entry;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final name = entry.name.trim().isNotEmpty ? entry.name : entry.relativePath;
    final slashIndex = entry.relativePath.lastIndexOf('/');
    final parentPath = slashIndex > 0
        ? entry.relativePath.substring(0, slashIndex)
        : '';
    final iconColor = entry.isDirectory
        ? colorScheme.secondary
        : colorScheme.primary;
    return ThemeComposerTactilePress(
      pressScale: 0.97,
      child: InkWell(
        borderRadius: BorderRadius.circular(9),
        hoverColor: colorScheme.onSurface.withValues(alpha: 0.05),
        onTap: onTap,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 6),
          child: Row(
            children: <Widget>[
              Container(
                width: 24,
                height: 24,
                decoration: BoxDecoration(
                  color: iconColor.withValues(alpha: 0.14),
                  borderRadius: BorderRadius.circular(7),
                ),
                child: Icon(
                  entry.isDirectory
                      ? Icons.folder_outlined
                      : Icons.description_outlined,
                  size: 13.5,
                  color: iconColor,
                ),
              ),
              const SizedBox(width: 8),
              Expanded(
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: <Widget>[
                    Text(
                      name,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: theme.textTheme.bodySmall?.copyWith(
                        fontSize: 12,
                        fontWeight: OperitFontWeight.medium,
                        color: colorScheme.onSurface,
                      ),
                    ),
                    if (parentPath.isNotEmpty)
                      Text(
                        parentPath,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: theme.textTheme.bodySmall?.copyWith(
                          fontSize: 10.5,
                          color: colorScheme.onSurfaceVariant.withValues(
                            alpha: 0.78,
                          ),
                        ),
                      ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _SubpageMessage extends StatelessWidget {
  const _SubpageMessage({required this.message, required this.color});

  final String message;
  final Color color;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 18),
      child: Text(
        message,
        textAlign: TextAlign.center,
        style: Theme.of(
          context,
        ).textTheme.bodySmall?.copyWith(fontSize: 11.5, color: color),
      ),
    );
  }
}

class _InlineMenuPageDeck extends StatefulWidget {
  const _InlineMenuPageDeck({
    required this.pageKey,
    required this.forward,
    required this.child,
  });

  final Key pageKey;
  final bool forward;
  final Widget child;

  @override
  State<_InlineMenuPageDeck> createState() => _InlineMenuPageDeckState();
}

class _InlineMenuPageDeckState extends State<_InlineMenuPageDeck>
    with SingleTickerProviderStateMixin {
  static const SpringDescription _slideSpring = SpringDescription(
    mass: 1.0,
    stiffness: 580.0,
    damping: 38.0,
  );

  late final AnimationController _controller;
  Widget? _outgoingChild;
  bool _animatingForward = true;

  @override
  void initState() {
    super.initState();
    _controller = AnimationController.unbounded(vsync: this, value: 1.0)
      ..addStatusListener((status) {
        if ((status == AnimationStatus.completed ||
                status == AnimationStatus.dismissed) &&
            _outgoingChild != null &&
            mounted) {
          setState(() => _outgoingChild = null);
        }
      });
  }

  @override
  void didUpdateWidget(covariant _InlineMenuPageDeck oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.pageKey != widget.pageKey) {
      _outgoingChild = KeyedSubtree(
        key: oldWidget.pageKey,
        child: oldWidget.child,
      );
      _animatingForward = widget.forward;
      _controller.value = 0.0;
      _controller.animateWith(SpringSimulation(_slideSpring, 0.0, 1.0, 0.0));
    }
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final incoming = KeyedSubtree(key: widget.pageKey, child: widget.child);
    if (_outgoingChild == null) {
      return incoming;
    }
    final dir = _animatingForward ? 1.0 : -1.0;
    return ClipRect(
      child: AnimatedBuilder(
        animation: _controller,
        builder: (context, _) {
          final progress = _controller.value;
          final inOpacity = progress.clamp(0.0, 1.0);
          final outOpacity = (1.0 - progress * 1.35).clamp(0.0, 1.0);
          final inOffset = (1.0 - progress) * 24.0 * dir;
          final outOffset = -progress.clamp(0.0, 1.0) * 18.0 * dir;
          final inScale = (0.98 + progress * 0.02).clamp(0.95, 1.015);
          return Stack(
            alignment: Alignment.topCenter,
            children: <Widget>[
              if (outOpacity > 0.01)
                Positioned(
                  top: 0,
                  left: 0,
                  right: 0,
                  child: IgnorePointer(
                    child: Opacity(
                      opacity: outOpacity,
                      child: Transform.translate(
                        offset: Offset(outOffset, 0),
                        child: _outgoingChild,
                      ),
                    ),
                  ),
                ),
              Opacity(
                opacity: inOpacity,
                child: Transform.translate(
                  offset: Offset(inOffset, 0),
                  child: Transform.scale(
                    scale: inScale,
                    alignment: Alignment.center,
                    child: incoming,
                  ),
                ),
              ),
            ],
          );
        },
      ),
    );
  }
}

class _DelayedAttachmentLoadingIndicator extends StatefulWidget {
  const _DelayedAttachmentLoadingIndicator();

  @override
  State<_DelayedAttachmentLoadingIndicator> createState() =>
      _DelayedAttachmentLoadingIndicatorState();
}

class _DelayedAttachmentLoadingIndicatorState
    extends State<_DelayedAttachmentLoadingIndicator> {
  Timer? _timer;
  bool _visible = false;

  @override
  void initState() {
    super.initState();
    _timer = Timer(const Duration(milliseconds: 140), () {
      if (mounted) {
        setState(() => _visible = true);
      }
    });
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    if (!_visible) {
      return const SizedBox.shrink();
    }
    return const Padding(
      padding: EdgeInsets.symmetric(horizontal: 12, vertical: 10),
      child: Center(
        child: SizedBox(
          width: 16,
          height: 16,
          child: CircularProgressIndicator(strokeWidth: 2),
        ),
      ),
    );
  }
}
