// ignore_for_file: file_names

import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import 'package:operit2/l10n/AppLocalization.dart';
import '../../../common/components/PageActivityMixin.dart';
import '../../../main/navigation/AppNavigationModels.dart';
import '../../settings/components/SettingsControlStyles.dart';
import '../components/DeviceSpaceVisuals.dart';
import '../components/ExtensionAvatar.dart';
import '../components/ExtensionMotion.dart';
import '../components/ExtensionNavigation.dart';
import '../components/ExtensionScopeControls.dart';
import '../components/ExtensionTopBar.dart';
import '../components/StoreDetailKit.dart';
import '../components/StoreVisuals.dart';
import '../components/ToolPkgDependencyTree.dart';
import '../dialogs/MCPConfigDialogs.dart';
import '../dialogs/A2AImportDialog.dart';
import '../dialogs/A2ATaskDialog.dart';
import '../dialogs/MCPToolRunDialog.dart';
import '../dialogs/PackageEnvironmentVariablesDialog.dart';
import '../dialogs/PackageToolRunDialog.dart';
import '../dialogs/ToolPkgSubpackageDialog.dart';
import '../../../common/device/DeviceSpaceState.dart';
import '../model/ExtensionCatalogController.dart';
import '../model/ToolPkgDependencyGraph.dart';
import '../utils/MCPCommandRunner.dart';
import '../utils/PackageDisplayUtils.dart';
import 'ToolPkgDesktopWidgetsScreen.dart';
import 'ToolPkgUiLauncherScreen.dart';

/// Detail route shared by installed extensions and offline official ones.
class ExtensionDetailScreen extends StatefulWidget {
  const ExtensionDetailScreen({
    super.key,
    required this.kind,
    required this.id,
    GeneratedCoreProxyClients? clients,
  }) : clients =
           clients ?? const GeneratedCoreProxyClients(ProxyCoreRuntimeBridge());

  final String kind;
  final String id;
  final GeneratedCoreProxyClients clients;

  @override
  State<ExtensionDetailScreen> createState() => _ExtensionDetailScreenState();
}

sealed class _KindDetails {
  const _KindDetails();
}

class _ToolPkgDetails extends _KindDetails {
  const _ToolPkgDetails({
    required this.runtime,
    required this.details,
    required this.runtimes,
  });

  final core_proxy.ToolPkgContainerRuntime runtime;
  final core_proxy.ToolPkgContainerDetails? details;
  final List<core_proxy.ToolPkgContainerRuntime> runtimes;

  /// Lists each screen the plugin explicitly exposes for direct navigation once.
  List<core_proxy.ToolPkgUiRouteRuntime> get standaloneRoutes {
    const surfaces = {'toolbox', 'main_sidebar_plugins', 'app_bar'};
    final routeIds = <String>{
      for (final entry in runtime.navigationEntries)
        if (entry.action == null && surfaces.contains(entry.surface))
          entry.routeId,
    };
    return [
      for (final route in runtime.uiRoutes)
        if (routeIds.contains(route.routeId) &&
            route.runtime.toLowerCase() == 'compose_dsl')
          route,
    ];
  }
}

class _ScriptDetails extends _KindDetails {
  const _ScriptDetails({required this.package});

  final core_proxy.ToolPackage package;
}

class _SkillDetails extends _KindDetails {
  const _SkillDetails({required this.content});

  final String? content;
}

class _A2ADetails extends _KindDetails {
  const _A2ADetails(this.config);
  final Map<String, dynamic> config;
}

class _McpDetails extends _KindDetails {
  const _McpDetails({
    required this.server,
    required this.metadata,
    required this.status,
  });

  final core_proxy.ServerConfig? server;
  final core_proxy.PluginMetadata? metadata;
  final core_proxy.ServerStatus? status;
}

