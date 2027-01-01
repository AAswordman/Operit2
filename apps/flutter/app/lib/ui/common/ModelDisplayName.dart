// ignore_for_file: file_names

import '../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;

final _wordInitial = RegExp(r'(^|\s)(\S)');
final _gptWord = RegExp(r'\bgpt\b', caseSensitive: false);
final _numericSequence = RegExp(r'(?<![\w.])\d+(?:-\d+)+(?![\w.])');

/// Returns the local part used for the display title and family grouping.
String modelIdName(String modelId) =>
    modelId.substring(modelId.lastIndexOf('/') + 1);

/// Returns the full namespace unless the provider already labels it explicitly.
String? modelIdPrefix(String modelId, {String? listedName}) {
  final slash = modelId.lastIndexOf('/');
  if (slash <= 0) return null;
  final prefix = modelId.substring(0, slash).trim();
  if (prefix.isEmpty) return null;
  final label = listedModelName(listedName, modelId)?.toLowerCase();
  final key = prefix.toLowerCase();
  if (label != null &&
      (label.startsWith('$key:') || label.startsWith('$key/'))) {
    return null;
  }
  return prefix;
}

/// Formats a model ID for UI labels without changing its stored identity.
String formatModelDisplayName(String modelId) {
  final name = modelIdName(modelId)
      .replaceAllMapped(_numericSequence, (match) {
        final parts = match[0]!.split('-');
        return parts.every((part) => part.length <= 2)
            ? parts.join('.')
            : match[0]!;
      })
      .replaceAll('-', ' ')
      .replaceAll(_gptWord, 'GPT');
  return name.replaceAllMapped(
    _wordInitial,
    (match) => '${match[1]}${match[2]!.toUpperCase()}',
  );
}

/// The name a provider's own model list gave a model, when it is a name: not blank and
/// not just the id repeated. ToolPkg providers' keys are slots (`qmodel_38max`) while the
/// name they return is what their users read (`Qwen3.8-Max`); Core keeps it as
/// `ModelListedSpec.name`.
String? listedModelName(String? name, String modelId) {
  final trimmed = name?.trim() ?? '';
  if (trimmed.isEmpty || trimmed == modelId) return null;
  return trimmed;
}

/// Formats a model for a label: the name the provider's list gave it (`listedName`), else
/// the formatted id.
String modelDisplayName(String modelId, {String? listedName}) {
  return listedModelName(listedName, modelId) ??
      formatModelDisplayName(modelId);
}

/// The name the provider's list gave a configured model, by provider and model id, from
/// the summaries the model settings list.
String? listedNameInSummaries(
  Iterable<core_proxy.ProviderModelSummary> summaries, {
  required String providerId,
  required String modelId,
}) {
  for (final summary in summaries) {
    if (summary.providerId == providerId && summary.modelId == modelId) {
      return listedModelName(summary.listedName, modelId);
    }
  }
  return null;
}

/// The name the provider's list gave a configured model, by provider and model id, from
/// the provider profiles (each model's `listed` spec).
String? listedNameInProfiles(
  Iterable<core_proxy.ProviderProfile> profiles, {
  required String providerId,
  required String modelId,
}) {
  for (final provider in profiles) {
    if (provider.id != providerId) continue;
    for (final model in provider.models) {
      if (model.id == modelId) {
        return listedModelName(model.listed?.name, modelId);
      }
    }
  }
  return null;
}
