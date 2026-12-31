import 'package:flutter/widgets.dart';
import 'package:flutter_miuix/miuix.dart';
import '../../core/proxy/generated/CoreProxyModels.g.dart' as core;
import '../../data/preferences/UserPreferencesManager.dart';
import '../../l10n/AppLocalization.dart';
import '../features/chat/viewmodel/ChatViewModel.dart';
import 'controls.dart';
import 'frontend.dart' show MiuixFrontendConfig;

class MiuixPreferences extends StatefulWidget {
  const MiuixPreferences({
    super.key,
    required this.config,
    required this.model,
  });
  final MiuixFrontendConfig config;
  final ChatViewModel model;
  @override
  State<MiuixPreferences> createState() => _PreferencesState();
}

class _PreferencesState extends State<MiuixPreferences> {
  static const modes = ['system', 'light', 'dark'];
  final prefs = const UserPreferencesManager();
  late double scale = widget.config.fontScale;
  @override
  void didUpdateWidget(MiuixPreferences old) {
    super.didUpdateWidget(old);
    if (old.config.fontScale != widget.config.fontScale) {
      scale = widget.config.fontScale;
    }
  }

  @override
  Widget build(BuildContext context) {
    final l = context.l10n;
    final config = widget.config;
    final icons = MiuixIcons.os4;
    final language = UserPreferencesManager.appLanguage.value;
    return ListView(
      padding: const EdgeInsets.fromLTRB(14, 8, 14, 22),
      children: [
        MiuixCard(
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                MiuixText(
                  l.settingsAppearanceUiEngineTitle,
                  style: MiuixTheme.of(context).textStyles.subtitle,
                ),
                const SizedBox(height: 6),
                MiuixText(
                  l.settingsAppearanceUiEngineDescription,
                  style: MiuixTheme.of(context).textStyles.footnote1,
                  color: MiuixTheme.of(context).colors.onSurfaceSecondary,
                ),
                const SizedBox(height: 12),
                MiuixGlassSegmentedTabRow(
                  tabs: [
                    l.settingsAppearanceUiEngineMaterial,
                    l.settingsAppearanceUiEngineMiuix,
                  ],
                  selectedIndex: 1,
                  onSelect: (index) {
                    if (index == 0) {
                      guard(context, config.switchToMaterial);
                    }
                  },
                ),
                const SizedBox(height: 20),
                MiuixText(l.settingsAppearanceThemeSection),
                const SizedBox(height: 10),
                MiuixGlassSegmentedTabRow(
                  tabs: [
                    l.settingsAppearanceThemeSystem,
                    l.settingsAppearanceThemeLight,
                    l.settingsAppearanceThemeDark,
                  ],
                  selectedIndex: modes.indexOf(config.mode),
                  onSelect: (i) =>
                      guard(context, () => config.saveMode(modes[i])),
                ),
                const SizedBox(height: 18),
                MiuixText(
                  '${l.settingsAppearanceFontScale} · ${(scale * 100).round()}%',
                ),
                MiuixSlider(
                  value: scale.clamp(.85, 1.3),
                  min: .85,
                  max: 1.3,
                  onValueChanged: (v) => setState(() => scale = v),
                  onValueChangeFinished: () =>
                      guard(context, () => config.saveScale(scale)),
                ),
              ],
            ),
          ),
        ),
        const SizedBox(height: 14),
        MiuixCard(
          child: Column(
            children: [
              MiuixArrowPreference(
                title: l.settingsModelEditModelSettings,
                startAction: MiuixIcon(vector: icons.tune, size: 20),
                onClick: () => chooseModel(context, widget.model),
              ),
              MiuixArrowPreference(
                title: l.settingsModelProvidersSection,
                startAction: MiuixIcon(vector: icons.layers, size: 20),
                onClick: () => providers(context, widget.model),
              ),
              MiuixArrowPreference(
                title: l.settingsAppLanguageTitle,
                summary: language.nativeName ?? l.settingsAppLanguageSystem,
                startAction: MiuixIcon(vector: icons.translate, size: 20),
                onClick: () => guard(context, () async {
                  final choice = await osSheet<AppLanguage>(
                    context,
                    l.settingsAppLanguageTitle,
                    (ctx) => Column(
                      children: [
                        for (final option in AppLanguage.values)
                          MiuixBasicComponent(
                            title:
                                option.nativeName ??
                                l.settingsAppLanguageSystem,
                            onClick: () => Navigator.pop(ctx, option),
                          ),
                      ],
                    ),
                  );
                  if (choice != null) {
                    await prefs.saveAppLanguage(choice);
                  }
                }),
              ),
              ValueListenableBuilder(
                valueListenable: UserPreferencesManager.enterSendsMessage,
                builder: (context, enabled, _) => MiuixSwitchPreference(
                  title: l.settingsGlobalBehaviorEnterSendsMessage,
                  value: enabled ?? false,
                  onChanged: (v) =>
                      guard(context, () => prefs.saveEnterSendsMessage(v)),
                ),
              ),
              ValueListenableBuilder(
                valueListenable: UserPreferencesManager.keepScreenOnDuringWork,
                builder: (context, enabled, _) => MiuixSwitchPreference(
                  title: l.settingsGlobalBehaviorKeepScreenOn,
                  summary: l.settingsGlobalBehaviorKeepScreenOnDescription,
                  value: enabled,
                  onChanged: (v) =>
                      guard(context, () => prefs.saveKeepScreenOnDuringWork(v)),
                ),
              ),
            ],
          ),
        ),
      ],
    );
  }
}