class _ExtensionDetailScreenState extends State<ExtensionDetailScreen>
    with PageActivityMixin<ExtensionDetailScreen> {
  late final ExtensionCatalogController _controller =
      ExtensionCatalogController.of(widget.clients);
  late final DeviceSpaceState _space = DeviceSpaceState.of(widget.clients);
  String _installScope = defaultExtensionInstallScope;
  _KindDetails? _details;
  List<core_proxy.ToolPackage> _environmentPackages = const [];
  Object? _detailsError;
  String? _detailsMarker;
  bool _useEnglish = false;
  bool _active = false;
  bool _mcpBusy = false;
  String? _mcpLifecycleError;
  bool _describing = false;
  final Set<String> _togglingSubpackages = <String>{};

  GeneratedCoreProxyClients get _clients => widget.clients;

  @override
  void initState() {
    super.initState();
    _controller.addListener(_onCatalogChanged);
    _space.addListener(_onSpaceChanged);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _useEnglish =
        Localizations.localeOf(context).languageCode.toLowerCase() != 'zh';
  }

  @override
  void onPageActivityChanged(bool active) {
    if (active == _active) {
      return;
    }
    _active = active;
    if (active) {
      _controller.attach();
      _space.attach();
      // Activity can change mid-build; read details after this frame.
      scheduleMicrotask(_syncDetails);
    } else {
      _controller.detach();
      _space.detach();
    }
  }

  @override
  void dispose() {
    if (_active) {
      _controller.detach();
      _space.detach();
    }
    _controller.removeListener(_onCatalogChanged);
    _space.removeListener(_onSpaceChanged);
    super.dispose();
  }

  void _onCatalogChanged() {
    if (!mounted) {
      return;
    }
    setState(() {});
    _syncDetails();
  }

  void _onSpaceChanged() {
    if (mounted) {
      setState(() {});
    }
  }

  /// Loads kind details once installed and again when its state changes.
  void _syncDetails() {
    if (!mounted) {
      return;
    }
    final entry = _controller.findEntry(widget.kind, widget.id);
    if (entry == null) {
      return;
    }
    final catalogRevision = widget.kind == 'toolpkg'
        ? _controller.snapshot?.revision
        : null;
    final marker =
        '${entry.activationState}|${entry.runtimeState}|${entry.version}|${entry.scope}|$catalogRevision';
    if (marker == _detailsMarker) {
      return;
    }
    _detailsMarker = marker;
    unawaited(_loadDetails());
  }

  Future<void> _loadDetails() async {
    setState(() => _detailsError = null);
    try {
      final details = await _fetchDetails();
      final environmentPackages = await _resolveEnvironmentPackages(details);
      if (!mounted) {
        return;
      }
      setState(() {
        _details = details;
        _environmentPackages = environmentPackages;
      });
    } catch (error, stackTrace) {
      debugPrint('Failed to load extension details: $error\n$stackTrace');
      if (!mounted) {
        return;
      }
      setState(() {
        _detailsError = error;
        _environmentPackages = const [];
      });
    }
  }

  /// Resolves environment-declaring packages belonging to this detail page.
  Future<List<core_proxy.ToolPackage>> _resolveEnvironmentPackages(
    _KindDetails details,
  ) async {
    final packageManager = _clients.application.packageManager();
    if (details is _ScriptDetails) {
      return details.package.env.isEmpty
          ? const <core_proxy.ToolPackage>[]
          : <core_proxy.ToolPackage>[details.package];
    }
    if (details is _ToolPkgDetails) {
      final subpackageNames = (details.details?.subpackages ?? const [])
          .map((subpackage) => subpackage.packageName)
          .toSet();
      if (subpackageNames.isEmpty) {
        return const <core_proxy.ToolPackage>[];
      }
      final available = await packageManager.getAvailablePackages();
      final packages = [
        for (final name in subpackageNames)
          if (available[name] case final package? when package.env.isNotEmpty)
            package,
      ];
      packages.sort((a, b) => a.name.compareTo(b.name));
      return packages;
    }
    return const <core_proxy.ToolPackage>[];
  }

  Future<_KindDetails> _fetchDetails() async {
    switch (widget.kind) {
      case 'toolpkg':
        final packageManager = _clients.application.packageManager();
        final runtimes = await packageManager.getToolPkgContainerRuntimes();
        final runtime = runtimes.firstWhere(
          (item) => item.packageName == widget.id,
        );
        final details = await packageManager.getToolPkgContainerDetails(
          packageName: widget.id,
          useEnglish: _useEnglish,
        );
        return _ToolPkgDetails(
          runtime: runtime,
          details: details,
          runtimes: runtimes,
        );
      case 'script':
        final packages = await _clients.application
            .packageManager()
            .getExecutableAvailablePackages();
        final package = packages[widget.id];
        if (package == null) {
          throw StateError(
            AppLocalizationContext.current.uiExtensionDetailScreenFetchDetails(
              (widget.id).toString(),
            ),
          );
        }
        return _ScriptDetails(package: package);
      case 'skill':
        final content = await _clients.application
            .skillRepository()
            .readSkillContent(skillName: widget.id);
        return _SkillDetails(content: content);
      case 'a2a':
        final text = await _clients.application.getA2AConfig(id: widget.id);
        return _A2ADetails(jsonDecode(text) as Map<String, dynamic>);
      case 'mcp':
        final server = _clients.permissionsMcpRuntimeMcpLocalServer;
        final servers = await server.getAllMcpServers();
        final metadata = await server.getAllPluginMetadata();
        final statuses = await server.getAllServerStatus();
        return _McpDetails(
          server: servers[widget.id],
          metadata: metadata[widget.id],
          status: statuses[widget.id],
        );
      default:
        throw StateError('Unsupported extension kind: ${widget.kind}');
    }
  }

  @override
  Widget build(BuildContext context) {
    final entry = _controller.findEntry(widget.kind, widget.id);
    final candidate = entry == null
        ? _controller.findCandidate(widget.kind, widget.id)
        : null;
    final title = entry?.displayName ?? candidate?.displayName;
    final Widget body;
    if (entry != null) {
      body = _buildInstalled(context, entry);
    } else if (candidate != null) {
      body = _buildCandidate(context, candidate);
    } else if (_controller.snapshot == null) {
      body = const Align(
        alignment: Alignment.topCenter,
        child: Padding(
          padding: EdgeInsets.fromLTRB(24, 0, 24, 0),
          child: _DetailsSkeleton(),
        ),
      );
    } else {
      body = Center(
        child: Text(
          context.l10n.uiExtensionDetailScreenChild,
          style: Theme.of(context).textTheme.titleMedium,
        ),
      );
    }
    return ExtensionTopBar(
      title: title == null
          ? null
          : (context) => Text(
              title,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: Theme.of(context).textTheme.titleSmall?.copyWith(
                fontWeight: OperitFontWeight.bold,
              ),
            ),
      actions: entry == null
          ? null
          : (context) => <Widget>[_overflowMenu(entry)],
      child: body,
    );
  }

  // ---------------------------------------------------------------- installed

  Widget _buildInstalled(
    BuildContext context,
    core_proxy.ExtensionCatalogEntry entry,
  ) {
    final key = ExtensionCatalogController.entryKey(entry);
    final busy = _controller.isBusy(key);
    final enabled = ExtensionCatalogController.isEnabled(entry);
    final toggleValue = _controller.pendingEnabled(key) ?? enabled;
    final hasUpdate = _controller.hasUpdate(entry);
    final details = _details;
    final toolPkg = details is _ToolPkgDetails ? details : null;
    final standaloneRoutes = toolPkg?.standaloneRoutes ?? const [];
    final subtitle = <String>[
      if (entry.authors.isNotEmpty) entry.authors.join('、'),
      storeSourceLabel(entry.source),
    ].join(' · ');
    final mcpError =
        _mcpLifecycleError ??
        (entry.runtimeState.startsWith('error:')
            ? entry.runtimeState.substring('error:'.length)
            : null);
    final wide = MediaQuery.sizeOf(context).width >= 600;
    return StoreDetailScaffold(
      header: StoreDetailHeader(
        icon: CatalogEntryAvatar(
          clients: _clients,
          entry: entry,
          size: wide ? 88 : 72,
          enabled: toggleValue,
          busy: busy,
          badge: ExtensionCatalogController.hasProblem(entry)
              ? ExtensionAvatarBadge.error
              : hasUpdate
              ? ExtensionAvatarBadge.update
              : ExtensionAvatarBadge.none,
        ),
        title: entry.displayName,
        subtitle: subtitle,
        badges: _entryBadges(entry, hasUpdate),
        actions: <Widget>[
          if (hasUpdate)
            StoreGetButton(
              label: context.l10n.settingsModelCatalogRetry,
              icon: Icons.arrow_circle_up_rounded,
              prominent: true,
              large: true,
              busy: busy,
              onPressed: () => _run(() => _controller.update(entry)),
            )
          else if (toolPkg != null && standaloneRoutes.isNotEmpty)
            StoreGetButton(
              label: context.l10n.open,
              icon: Icons.open_in_new_rounded,
              prominent: true,
              large: true,
              onPressed: enabled
                  ? () => _chooseUi(toolPkg.runtime, standaloneRoutes)
                  : null,
            ),
          _EnableToggle(
            label: _toggleLabel(entry, toggleValue),
            value: toggleValue,
            busy: busy,
            onChanged: (value) {
              unawaited(HapticFeedback.selectionClick());
              unawaited(_run(() => _controller.setEnabled(entry, value)));
            },
          ),
        ],
        footer: entry.scope == 'space'
            ? Row(
                mainAxisSize: MainAxisSize.min,
                children: <Widget>[
                  Icon(Icons.hub_outlined, size: 14),
                  SizedBox(width: 6),
                  Flexible(
                    child: Text(context.l10n.uiExtensionDetailScreenChild2),
                  ),
                ],
              )
            : null,
      ),
      children: <Widget>[
        StoreStatsStrip(stats: _installedStats(entry, enabled)),
        if (entry.deprecated) _deprecationNotice(entry.replacement),
        if (mcpError != null)
          Padding(
            padding: const EdgeInsets.only(top: 20),
            child: StoreNoticeCard(
              icon: Icons.error_outline_rounded,
              tone: StoreNoticeTone.error,
              title: context.l10n.uiExtensionDetailScreenTitle,
              message: mcpError,
            ),
          ),
        if (entry.description.trim().isNotEmpty || entry.kind == 'mcp')
          StoreDetailSection(
            title: context.l10n.uiMCPConfigDialogsLabelText,
            trailing: details is _McpDetails
                ? _mcpDescriptionActions(entry, details)
                : null,
            child: entry.description.trim().isEmpty
                ? _EmptyLine(text: context.l10n.uiExtensionDetailScreenText)
                : StoreExpandableText(text: entry.description),
          ),
        _availability(entry, busy),
        ..._kindSections(entry, enabled),
        StoreDetailSection(
          title: context.l10n.uiExtensionDetailScreenTitle2,
          child: StoreInfoTable(items: _infoItems(entry)),
        ),
        StoreDetailSection(
          title: context.l10n.uiExtensionDetailScreenTitle3,
          child: _manageCard(entry, busy),
        ),
      ],
    );
  }

  String _toggleLabel(core_proxy.ExtensionCatalogEntry entry, bool enabled) {
    if (entry.kind == 'skill') {
      return enabled
          ? context.l10n.uiExtensionEntryTilesLabel
          : context.l10n.uiExtensionEntryTilesLabel2;
    }
    return enabled
        ? context.l10n.uiExtensionEntryTilesLabel9
        : context.l10n.uiExtensionEntryTilesLabel8;
  }

  List<Widget> _entryBadges(
    core_proxy.ExtensionCatalogEntry entry,
    bool hasUpdate,
  ) {
    final colorScheme = Theme.of(context).colorScheme;
    final kind = StoreKind.of(entry.kind);
    return <Widget>[
      StoreBadge(label: kind.label, icon: kind.icon),
      if (entry.version.trim().isNotEmpty)
        StoreBadge(label: 'v${entry.version}'),
      StoreBadge(
        label: storeScopeLabel(entry.scope),
        icon: storeScopeIcon(entry.scope),
      ),
      if (entry.isCustomized)
        StoreBadge(
          label: context.l10n.uiExtensionDetailScreenLabel,
          icon: Icons.edit_outlined,
        ),
      if (hasUpdate)
        StoreBadge(
          label: context.l10n.uiExtensionEntryTilesText,
          icon: Icons.arrow_upward_rounded,
          color: colorScheme.primaryContainer,
          foreground: colorScheme.onPrimaryContainer,
        ),
    ];
  }

  List<StoreStat> _installedStats(
    core_proxy.ExtensionCatalogEntry entry,
    bool enabled,
  ) {
    final kind = StoreKind.of(entry.kind);
    return <StoreStat>[
      StoreStat(
        label: context.l10n.uiExtensionDetailScreenLabel2,
        value: kind.label,
        icon: kind.icon,
      ),
      StoreStat(
        label: context.l10n.states,
        value: _statusLabel(entry, enabled),
      ),
      if (entry.version.trim().isNotEmpty)
        StoreStat(label: context.l10n.version, value: entry.version),
      if (entry.kind == 'toolpkg')
        StoreStat(
          label: context.l10n.subpackages,
          value: '${entry.subpackageCount}',
        ),
      if (entry.kind == 'toolpkg' && entry.uiModuleCount > 0)
        StoreStat(
          label: context.l10n.uiExtensionEntryTilesBuild2,
          value: '${entry.uiModuleCount}',
        ),
      if (entry.kind == 'script' || entry.kind == 'mcp')
        StoreStat(
          label: context.l10n.toolApprovalToolLabel,
          value: '${entry.toolCount}',
        ),
      StoreStat(
        label: context.l10n.uiExtensionDetailScreenLabel3,
        value: storeScopeLabel(entry.scope),
        icon: storeScopeIcon(entry.scope),
      ),
    ];
  }

  String _statusLabel(core_proxy.ExtensionCatalogEntry entry, bool enabled) {
    if (entry.kind == 'skill') {
      return enabled
          ? context.l10n.uiExtensionEntryTilesLabel
          : context.l10n.uiExtensionEntryTilesLabel2;
    }
    if (entry.kind == 'mcp') {
      if (entry.runtimeState.startsWith('error:')) {
        return context.l10n.uiExtensionDetailScreenStatusLabel;
      }
      return switch (entry.runtimeState) {
        'running' => context.l10n.uiTopBarCapsuleModelsExecutionActivityLabel5,
        'stopped' =>
          enabled
              ? context.l10n.uiExtensionEntryTilesLabel7
              : context.l10n.uiExtensionEntryTilesLabel8,
        _ => entry.runtimeState,
      };
    }
    if (entry.runtimeState == 'paused') {
      return context.l10n.extensionDependencySuspendedBy;
    }
    if (entry.runtimeState == 'error') {
      return entry.kind == 'a2a'
          ? context.l10n.uiExtensionEntryTilesLabel4
          : context.l10n.uiExtensionEntryTilesLabel5;
    }
    return enabled
        ? context.l10n.uiExtensionEntryTilesLabel9
        : context.l10n.uiExtensionEntryTilesLabel8;
  }

  // ------------------------------------------------------------ availability

  /// Which devices can use the extension, and the switch that changes it.
  Widget _availability(core_proxy.ExtensionCatalogEntry entry, bool busy) {
    final theme = Theme.of(context);
    final current = _space.currentDevice;
    final devices = _space.devices;
    final reach = entry.scope == 'space'
        ? devices
        : <core_proxy.RuntimeDeviceSpaceDevice>[?current];
    final here = current == null
        ? context.l10n.uiExtensionDetailScreenAvailability
        : '「${current.deviceName}」';
    final description = switch (entry.scope) {
      'space' =>
        devices.length > 1
            ? context.l10n.uiExtensionDetailScreenAvailability2(
                (devices.length).toString(),
              )
            : context.l10n.uiExtensionDetailScreenAvailability3,
      'device' => context.l10n.uiExtensionDetailScreenAvailability4(
        (here).toString(),
      ),
      'localOnly' => context.l10n.uiExtensionDetailScreenAvailability5(
        (here).toString(),
      ),
      _ => throw StateError('Unknown extension scope: ${entry.scope}'),
    };
    final copy = _controller.snapshot?.shadowed
        .where(
          (item) =>
              item.id == entry.id &&
              item.kind == ExtensionCatalogController.scopeKindOf(entry.kind),
        )
        .firstOrNull;
    final movable = entry.scope == 'device' || entry.scope == 'space';
    final target = entry.scope == 'space' ? 'device' : 'space';
    final name = '「${entry.displayName}」';
    final message = target == 'space'
        ? (devices.length > 1
              ? context.l10n.uiExtensionDetailScreenAvailability6(
                  (name).toString(),
                  (devices.length).toString(),
                )
              : context.l10n.uiExtensionDetailScreenAvailability7(
                  (name).toString(),
                ))
        : context.l10n.uiExtensionDetailScreenAvailability8((name).toString());
    Widget summary(VoidCallback? requestConfirm) => Padding(
      padding: const EdgeInsets.fromLTRB(14, 12, 14, 12),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          Row(
            children: <Widget>[
              if (reach.isNotEmpty) ...<Widget>[
                DeviceSphereStack(
                  devices: reach,
                  currentDeviceId: _space.currentDeviceId,
                  diameter: 28,
                ),
                const SizedBox(width: 12),
              ],
              Expanded(
                child: Text(
                  description,
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: theme.colorScheme.onSurfaceVariant,
                    height: 1.45,
                  ),
                ),
              ),
            ],
          ),
          if (requestConfirm != null) ...<Widget>[
            const SizedBox(height: 12),
            SettingsSegmentedSelector<String>(
              value: entry.scope,
              onChanged: (scope) {
                if (scope != entry.scope && !busy) {
                  requestConfirm();
                }
              },
              segments: <ButtonSegment<String>>[
                ButtonSegment<String>(
                  value: 'device',
                  icon: Icon(storeScopeIcon('device'), size: 16),
                  label: Text(storeScopeLabel('device')),
                ),
                ButtonSegment<String>(
                  value: 'space',
                  icon: Icon(storeScopeIcon('space'), size: 16),
                  label: Text(storeScopeLabel('space')),
                ),
              ],
            ),
          ],
        ],
      ),
    );
    return StoreDetailSection(
      title: context.l10n.uiExtensionDetailScreenTitle4,
      child: StoreGroupedList(
        children: <Widget>[
          if (copy != null) ...[
            summary(null),
            StoreListRow(
              leading: const StoreRowGlyph(icon: Icons.file_copy_outlined),
              title: context.l10n.extensionDeleteLocalCopies,
              subtitle: context.l10n.extensionInactiveCopy,
              trailing: const Icon(Icons.delete_outline_rounded),
              onTap: busy || _controller.isBusy('shadowed')
                  ? null
                  : () async {
                      final selected = await confirmLocalCopyRemoval(context, [
                        copy,
                      ]);
                      if (selected != null && mounted) {
                        await _run(
                          () => _controller.deleteLocalCopies(selected),
                        );
                      }
                    },
            ),
          ] else if (movable)
            StoreInlineConfirm(
              message: message,
              confirmLabel: target == 'space'
                  ? context.l10n.uiExtensionDetailScreenConfirmLabel
                  : context.l10n.uiExtensionDetailScreenConfirmLabel2,
              onConfirm: () => _run(() => _controller.moveScope(entry, target)),
              trigger: (context, requestConfirm) => summary(requestConfirm),
            )
          else
            summary(null),
        ],
      ),
    );
  }

  // ------------------------------------------------------------ kind details

  List<Widget> _kindSections(
    core_proxy.ExtensionCatalogEntry entry,
    bool enabled,
  ) {
    final details = _details;
    if (details == null) {
      final error = _detailsError;
      if (error != null) {
        return <Widget>[
          Padding(
            padding: const EdgeInsets.only(top: 24),
            child: StoreNoticeCard(
              icon: Icons.error_outline_rounded,
              tone: StoreNoticeTone.error,
              title: context.l10n.uiExtensionDetailScreenTitle5,
              message: '$error',
              action: TextButton(
                onPressed: _loadDetails,
                child: Text(context.l10n.retry),
              ),
            ),
          ),
        ];
      }
      return const <Widget>[_DetailsSkeleton()];
    }
    return switch (details) {
      _ToolPkgDetails toolPkg => _toolPkgSections(enabled, toolPkg),
      _ScriptDetails script => _scriptSections(script),
      _SkillDetails skill => _skillSections(skill),
      _McpDetails mcp => _mcpSections(entry, enabled, mcp),
      _A2ADetails a2a => _a2aSections(enabled, a2a),
    };
  }

  List<Widget> _a2aSections(bool enabled, _A2ADetails data) {
    final card = data.config['card'] as Map<String, dynamic>?;
    final skills = card?['skills'] as List<dynamic>? ?? const [];
    return <Widget>[
      StoreDetailSection(
        title: context.l10n.settingsRuntimeConnect,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            StoreInfoTable(
              items: <StoreInfoItem>[
                StoreInfoItem(
                  context.l10n.onboardingEndpoint,
                  '${data.config['url'] ?? ''}',
                ),
                StoreInfoItem(
                  context.l10n.uiExtensionDetailScreenItems,
                  'a2a.${widget.id}',
                ),
                StoreInfoItem(
                  'Agent Card',
                  card == null
                      ? context.l10n.uiExtensionDetailScreenItems2
                      : context.l10n.uiExtensionDetailScreenItems3,
                ),
              ],
            ),
            const SizedBox(height: 12),
            Wrap(
              spacing: 8,
              runSpacing: 8,
              children: <Widget>[
                OutlinedButton.icon(
                  onPressed: () => _editA2A(data),
                  icon: const Icon(Icons.edit_outlined),
                  label: Text(context.l10n.uiExtensionDetailScreenLabel4),
                ),
                OutlinedButton.icon(
                  onPressed: () => _refreshA2A(data),
                  icon: const Icon(Icons.refresh_rounded),
                  label: Text(context.l10n.uiExtensionDetailScreenLabel5),
                ),
                FilledButton.icon(
                  onPressed: enabled
                      ? () => showDialog<void>(
                          context: context,
                          builder: (context) =>
                              A2ATaskDialog(clients: _clients, id: widget.id),
                        )
                      : null,
                  icon: const Icon(Icons.play_arrow_rounded),
                  label: Text(context.l10n.uiExtensionDetailScreenLabel6),
                ),
              ],
            ),
          ],
        ),
      ),
      StoreDetailSection(
        title: context.l10n.settingsModelCapabilities,
        count: skills.length,
        child: skills.isEmpty
            ? _EmptyLine(text: context.l10n.uiExtensionDetailScreenText2)
            : StoreGroupedList(
                children: <Widget>[
                  for (final skill in skills)
                    StoreListRow(
                      leading: const StoreRowGlyph(icon: Icons.hub_outlined),
                      title: '${skill['name'] ?? skill['id'] ?? ''}',
                      subtitle: '${skill['description'] ?? ''}',
                    ),
                ],
              ),
      ),
      StoreDetailSection(
        title: context.l10n.uiExtensionDetailScreenTitle6,
        child: Text(context.l10n.uiExtensionDetailScreenChild3),
      ),
    ];
  }

  Future<void> _editA2A(_A2ADetails data) async {
    final saved = await showDialog<bool>(
      context: context,
      builder: (context) => A2AImportDialog(
        clients: _clients,
        id: widget.id,
        configJson: jsonEncode(data.config),
      ),
    );
    if (saved == true) {
      await _controller.refresh();
      await _loadDetails();
    }
  }

  Future<void> _refreshA2A(_A2ADetails data) => _run(() async {
    final text = await _clients.application.discoverA2AAgent(
      configJson: jsonEncode(data.config),
    );
    await _clients.application.importA2AConfig(
      configJson: jsonEncode({
        'a2aAgents': {widget.id: jsonDecode(text)},
      }),
    );
    await _controller.refresh();
    await _loadDetails();
  });

  // ------------------------------------------------------------------ toolpkg

  /// Builds plugin details and localized dependency diagnostics.
  List<Widget> _toolPkgSections(bool enabled, _ToolPkgDetails data) {
    final l10n = context.l10n;
    final runtime = data.runtime;
    final details = data.details;
    final graph = ToolPkgDependencyGraph(
      root: runtime,
      runtimes: data.runtimes,
      installed: _controller.snapshot?.installed ?? const [],
    );
    return <Widget>[
      if (runtime.dependencyIssues.isNotEmpty)
        StoreDetailSection(
          title: runtime.dependencyIssues.every(_isPause)
              ? l10n.extensionPauseReason
              : l10n.extensionDependencyIssues,
          count: runtime.dependencyIssues.length,
          child: Column(
            children: <Widget>[
              for (final issue in runtime.dependencyIssues)
                Padding(
                  padding: const EdgeInsets.only(bottom: 8),
                  child: _dependencyIssueCard(context, issue, data),
                ),
            ],
          ),
        ),
      if (details != null && details.toolboxUiModules.isNotEmpty)
        StoreDetailSection(
          title: context.l10n.uiExtensionEntryTilesBuild2,
          count: details.toolboxUiModules.length,
          child: StoreGroupedList(
            children: <Widget>[
              for (final module in details.toolboxUiModules)
                StoreListRow(
                  leading: const StoreRowGlyph(
                    icon: Icons.dashboard_customize_outlined,
                  ),
                  title: module.title,
                  subtitle: module.description.trim().isNotEmpty
                      ? module.description
                      : '${module.uiModuleId} · ${module.runtime}',
                  trailing: StoreGetButton(
                    label: context.l10n.open,
                    onPressed: enabled
                        ? () => _openUi(runtime, module.routeId)
                        : null,
                  ),
                ),
            ],
          ),
        ),
      if (details != null)
        StoreDetailSection(
          title: context.l10n.subpackages,
          count: details.subpackages.length,
          child: details.subpackages.isEmpty
              ? _EmptyLine(text: context.l10n.uiExtensionDetailScreenText3)
              : StoreGroupedList(
                  children: <Widget>[
                    for (final subpackage in details.subpackages)
                      StoreListRow(
                        leading: const StoreRowGlyph(
                          icon: Icons.inventory_2_outlined,
                        ),
                        title: subpackage.displayName,
                        subtitle: subpackage.description.trim().isNotEmpty
                            ? subpackage.description
                            : context.l10n.uiExtensionDetailScreenSubtitle(
                                (subpackage.packageName).toString(),
                                (subpackage.toolCount).toString(),
                              ),
                        onTap: () => _openSubpackageDialog(subpackage),
                        trailing: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: <Widget>[
                            _subpackageSwitch(subpackage, enabled),
                            const SizedBox(width: 2),
                            Icon(
                              Icons.chevron_right_rounded,
                              size: 18,
                              color: Theme.of(
                                context,
                              ).colorScheme.onSurfaceVariant,
                            ),
                          ],
                        ),
                      ),
                  ],
                ),
        ),
      if (graph.nodes.isNotEmpty)
        ToolPkgDependencyTree(
          clients: _clients,
          rootId: runtime.packageName,
          nodes: graph.nodes.toList(),
        ),
      if (details != null && details.workspaceTemplates.isNotEmpty)
        StoreDetailSection(
          title: context.l10n.uiExtensionDetailScreenTitle7,
          count: details.workspaceTemplates.length,
          child: StoreGroupedList(
            children: <Widget>[
              for (final template in details.workspaceTemplates)
                StoreListRow(
                  leading: const StoreRowGlyph(
                    icon: Icons.folder_copy_outlined,
                  ),
                  title: template.displayName,
                  subtitle: template.description,
                  trailing: StoreBadge(label: template.projectType),
                ),
            ],
          ),
        ),
      if (runtime.desktopWidgets.isNotEmpty)
        StoreDetailSection(
          title: context.l10n.uiExtensionDetailScreenTitle8,
          count: runtime.desktopWidgets.length,
          child: StoreGroupedList(
            children: <Widget>[
              StoreListRow(
                leading: const StoreRowGlyph(icon: Icons.widgets_outlined),
                title: context.l10n.uiExtensionDetailScreenTitle9,
                subtitle: enabled
                    ? context.l10n.uiExtensionDetailScreenSubtitle2
                    : context.l10n.uiExtensionDetailScreenSubtitle3,
                trailing: const Icon(Icons.chevron_right_rounded),
                onTap: enabled ? () => _openDesktopWidgets(runtime) : null,
              ),
            ],
          ),
        ),
      StoreDetailSection(
        title: context.l10n.uiExtensionDetailScreenTitle10,
        child: Wrap(
          spacing: 8,
          runSpacing: 8,
          children: <Widget>[
            _ContentCount(
              label: context.l10n.uiExtensionDetailScreenLabel7,
              count: runtime.resources.length,
            ),
            _ContentCount(
              label: context.l10n.uiExtensionDetailScreenLabel8,
              count: runtime.uiModules.length,
            ),
            _ContentCount(
              label: context.l10n.uiExtensionDetailScreenLabel9,
              count: runtime.navigationEntries.length,
            ),
            _ContentCount(
              label: context.l10n.uiExtensionDetailScreenTitle8,
              count: runtime.desktopWidgets.length,
            ),
            _ContentCount(
              label: context.l10n.uiExtensionDetailScreenTitle7,
              count: runtime.workspaceTemplates.length,
            ),
            _ContentCount(
              label: context.l10n.uiExtensionDetailScreenLabel10,
              count: runtime.aiProviders.length,
            ),
          ],
        ),
      ),
    ];
  }

  /// Opens the subpackage dialog that explains what the child contributes.
  void _openSubpackageDialog(core_proxy.ToolPkgSubpackageInfo subpackage) {
    showDialog<void>(
      context: context,
      builder: (context) =>
          ToolPkgSubpackageDialog(clients: _clients, subpackage: subpackage),
    );
  }

  Widget _subpackageSwitch(
    core_proxy.ToolPkgSubpackageInfo subpackage,
    bool containerEnabled,
  ) {
    if (_togglingSubpackages.contains(subpackage.packageName)) {
      return const SizedBox.square(
        dimension: 22,
        child: CircularProgressIndicator(strokeWidth: 2),
      );
    }
    return Switch(
      value: subpackage.enabled,
      materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
      onChanged: containerEnabled
          ? (value) => _setSubpackageEnabled(subpackage, value)
          : null,
    );
  }

  Future<void> _setSubpackageEnabled(
    core_proxy.ToolPkgSubpackageInfo subpackage,
    bool enabled,
  ) async {
    setState(() => _togglingSubpackages.add(subpackage.packageName));
    try {
      final success = await _clients.application
          .packageManager()
          .setToolPkgSubpackageEnabled(
            subpackagePackageName: subpackage.packageName,
            enabled: enabled,
          );
      if (!success) {
        throw StateError(
          AppLocalizationContext.current.uiExtensionDetailScreenSetSubpackageEnabled(
            (subpackage.packageName).toString(),
          ),
        );
      }
      await _loadDetails();
    } catch (error, stackTrace) {
      debugPrint('Failed to toggle ToolPkg subpackage: $error\n$stackTrace');
      _showError(error);
    } finally {
      if (mounted) {
        setState(() => _togglingSubpackages.remove(subpackage.packageName));
      }
    }
  }

  /// Opens the only standalone route directly or asks the user to select one.
  Future<void> _chooseUi(
    core_proxy.ToolPkgContainerRuntime runtime,
    List<core_proxy.ToolPkgUiRouteRuntime> routes,
  ) async {
    if (routes.length == 1) {
      _openUi(runtime, routes.single.routeId);
      return;
    }
    final selected = await showDialog<String>(
      context: context,
      builder: (context) => SimpleDialog(
        title: Text(context.l10n.uiExtensionDetailScreenTitle11),
        children: [
          for (final route in routes)
            SimpleDialogOption(
              onPressed: () => Navigator.of(context).pop(route.routeId),
              child: Text(
                localizedText(route.title).trim().isEmpty
                    ? route.id
                    : localizedText(route.title),
              ),
            ),
        ],
      ),
    );
    if (!mounted || selected == null) return;
    _openUi(runtime, selected);
  }

  /// Launches the exact route selected by the detail page.
  void _openUi(core_proxy.ToolPkgContainerRuntime runtime, String routeId) {
    // Use the same back stack as the sidebar so a plugin can navigate to
    // another shell page without a Flutter overlay covering the destination.
    if (AppRouteDiscoveryGateway.contains(routeId)) {
      AppRouterGateway.navigate(
        routeId: routeId,
        source: RouteEntrySource.script,
      );
      return;
    }
    Navigator.of(context).push(
      MaterialPageRoute<void>(
        builder: (context) => ToolPkgUiLauncherScreen(
          clients: _clients,
          plugin: runtime,
          initialRouteId: routeId,
          dismissOnExternalNavigation: true,
        ),
      ),
    );
  }

  void _openDesktopWidgets(core_proxy.ToolPkgContainerRuntime runtime) {
    Navigator.of(context).push(
      MaterialPageRoute<void>(
        builder: (context) =>
            ToolPkgDesktopWidgetsScreen(clients: _clients, plugin: runtime),
      ),
    );
  }

  // ------------------------------------------------------------------- script

  /// Places configuration before the tools that use it.
  List<Widget> _scriptSections(_ScriptDetails data) {
    final package = data.package;
    final colorScheme = Theme.of(context).colorScheme;

    /// Opens the current package and focuses the tapped declaration.
    Future<void> editEnvironment([String? variable]) =>
        PackageEnvironmentVariablesDialog.show(
          context: context,
          clients: _clients,
          package: package,
          focusVariable: variable,
        );

    return <Widget>[
      if (package.env.isNotEmpty)
        StoreDetailSection(
          title: context.l10n.environmentVariables,
          count: package.env.length,
          trailing: TextButton.icon(
            style: SettingsControlStyles.sectionTextButton(),
            onPressed: () => editEnvironment(),
            icon: const Icon(Icons.edit_outlined, size: 18),
            label: Text(context.l10n.edit),
          ),
          child: StoreGroupedList(
            children: <Widget>[
              for (final env in package.env)
                StoreListRow(
                  leading: const StoreRowGlyph(icon: Icons.key_outlined),
                  title: env.name,
                  onTap: () => editEnvironment(env.name),
                  monospaceTitle: true,
                  subtitle: localizedText(env.description),
                  trailing: env.requiredValue
                      ? StoreBadge(
                          label: context.l10n.required,
                          color: colorScheme.errorContainer,
                          foreground: colorScheme.onErrorContainer,
                        )
                      : null,
                ),
            ],
          ),
        ),
      StoreDetailSection(
        title: context.l10n.toolApprovalToolLabel,
        count: package.tools.length,
        child: package.tools.isEmpty
            ? _EmptyLine(text: context.l10n.uiExtensionDetailScreenText4)
            : StoreGroupedList(
                children: <Widget>[
                  for (final tool in package.tools)
                    StoreListRow(
                      leading: const StoreRowGlyph(icon: Icons.build_outlined),
                      title: _toolTitle(tool),
                      subtitle: localizedText(tool.description),
                      footer: Wrap(
                        spacing: 6,
                        runSpacing: 6,
                        children: <Widget>[
                          StoreBadge(label: tool.name, icon: Icons.tag_rounded),
                          for (final parameter in tool.parameters)
                            StoreBadge(
                              label:
                                  '${parameter.name}${parameter.requiredValue ? ' *' : ''}',
                            ),
                        ],
                      ),
                      trailing: StoreGetButton(
                        label: context
                            .l10n
                            .uiDecentralizedFiberTopologyPanelChild7,
                        icon: Icons.play_arrow_rounded,
                        onPressed: () => _runPackageTool(package, tool),
                      ),
                    ),
                ],
              ),
      ),
      if (package.states.isNotEmpty)
        StoreDetailSection(
          title: context.l10n.states,
          count: package.states.length,
          child: StoreGroupedList(
            children: <Widget>[
              for (final state in package.states)
                StoreListRow(
                  leading: const StoreRowGlyph(icon: Icons.rule_outlined),
                  title: state.id,
                  subtitle: <String>[
                    context.l10n.uiExtensionDetailScreenSubtitle4(
                      (state.condition).toString(),
                    ),
                    context.l10n.uiExtensionDetailScreenSubtitle5(
                      (state.tools.length).toString(),
                    ),
                    if (state.excludeTools.isNotEmpty)
                      context.l10n.uiExtensionDetailScreenSubtitle6(
                        (state.excludeTools.length).toString(),
                      ),
                    if (state.inheritTools)
                      context.l10n.uiExtensionDetailScreenSubtitle7,
                  ].join(' · '),
                ),
            ],
          ),
        ),
    ];
  }

  String _toolTitle(core_proxy.PackageTool tool) {
    final display = tool.display;
    if (display != null) {
      final label = localizedText(display.label).trim();
      if (label.isNotEmpty) {
        return label;
      }
    }
    return tool.name;
  }

  void _runPackageTool(
    core_proxy.ToolPackage package,
    core_proxy.PackageTool tool,
  ) {
    showDialog<void>(
      context: context,
      builder: (context) => PackageToolRunDialog(
        packageName: package.name,
        tool: tool,
        clients: _clients,
      ),
    );
  }

  // -------------------------------------------------------------------- skill

  List<Widget> _skillSections(_SkillDetails data) {
    final content = data.content;
    return <Widget>[
      StoreDetailSection(
        title: 'SKILL.md',
        child: content == null || content.trim().isEmpty
            ? _EmptyLine(text: context.l10n.uiExtensionDetailScreenText5)
            : _CollapsibleCode(text: content),
      ),
    ];
  }

  // ---------------------------------------------------------------------- mcp

  List<Widget> _mcpSections(
    core_proxy.ExtensionCatalogEntry entry,
    bool enabled,
    _McpDetails data,
  ) {
    final theme = Theme.of(context);
    final server = data.server;
    final tools =
        data.status?.cachedTools ?? const <core_proxy.CachedToolInfo>[];
    final running = entry.runtimeState == 'running';
    final success = theme.brightness == Brightness.dark
        ? const Color(0xFF7BD88F)
        : const Color(0xFF2E7D4F);
    final configItems = server == null
        ? const <StoreInfoItem>[]
        : _mcpConfigItems(server);
    return <Widget>[
      StoreDetailSection(
        title: context.l10n.uiDecentralizedFiberTopologyPanelChild7,
        child: StoreGroupedList(
          children: <Widget>[
            StoreListRow(
              leading: StoreRowGlyph(
                icon: running
                    ? Icons.play_circle_outline_rounded
                    : Icons.pause_circle_outline_rounded,
                color: running ? success : null,
              ),
              title: running
                  ? context.l10n.uiTopBarCapsuleModelsExecutionActivityLabel5
                  : (enabled
                        ? context.l10n.uiExtensionEntryTilesLabel7
                        : context.l10n.uiExtensionEntryTilesLabel8),
              subtitle: entry.scope == 'localOnly'
                  ? context.l10n.uiExtensionDetailScreenSubtitle8
                  : context.l10n.uiExtensionDetailScreenSubtitle9,
              trailing: _mcpBusy
                  ? const SizedBox.square(
                      dimension: 22,
                      child: CircularProgressIndicator(strokeWidth: 2),
                    )
                  : Wrap(
                      spacing: 4,
                      children: <Widget>[
                        TextButton.icon(
                          style: SettingsControlStyles.sectionTextButton(),
                          onPressed: !enabled || server == null
                              ? null
                              : () => _runMcpLifecycle(
                                  () => running
                                      ? restartMcpServer(
                                          clients: _clients,
                                          serverId: entry.id,
                                        )
                                      : startMcpServer(
                                          clients: _clients,
                                          serverId: entry.id,
                                        ),
                                ),
                          icon: Icon(
                            running
                                ? Icons.restart_alt_rounded
                                : Icons.play_arrow_rounded,
                            size: 18,
                          ),
                          label: Text(
                            running
                                ? context.l10n.uiExtensionDetailScreenLabel11
                                : context.l10n.uiExtensionDetailScreenLabel12,
                          ),
                        ),
                        if (running)
                          TextButton.icon(
                            style: SettingsControlStyles.sectionTextButton(),
                            onPressed: () => _runMcpLifecycle(
                              () => killMcpServer(
                                clients: _clients,
                                serverId: entry.id,
                              ),
                            ),
                            icon: const Icon(Icons.stop_rounded, size: 18),
                            label: Text(context.l10n.stop),
                          ),
                      ],
                    ),
            ),
          ],
        ),
      ),
      StoreDetailSection(
        title: context.l10n.uiMCPImportDialogOptions,
        trailing: TextButton.icon(
          style: SettingsControlStyles.sectionTextButton(),
          onPressed: server == null || _mcpBusy
              ? null
              : () => _editMcpConfig(server),
          icon: const Icon(Icons.edit_outlined, size: 18),
          label: Text(context.l10n.edit),
        ),
        child: configItems.every((item) => item.value.trim().isEmpty)
            ? _EmptyLine(text: context.l10n.uiExtensionDetailScreenText6)
            : StoreInfoTable(items: configItems),
      ),
      StoreDetailSection(
        title: context.l10n.toolApprovalToolLabel,
        count: tools.length,
        child: tools.isEmpty
            ? _EmptyLine(text: context.l10n.uiExtensionDetailScreenText7)
            : StoreGroupedList(
                children: <Widget>[
                  for (final tool in tools)
                    StoreListRow(
                      leading: const StoreRowGlyph(icon: Icons.build_outlined),
                      title: tool.name,
                      subtitle: tool.description,
                      footer: _mcpParameterBadges(tool),
                      trailing: StoreGetButton(
                        label: context
                            .l10n
                            .uiDecentralizedFiberTopologyPanelChild7,
                        icon: Icons.play_arrow_rounded,
                        onPressed: () => _runMcpTool(entry.id, tool),
                      ),
                    ),
                ],
              ),
      ),
    ];
  }

  Widget? _mcpParameterBadges(core_proxy.CachedToolInfo tool) {
    final names = mcpToolParameterNames(tool.inputSchema);
    if (names.isEmpty) {
      return null;
    }
    return Wrap(
      spacing: 6,
      runSpacing: 6,
      children: <Widget>[for (final name in names) StoreBadge(label: name)],
    );
  }

  List<StoreInfoItem> _mcpConfigItems(core_proxy.ServerConfig server) {
    return <StoreInfoItem>[
      StoreInfoItem('URL', server.url ?? ''),
      StoreInfoItem(
        context.l10n.uiMCPConfigDialogsLabelText2,
        server.type ?? '',
      ),
      StoreInfoItem(
        context.l10n.uiMentionSuggestionPanelZh,
        server.command.trim().isEmpty
            ? ''
            : <String>[server.command, ...server.args].join(' '),
      ),
      StoreInfoItem(
        context.l10n.environmentVariables,
        server.env.keys.join(', '),
      ),
      StoreInfoItem('Headers', server.headers.keys.join(', ')),
      StoreInfoItem(
        context.l10n.uiExtensionDetailScreenMcpConfigItems,
        server.autoApprove.join(', '),
      ),
    ];
  }

  Widget _mcpDescriptionActions(
    core_proxy.ExtensionCatalogEntry entry,
    _McpDetails details,
  ) {
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: <Widget>[
        IconButton(
          tooltip: context.l10n.uiExtensionDetailScreenTooltip,
          onPressed: _mcpBusy ? null : () => _editMcpMetadata(entry, details),
          icon: const Icon(Icons.edit_note_outlined),
        ),
        IconButton(
          tooltip: context.l10n.uiExtensionDetailScreenTooltip2,
          onPressed: _mcpBusy
              ? null
              : () => _regenerateMcpDescription(entry, details),
          icon: _describing
              ? const SizedBox.square(
                  dimension: 18,
                  child: CircularProgressIndicator(strokeWidth: 2),
                )
              : const Icon(Icons.auto_fix_high_outlined),
        ),
      ],
    );
  }

  /// Metadata to edit; servers without saved metadata start from the catalog entry.
  core_proxy.PluginMetadata _mcpMetadata(
    core_proxy.ExtensionCatalogEntry entry,
    _McpDetails details,
  ) {
    final metadata = details.metadata;
    if (metadata != null) {
      return metadata;
    }
    return core_proxy.PluginMetadata(
      name: entry.displayName,
      description: entry.description,
      author: entry.authors.join(', '),
      version: entry.version,
    );
  }

  Future<void> _afterMcpChange() async {
    await _controller.refresh();
    await _loadDetails();
  }

  /// Keeps lifecycle failures visible in the detail page after the toast closes.
  Future<void> _runMcpLifecycle(Future<String> Function() action) async {
    setState(() => _mcpBusy = true);
    try {
      await action();
      if (mounted) {
        setState(() => _mcpLifecycleError = null);
      }
      await _afterMcpChange();
    } catch (error, stackTrace) {
      debugPrint('Failed to update MCP lifecycle: $error\n$stackTrace');
      if (mounted) {
        setState(() => _mcpLifecycleError = error.toString());
      }
      _showError(error);
    } finally {
      if (mounted) {
        setState(() => _mcpBusy = false);
      }
    }
  }

  Future<void> _regenerateMcpDescription(
    core_proxy.ExtensionCatalogEntry entry,
    _McpDetails details,
  ) async {
    setState(() {
      _mcpBusy = true;
      _describing = true;
    });
    try {
      final metadata = _mcpMetadata(entry, details);
      final generated = await _clients.application
          .mcpRepository()
          .generatePluginDescription(
            pluginId: entry.id,
            pluginName: metadata.name,
          );
      await _clients.permissionsMcpRuntimeMcpLocalServer
          .addOrUpdatePluginMetadata(
            pluginId: entry.id,
            metadata: core_proxy.PluginMetadata(
              name: metadata.name,
              description: generated,
              author: metadata.author,
              version: metadata.version,
            ),
          );
      await _afterMcpChange();
    } catch (error, stackTrace) {
      debugPrint('Failed to regenerate MCP description: $error\n$stackTrace');
      _showError(error);
    } finally {
      if (mounted) {
        setState(() {
          _mcpBusy = false;
          _describing = false;
        });
      }
    }
  }

  void _editMcpMetadata(
    core_proxy.ExtensionCatalogEntry entry,
    _McpDetails details,
  ) {
    showDialog<void>(
      context: context,
      builder: (context) => MCPMetadataEditDialog(
        serverId: entry.id,
        metadata: _mcpMetadata(entry, details),
        clients: _clients,
        onSaved: _afterMcpChange,
      ),
    );
  }

  void _editMcpConfig(core_proxy.ServerConfig server) {
    showDialog<void>(
      context: context,
      builder: (context) => MCPConfigEditDialog(
        serverId: widget.id,
        server: server,
        clients: _clients,
        onSaved: _afterMcpChange,
      ),
    );
  }

  void _runMcpTool(String serverId, core_proxy.CachedToolInfo tool) {
    showDialog<void>(
      context: context,
      builder: (context) =>
          MCPToolRunDialog(serverId: serverId, tool: tool, clients: _clients),
    );
  }

  // ----------------------------------------------------------- info & manage

  List<StoreInfoItem> _infoItems(core_proxy.ExtensionCatalogEntry entry) {
    final details = _details;
    final marketEntryId = entry.marketEntryId;
    return <StoreInfoItem>[
      StoreInfoItem('ID', entry.id),
      StoreInfoItem(
        context.l10n.uiExtensionDetailScreenLabel2,
        StoreKind.of(entry.kind).label,
      ),
      StoreInfoItem(context.l10n.version, entry.version),
      StoreInfoItem(context.l10n.author, entry.authors.join('、')),
      StoreInfoItem(
        context.l10n.source,
        entry.isCustomized
            ? context.l10n.uiExtensionDetailScreenInfoItems(
                (storeSourceLabel(entry.source)).toString(),
              )
            : storeSourceLabel(entry.source),
      ),
      StoreInfoItem(context.l10n.category, entry.category),
      if (details is _ToolPkgDetails) ...<StoreInfoItem>[
        StoreInfoItem(
          context.l10n.uiArtifactPublishScreenLabelText2,
          details.runtime.apiVersion,
        ),
        StoreInfoItem(context.l10n.entry, details.runtime.mainEntry),
        StoreInfoItem(
          context.l10n.deviceSpaceRelayPath,
          details.runtime.sourcePath,
        ),
        StoreInfoItem(
          context.l10n.uiExtensionDetailScreenInfoItems2,
          details.runtime.license ?? '',
        ),
      ],
      if (details is _ScriptDetails) ...<StoreInfoItem>[
        StoreInfoItem(
          context.l10n.uiArtifactPublishScreenLabelText2,
          details.package.apiVersion,
        ),
        StoreInfoItem(
          context.l10n.defaultStatus,
          details.package.enabledByDefault
              ? context.l10n.enabledByDefault
              : context.l10n.disabledByDefault,
        ),
      ],
      if (marketEntryId != null)
        StoreInfoItem(
          context.l10n.uiExtensionDetailScreenInfoItems3,
          marketEntryId,
        ),
    ];
  }

  String _removeMessage(core_proxy.ExtensionCatalogEntry entry) {
    final customized = entry.isCustomized;
    final name = '「${entry.displayName}」';
    return customized
        ? context.l10n.uiExtensionDetailScreenManageCard((name).toString())
        : entry.scope == 'space'
        ? context.l10n.uiExtensionDetailScreenManageCard2((name).toString())
        : context.l10n.uiExtensionDetailScreenManageCard3((name).toString());
  }

  Widget _manageCard(core_proxy.ExtensionCatalogEntry entry, bool busy) {
    final colorScheme = Theme.of(context).colorScheme;
    final customized = entry.isCustomized;
    final removable = entry.source != 'builtin' || customized;
    if (!removable) {
      return _EmptyLine(text: context.l10n.uiExtensionDetailScreenText8);
    }
    return StoreGroupedList(
      children: <Widget>[
        StoreInlineConfirm(
          message: _removeMessage(entry),
          confirmLabel: customized
              ? context.l10n.uiExtensionDetailScreenConfirmLabel3
              : context.l10n.creatorRemove,
          destructive: true,
          onConfirm: () => _remove(entry),
          trigger: (context, requestConfirm) => StoreListRow(
            leading: StoreRowGlyph(
              icon: customized
                  ? Icons.restore_rounded
                  : Icons.delete_outline_rounded,
              color: colorScheme.error,
            ),
            title: customized
                ? context.l10n.uiExtensionDetailScreenConfirmLabel3
                : context.l10n.uiExtensionDetailScreenTitle12,
            subtitle: customized
                ? context.l10n.uiExtensionDetailScreenSubtitle10
                : context.l10n.uiExtensionDetailScreenSubtitle11,
            trailing: TextButton(
              onPressed: busy ? null : requestConfirm,
              style: SettingsControlStyles.sectionTextButton().copyWith(
                foregroundColor: WidgetStatePropertyAll<Color>(
                  colorScheme.error,
                ),
              ),
              child: Text(
                customized
                    ? context.l10n.uiExtensionDetailScreenChild4
                    : context.l10n.creatorRemove,
              ),
            ),
          ),
        ),
      ],
    );
  }

  Future<void> _remove(core_proxy.ExtensionCatalogEntry entry) async {
    final removed = await _run(() => _controller.remove(entry));
    if (removed && !entry.isCustomized && mounted) {
      // The extension is gone; return to where the user came from.
      unawaited(Navigator.of(context).maybePop());
    }
  }

  Future<void> _confirmRemoval(core_proxy.ExtensionCatalogEntry entry) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        content: Text(_removeMessage(entry)),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(context.l10n.cancel),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(context.l10n.creatorRemove),
          ),
        ],
      ),
    );
    if (confirmed == true && mounted) await _remove(entry);
  }

  Widget _overflowMenu(core_proxy.ExtensionCatalogEntry entry) {
    return PopupMenuButton<String>(
      tooltip: context.l10n.extensionsMore,
      icon: const Icon(Icons.more_vert_rounded),
      onSelected: (value) {
        switch (value) {
          case 'remove':
            unawaited(_confirmRemoval(entry));
          case 'copy-id':
            unawaited(Clipboard.setData(ClipboardData(text: entry.id)));
            ScaffoldMessenger.of(context).showSnackBar(
              SnackBar(
                content: Text(context.l10n.extensionQuickIdCopied),
                behavior: SnackBarBehavior.floating,
              ),
            );
          case 'reload':
            unawaited(_loadDetails());
          case 'environment':
            if (_environmentPackages.isNotEmpty) {
              unawaited(
                PackageEnvironmentVariablesDialog.show(
                  context: context,
                  clients: _clients,
                  packages: _environmentPackages,
                ),
              );
            }
        }
      },
      itemBuilder: (context) => <PopupMenuEntry<String>>[
        PopupMenuItem<String>(
          value: 'copy-id',
          child: ListTile(
            leading: Icon(Icons.copy_rounded),
            title: Text(context.l10n.extensionQuickCopyId),
          ),
        ),
        PopupMenuItem<String>(
          value: 'reload',
          child: ListTile(
            leading: Icon(Icons.refresh_rounded),
            title: Text(context.l10n.uiExtensionDetailScreenTitle13),
          ),
        ),
        if (_environmentPackages.isNotEmpty)
          PopupMenuItem<String>(
            value: 'environment',
            child: ListTile(
              leading: const Icon(Icons.key_outlined),
              title: Text(context.l10n.extensionsEnvironment),
            ),
          ),
        if (entry.source != 'builtin' && !entry.isCustomized)
          PopupMenuItem<String>(
            value: 'remove',
            enabled: !_controller.isBusy(
              ExtensionCatalogController.entryKey(entry),
            ),
            child: ListTile(
              leading: const Icon(Icons.delete_outline_rounded),
              title: Text(context.l10n.uiExtensionDetailScreenTitle12),
            ),
          ),
      ],
    );
  }

  /// Shows the declared ID even when the successor is outside the local catalog.
  Widget _deprecationNotice(String? replacement) {
    final name = replacement == null
        ? null
        : _controller.findEntry('toolpkg', replacement)?.displayName ??
              _controller.findCandidate('toolpkg', replacement)?.displayName;
    return Padding(
      padding: const EdgeInsets.only(top: 20),
      child: StoreNoticeCard(
        icon: Icons.info_outline_rounded,
        title: context.l10n.extensionDeprecated,
        message: replacement == null
            ? null
            : context.l10n.extensionReplacement(replacement),
        action: name == null || replacement == null
            ? null
            : TextButton(
                onPressed: () =>
                    openExtensionDetail(kind: 'toolpkg', id: replacement),
                child: Text(name),
              ),
      ),
    );
  }

  // ---------------------------------------------------------------- candidate

  Widget _buildCandidate(
    BuildContext context,
    core_proxy.ExtensionCatalogCandidate candidate,
  ) {
    final kind = StoreKind.of(candidate.kind);
    final busy = _controller.isBusy(
      ExtensionCatalogController.candidateKey(candidate),
    );
    final requiredScope = candidate.requiredScope;
    final scope = requiredScope ?? _installScope;
    final wide = MediaQuery.sizeOf(context).width >= 600;
    return StoreDetailScaffold(
      header: StoreDetailHeader(
        icon: ExtensionAvatar(
          seed: '${candidate.kind}:${candidate.id}',
          label: candidate.displayName,
          size: wide ? 88 : 72,
          busy: busy,
        ),
        title: candidate.displayName,
        subtitle: <String>[
          if (candidate.authors.isNotEmpty) candidate.authors.join('、'),
          context.l10n.uiStoreVisualsMessage3,
        ].join(' · '),
        badges: <Widget>[
          StoreBadge(label: kind.label, icon: kind.icon),
          if (candidate.version.trim().isNotEmpty)
            StoreBadge(label: 'v${candidate.version}'),
          StoreBadge(
            label: context.l10n.uiExtensionDetailScreenLabel13,
            icon: Icons.offline_bolt_outlined,
          ),
        ],
        actions: <Widget>[
          StoreGetButton(
            label: context.l10n.localModelsInstall,
            icon: Icons.download_rounded,
            prominent: true,
            large: true,
            busy: busy,
            onPressed: () =>
                _run(() => _controller.installCandidate(candidate, scope)),
          ),
          if (requiredScope == null)
            SettingsSegmentedSelector<String>(
              value: _installScope,
              onChanged: (value) {
                if (!busy) {
                  setState(() => _installScope = value);
                }
              },
              segments: <ButtonSegment<String>>[
                for (final option in const <String>['device', 'space'])
                  ButtonSegment<String>(
                    value: option,
                    icon: Icon(storeScopeIcon(option), size: 16),
                    label: Text(storeScopeLabel(option)),
                  ),
              ],
            )
          else
            StoreBadge(
              label: context.l10n.uiExtensionDetailScreenLabel14(
                (storeScopeLabel(requiredScope)).toString(),
              ),
              icon: storeScopeIcon(requiredScope),
            ),
        ],
      ),
      children: <Widget>[
        StoreStatsStrip(
          stats: <StoreStat>[
            StoreStat(
              label: context.l10n.uiExtensionDetailScreenLabel2,
              value: kind.label,
              icon: kind.icon,
            ),
            if (candidate.version.trim().isNotEmpty)
              StoreStat(label: context.l10n.version, value: candidate.version),
            if (candidate.subpackageCount > 0)
              StoreStat(
                label: context.l10n.subpackages,
                value: '${candidate.subpackageCount}',
              ),
            if (candidate.kind == 'script' && candidate.toolCount > 0)
              StoreStat(
                label: context.l10n.toolApprovalToolLabel,
                value: '${candidate.toolCount}',
              ),
            StoreStat(
              label: context.l10n.uiExtensionDetailScreenLabel15,
              value: storeScopeLabel(scope),
              icon: storeScopeIcon(scope),
            ),
          ],
        ),
        if (candidate.deprecated) _deprecationNotice(candidate.replacement),
        if (candidate.description.trim().isNotEmpty)
          StoreDetailSection(
            title: context.l10n.uiMCPConfigDialogsLabelText,
            child: StoreExpandableText(text: candidate.description),
          ),
        StoreDetailSection(
          title: context.l10n.uiExtensionDetailScreenTitle14,
          child: StoreGroupedList(
            children: <Widget>[
              StoreListRow(
                leading: StoreRowGlyph(icon: storeScopeIcon(scope)),
                title: storeScopeLabel(scope),
                subtitle: scope == 'space'
                    ? context.l10n.uiExtensionDetailScreenSubtitle12
                    : context.l10n.uiExtensionDetailScreenSubtitle13,
              ),
            ],
          ),
        ),
        StoreDetailSection(
          title: context.l10n.uiExtensionDetailScreenTitle2,
          child: StoreInfoTable(
            items: <StoreInfoItem>[
              StoreInfoItem('ID', candidate.id),
              StoreInfoItem(
                context.l10n.uiExtensionDetailScreenLabel2,
                kind.label,
              ),
              StoreInfoItem(context.l10n.version, candidate.version),
              StoreInfoItem(context.l10n.author, candidate.authors.join('、')),
              StoreInfoItem(context.l10n.category, candidate.category),
              StoreInfoItem(
                context.l10n.source,
                context.l10n.uiExtensionDetailScreenItems4,
              ),
            ],
          ),
        ),
      ],
    );
  }

  // ------------------------------------------------------------------ helpers

  /// Runs an action and reports a failure in a SnackBar; returns success.
  Future<bool> _run(Future<void> Function() action) async {
    try {
      await action();
      return true;
    } catch (error, stackTrace) {
      debugPrint('Extension action failed: $error\n$stackTrace');
      _showError(error);
      return false;
    }
  }

  void _showError(Object error) {
    if (!mounted) {
      return;
    }
    ScaffoldMessenger.of(context).showSnackBar(
      SnackBar(content: Text('$error'), behavior: SnackBarBehavior.floating),
    );
  }
}

