// ignore_for_file: file_names

part of 'MossScheduleDialog.dart';

typedef _ExternalAgent = ({
  String nodeId,
  String id,
  String name,
  String origin,
  String version,
});

String? _externalId(_Task task) {
  final id = task['externalAgent'];
  return id is String && id.trim().isNotEmpty ? id : null;
}

bool _matchesExternalReview(String id, Map operation) {
  final origin = operation['origin'];
  if (origin is! String || origin.trim().isEmpty) return false;
  final name = operation['name'];
  final parameters = operation['parameters'];
  if (parameters is! Map) return false;
  final message = parameters['message'];
  if (name == 'a2a.$id:send_message') {
    return message is String && message.trim().isNotEmpty;
  }
  return message == null &&
      (name == 'a2a.$id:get_task' || name == 'a2a.$id:cancel_task');
}

List<_ExternalAgent>? _connections(String nodeId, Object? response) {
  if (response is! Map || response['agents'] is! List) return null;
  final agents = <_ExternalAgent>[];
  final ids = <String>{};
  for (final item in response['agents'] as List) {
    if (item case {
      'id': final String id,
      'name': final String name,
      'origin': final String origin,
      'version': final String version,
    } when [id, name, origin, version].every((s) => s.trim().isNotEmpty) &&
        ids.add(id)) {
      agents.add((
        nodeId: nodeId,
        id: id,
        name: name,
        origin: origin,
        version: version,
      ));
    } else {
      return null;
    }
  }
  return agents;
}

extension _ExternalTaskViews on _MossScheduleDialogState {
  String _externalSource(String id) =>
      _text('外部 Agent · $id', 'External agent · $id', 'Agent externe · $id');

  String get _outboundText =>
      _text('将发送的任务文本', 'Text to send', 'Texte à envoyer');

  String _externalNode(String node) => '${_deviceName(node)} · $node';

  Widget _externalEditor(String node) {
    final agent = _externalAgent;
    final draft = _draftId;
    final available =
        !_busy &&
        _devices.any(
          (d) =>
              d['nodeId'] == node &&
              d['online'] == true &&
              d['canExecute'] == true,
        );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (agent == null)
          Text(_text('执行器 · MOSS', 'Executor · MOSS', 'Exécuteur · MOSS')),
        OutlinedButton(
          onPressed: !available
              ? null
              : () async {
                  FocusScope.of(context).unfocus();
                  final choice = await _pickExternal(node);
                  if (choice != null &&
                      mounted &&
                      draft == _draftId &&
                      _immediate &&
                      node == (_selectedDevice ?? _worker?.activeNodeId)) {
                    _selectExternal(choice);
                  }
                },
          child: Text(
            _text(
              '选择外部 Agent',
              'Choose external agent',
              'Choisir un agent externe',
            ),
          ),
        ),
        if (agent != null) ...[
          Text(_externalNode(agent.nodeId), key: _externalPreview),
          Text(_externalSource(agent.id)),
          Text(agent.name),
          SelectableText(agent.origin),
          TextButton(
            onPressed: _busy ? null : () => _selectExternal(null),
            child: Text(_text('改用 MOSS', 'Use MOSS', 'Utiliser MOSS')),
          ),
          Text(
            _text(
              '只发任务文本，运行前须在任务面板核对授权',
              'Only the task text will be sent. Review authorization in the task panel before execution.',
              'Seul le texte sera envoyé. Vérifiez l’autorisation dans le panneau des tâches avant l’exécution.',
            ),
            style: Theme.of(context).textTheme.titleSmall,
          ),
          Text(_outboundText),
          ValueListenableBuilder<TextEditingValue>(
            valueListenable: _instruction,
            builder: (_, value, _) => SelectableText(value.text.trim()),
          ),
        ],
      ],
    );
  }

  Future<_ExternalAgent?> _pickExternal(String node) {
    // One request per tap. Rebuilds and dismissed dialogs never refresh the list.
    late final request =
        widget.clients.chatRuntimeHolderMain.manageMossSchedules(
          targetNodeId: node,
          command: const {'kind': 'external_agents'},
        );
    return _taskPrompt<_ExternalAgent>(
      context: context,
      builder: (dialog) => MemoryDialog(
        title: Text(_externalNode(node)),
        content: SizedBox(
          width: 400,
          child: FutureBuilder<Object?>(
            future: request,
            builder: (context, snapshot) {
              if (snapshot.connectionState != ConnectionState.done) {
                return const LinearProgressIndicator();
              }
              if (snapshot.error case final error?) return _errorNotice(error);
              final agents = _connections(node, snapshot.data);
              if (agents == null) {
                return Text(
                  _text(
                    '连接信息无效，请在执行设备上核对。',
                    'Invalid connections. Check the execution device.',
                    'Connexions invalides. Vérifiez l’appareil d’exécution.',
                  ),
                );
              }
              if (agents.isEmpty) {
                return Text(
                  _text(
                    '此设备没有可用的外部 Agent。',
                    'No external agents available on this device.',
                    'Aucun agent externe disponible sur cet appareil.',
                  ),
                );
              }
              return Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                mainAxisSize: MainAxisSize.min,
                children: [
                  for (final agent in agents)
                    TextButton(
                      onPressed: () => Navigator.pop(dialog, agent),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(agent.name),
                          Text(agent.id),
                          Text(agent.origin),
                        ],
                      ),
                    ),
                ],
              );
            },
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(dialog),
            child: Text(AppLocalizations.of(dialog)!.cancel),
          ),
        ],
      ),
    );
  }

  Widget _externalReview(String id, Map operation) {
    // Show the worker's exact operation, never the draft or a new discovery.
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(_externalSource(id)),
        SelectableText(operation['name'] as String),
        Text(_text('服务来源', 'Origin', 'Origine')),
        SelectableText(operation['origin'] as String),
        if (operation['parameters']['message'] case final String message) ...[
          const SizedBox(height: 8),
          Text(_outboundText),
          SelectableText(message),
        ],
      ],
    );
  }
}