Future<void> chooseModel(BuildContext context, ChatViewModel model) =>
    guard(context, () async {
      final l = context.l10n;
      final models = await model.clients.preferencesModelConfigManager
          .getAllModelSummaries();
      if (!context.mounted) return;
      if (models.isEmpty) {
        await providers(context, model);
        return;
      }
      final functions = model.clients.preferencesFunctionalConfigManager;
      final current = await functions.getModelBindingForFunction(
        functionType: core.FunctionType.chat,
      );
      if (!context.mounted) return;
      final selected = await osSheet<core.ProviderModelSummary>(
        context,
        l.model,
        (ctx) => Column(
          children: [
            for (final item in models)
              MiuixBasicComponent(
                title: item.modelId,
                summary: item.providerName,
                endActions: [
                  if (item.providerId == current.providerId &&
                      item.modelId == current.modelId)
                    MiuixIcon(
                      vector: MiuixIcons.basic.check,
                      tint: MiuixTheme.of(ctx).colors.primary,
                    ),
                ],
                onClick: () => Navigator.pop(ctx, item),
              ),
          ],
        ),
      );
      if (selected != null) {
        await functions.setModelForFunction(
          functionType: core.FunctionType.chat,
          providerId: selected.providerId,
          modelId: selected.modelId,
        );
      }
    });

Future<void> providers(BuildContext context, ChatViewModel model) =>
    guard(context, () async {
      final api = model.clients.preferencesModelConfigManager;
      final l = context.l10n;
      final all = await api.getProviderProfiles();
      if (!context.mounted) return;
      var id = await osSheet<String>(
        context,
        l.settingsModelProvidersSection,
        (ctx) => Column(
          children: [
            MiuixTextButton(
              l.settingsModelAddProvider,
              onPressed: () => Navigator.pop(ctx, ''),
            ),
            for (final p in all)
              MiuixArrowPreference(
                title: p.name,
                summary: p.providerTypeId,
                onClick: () => Navigator.pop(ctx, p.id),
              ),
          ],
        ),
      );
      if (!context.mounted || id == null) return;
      if (id.isEmpty) {
        final entries = await api.getProviderCatalogEntries();
        if (!context.mounted) return;
        final entry = await osSheet<core.ProviderCatalogEntry>(
          context,
          l.settingsModelProviderType,
          (ctx) => Column(
            children: [
              for (final e in entries)
                MiuixBasicComponent(
                  title: e.displayName,
                  onClick: () => Navigator.pop(ctx, e),
                ),
            ],
          ),
        );
        if (!context.mounted || entry == null) return;
        final name = await editValue(
          context,
          l.speechProviderName,
          initial: entry.displayName,
        );
        if (!context.mounted || name == null) return;
        final endpoint = await editValue(
          context,
          l.settingsModelApiEndpoint,
          initial: entry.defaultEndpoint,
        );
        if (endpoint == null) return;
        id = await api.createProvider(
          name: name,
          providerTypeId: entry.providerTypeId,
          endpoint: endpoint,
        );
      }
      if (context.mounted) {
        await manage(context, model, id);
      }
    });