/// Presents dependency issues using the installed plugin's localized name.
Widget _dependencyIssueCard(
  BuildContext context,
  core_proxy.ToolPkgDependencyIssue issue,
  _ToolPkgDetails data,
) {
  final l10n = context.l10n;
  // Missing dependencies have no installed manifest from which to read a name.
  final languageCode = Localizations.localeOf(context).languageCode;
  final name = issue.code == 'missing'
      ? issue.id
      : localizedText(
          data.runtimes
              .singleWhere((runtime) => runtime.packageName == issue.id)
              .displayName,
          languageCode: languageCode,
        );
  return StoreNoticeCard(
    icon: _isPause(issue)
        ? Icons.pause_circle_outline_rounded
        : Icons.link_off_rounded,
    tone: _isPause(issue) ? StoreNoticeTone.info : StoreNoticeTone.error,
    title: l10n.extensionDependencyIssueTitle(
      issue.code == 'suspended_by'
          ? localizedText(data.runtime.displayName, languageCode: languageCode)
          : name,
      _dependencyIssueStatus(issue, l10n),
    ),
    message: _dependencyIssueDescription(issue, name, l10n),
  );
}

/// Recognizes direct and inherited pauses without treating them as failures.
bool _isPause(core_proxy.ToolPkgDependencyIssue issue) =>
    issue.code == 'suspended_by' || issue.code == 'suspended';

