// ignore_for_file: file_names

/// Labels a notice with its source identity, never the selected conversation.
String chatToastMessage(
  String message, {
  required String? chatId,
  required String fallbackProjectName,
  String? projectName,
  String? groupName,
  String? chatTitle,
}) {
  final sourceId = _label(chatId);
  if (sourceId == null) return message;

  final group = _label(groupName);
  final prefix = [
    _label(projectName) ?? fallbackProjectName,
    if (group != null) group,
    _label(chatTitle) ?? sourceId,
  ].join('/');
  return message.startsWith('$prefix\n') ? message : '$prefix\n$message';
}

String? _label(String? value) {
  final trimmed = value?.trim();
  return trimmed == null || trimmed.isEmpty ? null : trimmed;
}
