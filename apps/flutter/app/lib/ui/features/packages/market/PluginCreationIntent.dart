// ignore_for_file: file_names

import '../../../../l10n/AppLocalization.dart';

sealed class PluginCreationIntent {
  /// Stores the requested plugin development requirement.
  const PluginCreationIntent({required this.requirement});

  final String requirement;

  /// Builds the chat draft for the requested plugin development task.
  String toPrompt();
}

class FreshPluginCreationIntent extends PluginCreationIntent {
  /// Creates a request to develop a new plugin with a stable identity.
  const FreshPluginCreationIntent({required super.requirement});

  /// Builds a creation draft using the current bundled development workflow.
  @override
  String toPrompt() {
    final l10n = AppLocalizationContext.current;
    return _buildCreationPrompt(
      l10n: l10n,
      taskLine: l10n.pluginCreationTaskFresh,
      packageRuleLine: l10n.pluginCreationRuleFresh,
      requirement: requirement,
    );
  }
}

class ContinuePluginCreationIntent extends PluginCreationIntent {
  /// Creates a request to continue development of an existing plugin.
  const ContinuePluginCreationIntent({
    required this.runtimePackageId,
    required super.requirement,
  });

  final String runtimePackageId;

  /// Builds a creation draft using the current bundled development workflow.
  @override
  String toPrompt() {
    final l10n = AppLocalizationContext.current;
    return _buildCreationPrompt(
      l10n: l10n,
      taskLine: l10n.pluginCreationTaskContinue(runtimePackageId),
      packageRuleLine: l10n.pluginCreationRuleKeepIdentity(runtimePackageId),
      requirement: requirement,
    );
  }
}

class MergePluginCreationIntent extends PluginCreationIntent {
  /// Creates a request to merge changes into an existing plugin project.
  const MergePluginCreationIntent({
    required this.runtimePackageId,
    required super.requirement,
  });

  final String runtimePackageId;

  /// Builds a creation draft using the current bundled development workflow.
  @override
  String toPrompt() {
    final l10n = AppLocalizationContext.current;
    return _buildCreationPrompt(
      l10n: l10n,
      taskLine: l10n.pluginCreationTaskMerge(runtimePackageId),
      packageRuleLine: l10n.pluginCreationRuleKeepIdentity(runtimePackageId),
      requirement: requirement,
    );
  }
}

/// Builds a host-aware development prompt without assuming platform paths.
String _buildCreationPrompt({
  required AppLocalizations l10n,
  required String taskLine,
  required String packageRuleLine,
  required String requirement,
}) {
  return <String>[
    taskLine,
    l10n.pluginCreationStepWorkflow,
    l10n.pluginCreationStepEditorTool,
    l10n.pluginCreationStepSkillDir,
    l10n.pluginCreationStepReferencePlugins,
    packageRuleLine,
    l10n.pluginCreationStepApiVersion,
    l10n.pluginCreationStepCrossPlatform,
    l10n.pluginCreationStepSourceLayout,
    l10n.pluginCreationStepTypeScriptBuild,
    l10n.pluginCreationStepPackaging,
    l10n.pluginCreationStepInstallTest,
    l10n.pluginCreationStepDelivery,
    l10n.pluginCreationRequirementLabel,
    requirement.trim(),
  ].join('\n');
}