/// Describes why a prerequisite prevents automatic loading.
String _dependencyIssueStatus(
  core_proxy.ToolPkgDependencyIssue issue,
  AppLocalizations l10n,
) {
  return switch (issue.code) {
    'missing' => l10n.extensionDependencyMissing,
    'disabled' => l10n.extensionDependencyDisabled,
    'version_incompatible' => l10n.extensionDependencyIncompatible,
    'unresolved' => l10n.extensionDependencyUnresolved,
    'suspended' => l10n.extensionDependencySuspended,
    'suspended_by' => l10n.extensionDependencySuspendedBy,
    _ => throw StateError(
      'Unsupported ToolPkg dependency issue code: ${issue.code}',
    ),
  };
}

/// Explains the prerequisite failure and its declared version range.
String _dependencyIssueDescription(
  core_proxy.ToolPkgDependencyIssue issue,
  String pluginName,
  AppLocalizations l10n,
) {
  final base = switch (issue.code) {
    'missing' => l10n.extensionDependencyMissingDescription,
    'disabled' => l10n.extensionDependencyDisabledDescription,
    'version_incompatible' => l10n.extensionDependencyIncompatibleDescription,
    'unresolved' => l10n.extensionDependencyUnresolvedDescription,
    'suspended' => l10n.extensionDependencySuspendedDescription,
    'suspended_by' => l10n.extensionDependencySuspendedByDescription(
      pluginName,
    ),
    _ => throw StateError(
      'Unsupported ToolPkg dependency issue code: ${issue.code}',
    ),
  };
  final ranges = <String>[
    if (issue.requiredMinVersion != null)
      l10n.extensionDependencyMinVersion(issue.requiredMinVersion!),
    if (issue.requiredMaxVersion != null)
      l10n.extensionDependencyMaxVersion(issue.requiredMaxVersion!),
    if (issue.installedVersion != null)
      l10n.extensionDependencyInstalledVersion(issue.installedVersion!),
  ];
  return ranges.isEmpty
      ? base
      : l10n.extensionDependencyDescriptionWithVersions(
          base,
          ranges.join(' · '),
        );
}