Future<void> manage(
  BuildContext context,
  ChatViewModel model,
  String id,
) => guard(context, () async {
  final api = model.clients.preferencesModelConfigManager;
  final l = context.l10n;
  final provider = await api.getProviderProfile(providerId: id);
  if (!context.mounted) return;
  final action = await osSheet<String>(
    context,
    provider.name,
    (ctx) => Column(
      children: [
        MiuixBasicComponent(
          title: l.speechProviderName,
          summary: provider.name,
          onClick: () => Navigator.pop(ctx, 'rename'),
        ),
        MiuixBasicComponent(
          title: l.settingsModelApiEndpoint,
          summary: provider.endpoint,
          onClick: () => Navigator.pop(ctx, 'endpoint'),
        ),
        MiuixBasicComponent(
          title: l.settingsModelApiKey,
          summary: l.settingsModelApiKeyPoolCount(
            provider.apiKeyPool.isEmpty && provider.apiKey.isNotEmpty
                ? 1
                : provider.apiKeyPool.length,
          ),
          onClick: () => Navigator.pop(ctx, 'key'),
        ),
        MiuixBasicComponent(
          title: l.settingsModelAddModel,
          onClick: () => Navigator.pop(ctx, 'add'),
        ),
        MiuixBasicComponent(
          title: l.settingsModelSyncModels,
          onClick: () => Navigator.pop(ctx, 'sync'),
        ),
        for (final m in provider.models)
          MiuixBasicComponent(
            title: m.id,
            summary: m.custom ? l.settingsModelCustomModel : null,
            onClick: () => Navigator.pop(ctx, 'model:${m.id}'),
          ),
        MiuixBasicComponent(
          title: l.settingsModelDeleteProviderConfirmAction,
          onClick: () => Navigator.pop(ctx, 'delete'),
        ),
      ],
    ),
  );
  if (!context.mounted || action == null) return;
  if (action == 'add') {
    final name = await editValue(context, l.settingsModelModelId);
    if (name != null) {
      await api.createProviderModel(providerId: id, modelId: name);
    }
  } else if (action == 'sync') {
    await api.syncProviderModels(providerId: id);
  } else if (action == 'key') {
    final value = await editValue(context, l.settingsModelApiKey, secret: true);
    if (value != null) {
      await api.addProviderAccount(providerId: id, apiKey: value);
    }
  } else if (action == 'delete') {
    if (await confirmAction(
      context,
      l.settingsModelDeleteProviderConfirm(
        provider.name,
        provider.models.length,
      ),
      l.settingsModelDeleteProviderConfirmAction,
    )) {
      await api.deleteProvider(providerId: id);
    }
  } else if (action == 'endpoint' || action == 'rename') {
    final rename = action == 'rename';
    final value = await editValue(
      context,
      rename ? l.speechProviderName : l.settingsModelApiEndpoint,
      initial: rename ? provider.name : provider.endpoint,
    );
    if (value != null) {
      await api.updateProviderProfile(
        provider: core.ProviderProfile.fromJson({
          ...provider.toJson(),
          if (rename) 'name': value else 'endpoint': value,
        }),
      );
    }
  } else if (action.startsWith('model:')) {
    final modelId = action.substring(6);
    await model.clients.preferencesFunctionalConfigManager.setModelForFunction(
      functionType: core.FunctionType.chat,
      providerId: id,
      modelId: modelId,
    );
  }
});