/// Labeled switch for enabling an installed extension.
class _EnableToggle extends StatelessWidget {
  const _EnableToggle({
    required this.label,
    required this.value,
    required this.busy,
    required this.onChanged,
  });

  final String label;
  final bool value;
  final bool busy;
  final ValueChanged<bool> onChanged;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final motion = ExtensionMotion.of(context);
    return AnimatedContainer(
      duration: motion.standard,
      curve: ExtensionMotion.enter,
      height: 38,
      padding: const EdgeInsets.only(left: 14, right: 4),
      decoration: ShapeDecoration(
        color: value
            ? colorScheme.primaryContainer.withValues(alpha: 0.45)
            : colorScheme.surface.withValues(alpha: 0),
        shape: StadiumBorder(
          side: BorderSide(
            color: value
                ? colorScheme.primary.withValues(alpha: 0.35)
                : colorScheme.outlineVariant,
          ),
        ),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          AnimatedSize(
            duration: motion.fast,
            child: busy
                ? const Padding(
                    padding: EdgeInsets.only(right: 8),
                    child: SizedBox.square(
                      dimension: 14,
                      child: CircularProgressIndicator(strokeWidth: 2),
                    ),
                  )
                : const SizedBox.shrink(),
          ),
          AnimatedSwitcher(
            duration: motion.fast,
            child: Text(
              label,
              key: ValueKey<String>(label),
              style: theme.textTheme.labelLarge?.copyWith(
                fontWeight: OperitFontWeight.bold,
              ),
            ),
          ),
          const SizedBox(width: 6),
          SizedBox(
            width: 52,
            child: Center(
              child: Switch(
                value: value,
                materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
                onChanged: busy ? null : onChanged,
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _ContentCount extends StatelessWidget {
  const _ContentCount({required this.label, required this.count});

  final String label;
  final int count;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final active = count > 0;
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
      decoration: BoxDecoration(
        color: storeCardColor(theme.colorScheme),
        borderRadius: BorderRadius.circular(8),
        border: Border.all(color: storeCardBorderColor(theme.colorScheme)),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          Text(
            '$count',
            style: theme.textTheme.titleSmall?.copyWith(
              fontWeight: OperitFontWeight.bold,
              color: active
                  ? theme.colorScheme.onSurface
                  : theme.colorScheme.onSurfaceVariant,
            ),
          ),
          const SizedBox(width: 6),
          Text(
            label,
            style: theme.textTheme.bodySmall?.copyWith(
              color: theme.colorScheme.onSurfaceVariant,
            ),
          ),
        ],
      ),
    );
  }
}

class _EmptyLine extends StatelessWidget {
  const _EmptyLine({required this.text});

  final String text;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return StoreGroupedList(
      children: <Widget>[
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 14),
          child: Text(
            text,
            style: theme.textTheme.bodySmall?.copyWith(
              color: theme.colorScheme.onSurfaceVariant,
            ),
          ),
        ),
      ],
    );
  }
}

/// Monospace document preview that folds long content.
class _CollapsibleCode extends StatefulWidget {
  const _CollapsibleCode({required this.text});

  final String text;

  @override
  State<_CollapsibleCode> createState() => _CollapsibleCodeState();
}

class _CollapsibleCodeState extends State<_CollapsibleCode> {
  static const double _foldedHeight = 320;
  bool _expanded = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final motion = ExtensionMotion.of(context);
    final long = '\n'.allMatches(widget.text).length > 16;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: <Widget>[
        AnimatedSize(
          duration: motion.emphasized,
          curve: ExtensionMotion.enter,
          alignment: Alignment.topCenter,
          child: ConstrainedBox(
            constraints: BoxConstraints(
              maxHeight: !long || _expanded ? double.infinity : _foldedHeight,
            ),
            child: ClipRRect(
              borderRadius: storeCardRadius,
              child: Container(
                width: double.infinity,
                padding: const EdgeInsets.all(14),
                color: theme.colorScheme.surfaceContainerHighest.withValues(
                  alpha: 0.6,
                ),
                child: SingleChildScrollView(
                  physics: const NeverScrollableScrollPhysics(),
                  child: SelectableText(
                    widget.text,
                    style: theme.textTheme.bodySmall?.copyWith(
                      fontFamily: 'monospace',
                      height: 1.6,
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
        if (long)
          TextButton(
            onPressed: () => setState(() => _expanded = !_expanded),
            style: SettingsControlStyles.sectionTextButton(),
            child: Text(
              _expanded
                  ? context.l10n.noticeCollapse
                  : context.l10n.noticeExpand,
            ),
          ),
      ],
    );
  }
}

class _DetailsSkeleton extends StatelessWidget {
  const _DetailsSkeleton();

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.only(top: 24),
      child: StoreShimmer(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: <Widget>[
            const StoreSkeletonBox(width: 120, height: 16),
            const SizedBox(height: 12),
            for (var index = 0; index < 3; index += 1) ...<Widget>[
              const StoreSkeletonBox(height: 60, radius: 12),
              const SizedBox(height: 8),
            ],
          ],
        ),
      ),
    );
  }
}
