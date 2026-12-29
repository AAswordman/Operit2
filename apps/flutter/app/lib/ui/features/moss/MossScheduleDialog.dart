// ignore_for_file: file_names

import 'dart:async';
import 'dart:convert';

import 'package:collection/collection.dart';
import 'package:flutter/foundation.dart' show listEquals, mapEquals;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey;

import '../../../core/link/CoreLinkProtocol.dart' show CoreLinkError;
import '../../../core/link/CoreLinkRequestId.dart';
import '../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../core/proxy/generated/CoreProxyModels.g.dart';
import '../../../l10n/generated/app_localizations.dart';
import 'MossAskPanel.dart';
import 'MossBrowser.dart';
import 'MossConversation.dart';
import 'MossDeployment.dart';
import 'MossExecutionPolicy.dart';
import 'MossNodeSettings.dart';
import 'MossMemoryControls.dart';
import 'MossPress.dart';
import 'MossReceiptLink.dart';
import 'MossTaskGlyph.dart';
import 'MossTaskReceipt.dart' show MossActivityFeed;
import 'MossTimeline.dart';

part 'MossExternalTask.dart';
part 'MossTaskTimeline.dart';

typedef _Task = Map<String, Object?>;
typedef MossTaskOccurrence = ({String worker, String id, int dueAt});
typedef _TaskKey = ({String worker, String id, int? dueAt});

Future<T?> _taskPrompt<T>({
  required BuildContext context,
  required WidgetBuilder builder,
}) => showDialog<T>(
  context: context,
  barrierColor: const Color(0xb8020b19),
  builder: (dialog) => Theme(
    data: mossNightTheme(dialog),
    child: Builder(builder: builder),
  ),
);

_TaskKey _key(_Task task) => (
  worker: task['worker'] as String,
  id: task['id'] as String,
  dueAt: task['dueAt'] as int?,
);

String mossScheduleLabel(BuildContext context) =>
    switch (Localizations.localeOf(context).languageCode) {
      'zh' => '后台与定时任务',
      'fr' => 'Tâches',
      _ => 'Background tasks',
    };

Future<void> openMossScheduleDialog(
  BuildContext context, {
  required GeneratedCoreProxyClients clients,
  String? instruction,
  MossTaskOccurrence? initialTask,
}) => Navigator.of(context, rootNavigator: true).push<void>(
  PageRouteBuilder<void>(
    opaque: initialTask == null,
    barrierDismissible: initialTask != null,
    barrierColor: initialTask == null ? null : const Color(0x40050910),
    barrierLabel: MaterialLocalizations.of(context).modalBarrierDismissLabel,
    transitionDuration: MediaQuery.disableAnimationsOf(context)
        ? Duration.zero
        : const Duration(milliseconds: 180),
    pageBuilder: (_, _, _) => MossScheduleDialog(
      clients: clients,
      instruction: instruction,
      initialTask: initialTask,
    ),
    transitionsBuilder: (context, animation, _, child) {
      final ease = animation.drive(CurveTween(curve: Curves.easeOutCubic));
      final fade = FadeTransition(opacity: ease, child: child);
      if (initialTask == null) return fade;
      return SlideTransition(
        position: Tween(
          begin: MediaQuery.sizeOf(context).width >= 720
              ? const Offset(.035, 0)
              : const Offset(0, .04),
          end: Offset.zero,
        ).animate(ease),
        child: fade,
      );
    },
  ),
);

/// Both task surfaces must use the same immutable occurrence and version.
String? mossAnswerRevision(Map task) {
  final revision = task['revision'];
  return task['status'] == 'completed' &&
          task['hasFullAnswer'] == true &&
          task['dueAt'] is int &&
          revision is String &&
          revision.trim().isNotEmpty
      ? revision
      : null;
}

Future<void> showMossTaskAnswer(
  BuildContext context, {
  required GeneratedCoreProxyClients clients,
  required String worker,
  required String id,
  required int dueAt,
  required String revision,
  required Listenable changes,
  required bool Function() isCurrent,
}) {
  final lang = Localizations.localeOf(context).languageCode;
  String t(String zh, String en, String fr) => switch (lang) {
    'zh' => zh,
    'fr' => fr,
    _ => en,
  };
  if (!isCurrent()) {
    return Future<void>.value();
  }
  // One read per dialog. Rebuilding on a new snapshot cannot refetch a
  // different revision or show a late response from a superseded run.
  late final answer = clients.chatRuntimeHolderMain.manageMossSchedules(
    targetNodeId: worker,
    command: {
      'kind': 'full_answer',
      'id': id,
      'dueAt': dueAt,
      'revision': revision,
    },
  );
  return _taskPrompt<void>(
    context: context,
    builder: (context) => MemoryDialog(
      title: Text(t('完整答复', 'Full answer', 'Réponse complète')),
      content: SizedBox(
        width: 610,
        child: ListenableBuilder(
          listenable: changes,
          builder: (context, _) {
            if (!isCurrent()) {
              return Text(
                t(
                  '任务快照已变化或不可用，请返回卡片核对。',
                  'The task snapshot changed or is unavailable. Check the card.',
                  'Instantané modifié ou indisponible. Vérifiez la carte.',
                ),
              );
            }
            return FutureBuilder<Object?>(
              future: answer,
              builder: (context, response) {
                if (response.connectionState != ConnectionState.done) {
                  return const LinearProgressIndicator();
                }
                if (response.hasError) {
                  final error = response.error;
                  if (error is CoreLinkError &&
                      error.message.trim().isNotEmpty) {
                    return Text(error.message);
                  }
                  return Text(
                    t(
                      '无法从执行设备读取完整答复。',
                      'Could not read the full answer from the worker.',
                      'Impossible de lire la réponse sur l’appareil exécutant.',
                    ),
                  );
                }
                if (response.data case {
                  'text': final String text,
                } when text.trim().isNotEmpty) {
                  return SelectableText(text);
                }
                return Text(
                  t(
                    '执行设备未返回有效的完整答复。',
                    'The worker returned no valid answer.',
                    'Aucune réponse valide reçue.',
                  ),
                );
              },
            );
          },
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: Text(MaterialLocalizations.of(context).closeButtonLabel),
        ),
      ],
    ),
  );
}

class MossScheduleDialog extends StatefulWidget {
  const MossScheduleDialog({
    super.key,
    required this.clients,
    this.instruction,
    this.initialTask,
  });

  final GeneratedCoreProxyClients clients;
  final String? instruction;
  final MossTaskOccurrence? initialTask;

  @override
  State<MossScheduleDialog> createState() => _MossScheduleDialogState();
}

class _MossScheduleDialogState extends State<MossScheduleDialog> {
  final _form = GlobalKey<FormState>();
  final _externalPreview = GlobalKey();
  final _title = TextEditingController();
  final _instruction = TextEditingController();
  final _interval = TextEditingController();
  List<_Task> _tasks = const [];
  final _cells = <_TaskKey, ValueNotifier<_Task?>>{};
  List<_TaskKey> _order = const [];
  MossTaskOccurrence? _focus;
  BindingRouteStatus? _worker;
  List<Map<String, Object?>> _devices = const [];
  String? _selectedDevice;
  bool _externalOpen = false;
  _ExternalAgent? _externalAgent;
  final _liveDevices = <String>{};
  String? _draftId;
  DateTime _firstRun = DateTime.now().add(const Duration(minutes: 10));
  Object? _error;
  String? _refreshError;
  bool _busy = false;
  bool _immediate = false;
  Timer? _refresh;
  int _requestId = 0;
  int _filter = 0;
  bool _showDevices = false;
  final _expanded = <_TaskKey>{};
  final _milestones = <_TaskKey>{};
  final _scroll = ScrollController();
  final _editorScroll = ScrollController();
  void _change(VoidCallback update) => setState(update);

  @override
  void initState() {
    super.initState();
    _focus = widget.initialTask;
    if (_focus case final run?) _liveDevices.add(run.worker);
    final instruction = widget.instruction;
    if (instruction != null) {
      _draftId = nextCoreLinkRequestId(prefix: 'moss-task');
      _instruction.text = instruction;
      _title.text = String.fromCharCodes(
        instruction.trim().split('\n').first.runes.take(60),
      );
    }
    _request(const {'kind': 'list'});
  }

  @override
  void dispose() {
    _refresh?.cancel();
    _scroll.dispose();
    _editorScroll.dispose();
    for (final cell in _cells.values) {
      cell.dispose();
    }
    _title.dispose();
    _instruction.dispose();
    _interval.dispose();
    super.dispose();
  }

  String _text(String zh, String en, String fr) =>
      switch (Localizations.localeOf(context).languageCode) {
        'zh' => zh,
        'fr' => fr,
        _ => en,
      };

  void _scheduleRefresh() {
    _refresh?.cancel();
    if (!mounted || _draftId != null || _busy) return;
    final active = _tasks.any(_inFlight);
    final next = _tasks
        .where((task) => task['enabled'] == true)
        .map((task) => task['nextRunAt'])
        .whereType<int>();
    if (!active && next.isEmpty && _worker?.ownerReachable != false) return;
    final delay = active ? 2 : 8;
    _refresh = Timer(Duration(seconds: delay), () {
      if (mounted && !_busy && _draftId == null) {
        _request(const {'kind': 'list'}, silent: true);
      }
    });
  }

  Future<void> _request(
    Map<String, Object?> command, {
    String? device,
    bool closeEditor = false,
    bool silent = false,
  }) async {
    if (_busy && command['kind'] != 'list') return;
    _refresh?.cancel();
    final requestId = ++_requestId;
    if (!silent) {
      setState(() {
        _busy = true;
        _error = null;
        _refreshError = null;
      });
    }
    try {
      final route = await widget.clients.serverCoreNodeRouter
          .bindingRouteStatus(key: mossConversationId);
      if (!mounted || requestId != _requestId) return;
      final local = route.activeNodeId;
      final client = widget.clients.chatRuntimeHolderMain;
      if (command['kind'] == 'list') {
        final overview =
            await client.manageMossSchedules(
                  targetNodeId: local,
                  command: const {'kind': 'overview'},
                )
                as Map;
        if (!mounted || requestId != _requestId) return;
        final devices = _devicesById(overview['devices']);
        final rows = _rows(overview['tasks']);
        final reachable = {
          for (final device in devices)
            if (device['online'] == true && device['canExecute'] == true)
              device['nodeId'] as String,
        };
        final targets = <String>{
          for (final row in rows)
            if (row['snapshot'] == true && row['online'] == true &&
                (!silent || _inFlight(row) || row['worker'] == _focus?.worker))
              row['worker'] as String,
          if (!route.ownerIsLocal &&
              route.ownerReachable &&
              !silent &&
              reachable.contains(route.ownerNodeId))
            route.ownerNodeId,
          for (final task in rows)
            if (task['plan'] == true && _inFlight(task))
              for (final step in (task['steps'] as List).whereType<Map>())
                if (step['status'] != 'pending' &&
                    reachable.contains(step['worker']))
                  step['worker'] as String,
          for (final id in _liveDevices.intersection(reachable))
            if (!silent || id == _focus?.worker ||
                _tasks.any((t) => t['worker'] == id && _inFlight(t))) id,
        }..remove(local);
        final focus = _focus;
        if (focus != null) targets.retainWhere((id) => id == focus.worker);

        // A receipt may arrive before its snapshot. Wait for the worker before
        // reporting it missing, and keep live rows during periodic refreshes.
        if (targets.isEmpty ||
            (!silent &&
                (focus == null || rows.any((row) => _key(row) == focus)))) {
          _publish(route, devices, rows, null);
        }
        if (targets.isEmpty) return;
        final live = <String, List<_Task>>{};
        final errors = <String, Object>{};
        List<_Task> mergedRows() => [
          for (final row in rows)
            if (!live.containsKey(row['worker'])) row,
          for (final id in targets)
            if (live[id] case final tasks?) ...tasks,
        ];
        await Future.wait(
          targets.map((id) async {
            try {
              final reply = await client
                  .manageMossSchedules(
                    targetNodeId: id,
                    command: const {'kind': 'list'},
                  )
                  .timeout(const Duration(seconds: 12));
              live[id] = _workerRows(id, reply);
              if (mounted && requestId == _requestId && live.length < targets.length) {
                _publish(route, devices, mergedRows(), null);
              }
            } catch (error) {
              errors[id] = error;
            }
          }),
        );
        if (!mounted || requestId != _requestId) return;
        // Each live list is the worker's complete current view, including
        // deletions. Merge in target order, independent of network timing.
        final merged = mergedRows();
        final failures = [
          for (final id in targets)
            if (errors[id] case final error?)
              '${_deviceName(id, devices)} · ${_errorMessage(error)}',
        ];
        _publish(
          route,
          devices,
          merged,
          failures.isEmpty ? null : failures.join('\n'),
        );
        return;
      }
      final target =
          device ?? (command['kind'] == 'create' ? route.ownerNodeId : local);
      if (target != local &&
          (command['kind'] == 'create' || command['kind'] == 'run_now')) {
        final deployment = await MossDeployment.inspect(widget.clients, local);
        if (!mounted || requestId != _requestId) return;
        if (!deployment.selected.contains(target)) {
          throw StateError(
            _text(
              '这台设备未加入协作。请在 MOSS 菜单的「协作设备」中选择它。',
              'Select this device in the MOSS menu under Devices for MOSS.',
              'Sélectionnez cet appareil dans le menu Appareils de MOSS.',
            ),
          );
        }
      }
      if (target == route.ownerNodeId && !route.ownerReachable) {
        throw StateError(
          _text(
            '定时设备离线',
            'Schedule device offline',
            'Appareil de planification hors ligne',
          ),
        );
      }
      if (target != local && const {'create', 'resume', 'revise'}.contains(command['kind'])) {
        final binding = await client.chatModelBinding(chatId: mossConversationId);
        if (!mounted || requestId != _requestId) return;
        command = {...command, 'chatModel': {
          'providerId': binding.providerId, 'modelId': binding.modelId,
        }};
      }
      final reply = await client.manageMossSchedules(
        targetNodeId: target,
        command: command,
      );
      if (!mounted || requestId != _requestId) return;
      if (closeEditor && widget.instruction != null) {
        Navigator.pop(context);
        return;
      }
      final tasks = _workerRows(target, reply);
      setState(() {
        _worker = route;
        _reconcile([
          for (final task in _tasks)
            if (task['worker'] != target) task,
          ...tasks,
        ]);
        if (target != local) _liveDevices.add(target);
        if (closeEditor) {
          _filter = 0;
          _draftId = null;
          _externalAgent = null;
        }
      });
    } catch (error) {
      if (!mounted || requestId != _requestId) return;
      if (silent) {
        final message = _errorMessage(error);
        if (_refreshError != message) {
          setState(() => _refreshError = message);
        }
      } else {
        setState(() => _error = error);
      }
    } finally {
      if (mounted && requestId == _requestId) {
        if (!silent && _busy) setState(() => _busy = false);
        _scheduleRefresh();
      }
    }
  }

  List<Map<String, Object?>> _rows(Object? value) => (value as List)
      .map((item) => Map<String, Object?>.from(item as Map))
      .toList();

  List<_Task> _workerRows(String worker, Object? value) => [
    for (final row in _rows(value)) {...row, 'worker': worker},
  ];

  List<_Task> _devicesById(Object? value) => {
    for (final row in _rows(value)) row['nodeId'] as String: row,
  }.values.toList();

  /// Preserve each mounted row across refreshes. Only insertion, removal,
  /// ordering or shared controls require a rebuild of the surrounding dialog.
  bool _reconcile(List<_Task> incoming) {
    final indexed = <_TaskKey, _Task>{};
    for (final task in incoming) {
      final key = _key(task);
      final seen = indexed[key];
      if (seen != null) {
        if (seen['snapshot'] != true && task['snapshot'] == true) continue;
        final before = seen['updatedAt'];
        final after = task['updatedAt'];
        if ((seen['snapshot'] == true) == (task['snapshot'] == true) &&
            before is int &&
            after is int &&
            before > after) {
          continue;
        }
      }
      indexed[key] = task;
    }
    final before = _tasks.map(_lane).toList();
    final days = _tasks.map(_day).toList();
    _tasks = indexed.values.sorted((a, b) {
      final stamp = (_stamp(b) ?? 0).compareTo(_stamp(a) ?? 0);
      if (stamp != 0) return stamp;
      final node = (a['worker'] as String).compareTo(b['worker'] as String);
      return node != 0
          ? node
          : (a['id'] as String).compareTo(b['id'] as String);
    });
    final order = _tasks.map(_key).toList();
    _expanded.retainAll(indexed.keys.toSet());
    _milestones.retainAll(indexed.keys.toSet());
    for (final key in _cells.keys.toSet().difference(indexed.keys.toSet())) {
      final removed = _cells.remove(key)!;
      removed.value = null;
      removed.dispose();
    }
    for (final entry in indexed.entries) {
      final cell = _cells.putIfAbsent(
        entry.key,
        () => ValueNotifier<_Task?>(entry.value),
      );
      if (!const DeepCollectionEquality().equals(cell.value, entry.value)) {
        cell.value = entry.value;
      }
    }
    if (listEquals(order, _order) &&
        const DeepCollectionEquality().equals(
          before,
          _tasks.map(_lane).toList(),
        ) &&
        listEquals(days, _tasks.map(_day).toList())) {
      return false;
    }
    _order = order;
    return true;
  }

  void _publish(
    BindingRouteStatus route,
    List<_Task> devices,
    List<_Task> tasks,
    String? refreshError,
  ) {
    final reordered = _reconcile(tasks);
    if (!reordered &&
        !_busy &&
        _refreshError == refreshError &&
        mapEquals(_worker?.toJson(), route.toJson()) &&
        const DeepCollectionEquality().equals(_devices, devices)) {
      return;
    }
    setState(() {
      _worker = route;
      _devices = devices;
      _busy = false;
      _refreshError = refreshError;
    });
  }

  String _deviceLabel(String label, String id, Iterable<String> namesakes) {
    final others = namesakes.where((other) => other != id).toList();
    if (others.isEmpty) return label;
    var start = id.length > 4 ? id.length - 4 : 0;
    while (start > 0 &&
        others.any((other) => other.endsWith(id.substring(start)))) {
      start--;
    }
    return '$label · ${id.substring(start)}';
  }

  String _deviceName(String id, [List<_Task>? devices]) {
    final rows = devices ?? _devices;
    for (final device in rows) {
      if (device['nodeId'] != id) continue;
      final label = device['local'] == true
          ? _text('本机', 'This device', 'Cet appareil')
          : '${device['name']} · ${device['platform']}';
      return _deviceLabel(label, id, [
        for (final row in rows)
          if (row['name'] == device['name']) row['nodeId'] as String,
      ]);
    }
    return id;
  }

  Future<void> _chooseWorker() async {
    final worker = _worker;
    if (_busy || worker == null) return;
    _refresh?.cancel();
    _requestId++;
    setState(() => _busy = true);
    try {
      final service = widget.clients.serverRuntimeRemoteLinkService;
      final space = await service.deviceSpaceSnapshot();
      if (!mounted) return;
      final devices = space.topology.devices
          .where(
            (device) =>
                space.space.members.contains(device.deviceId) &&
                _devices.any((entry) => entry['nodeId'] == device.deviceId) &&
                (device.coreVersion != null ||
                    device.deviceId == space.topology.currentDeviceId),
          )
          .toList();
      final target = await _taskPrompt<String>(
        context: context,
        builder: (dialogContext) => MemoryDialog(
          title: Text(
            _text('后台执行设备', 'Background device', 'Appareil en arrière-plan'),
          ),
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(24, 0, 24, 12),
              child: Text(
                _text(
                  '这台设备负责定时任务和记忆整理。切换前请停用定时计划并结束本次定时执行。即时任务默认在本机运行。',
                  'This device runs schedules and reviews memory. Disable schedules and finish scheduled runs before switching. Immediate tasks start locally.',
                  'Cet appareil gère les horaires et la mémoire. Désactivez les horaires avant de changer. Les tâches immédiates démarrent ici.',
                ),
              ),
            ),
            for (final device in devices)
              ListTile(
                title: Text(
                  _deviceLabel(device.deviceName, device.deviceId, [
                    for (final other in devices)
                      if (other.deviceName == device.deviceName) other.deviceId,
                  ]),
                ),
                subtitle: Text(device.platform),
                trailing: device.deviceId == worker.ownerNodeId
                    ? const Icon(Icons.check)
                    : null,
                enabled: device.online && device.deviceId != worker.ownerNodeId,
                onTap: () => Navigator.pop(dialogContext, device.deviceId),
              ),
          ],
        ),
      );
      if (!mounted || target == null) return;
      final result = await service.changeChatExecutionDevice(
        chatId: mossConversationId,
        targetNodeId: target,
      );
      if (!mounted) return;
      _worker = result;
      _reconcile(const []);
      await _request(const {'kind': 'list'});
    } catch (error) {
      if (mounted) setState(() => _error = error);
    } finally {
      if (mounted) {
        setState(() => _busy = false);
        _scheduleRefresh();
      }
    }
  }

  Widget _workerTile(BindingRouteStatus worker) {
    final local = worker.ownerIsLocal;
    final name = local
        ? _text('本机', 'This device', 'Cet appareil')
        : worker.ownerPlatform;
    return MemoryOption(
      leading: const Icon(Icons.schedule_rounded, color: mossGold),
      title: Text(
        _text(
          '定时与记忆整理 · $name',
          'Schedules and memory · $name',
          'Horaires et mémoire · $name',
        ),
      ),
      subtitle: Text(
        local
            ? _text(
                '本机运行时执行，系统挂起应用可能导致延迟。',
                'Suspending this app may delay scheduled runs.',
                'La suspension peut retarder les tâches.',
              )
            : worker.ownerNodeId,
        maxLines: 2,
        overflow: TextOverflow.ellipsis,
      ),
      trailing: const Icon(Icons.chevron_right_rounded),
      onTap: _busy || !worker.ownerReachable ? null : _chooseWorker,
    );
  }

  Widget _executionDevices() {
    final compact =
        MediaQuery.sizeOf(context).width < 510 ||
        MediaQuery.textScalerOf(context).scale(16) > 20;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (_worker != null) _workerTile(_worker!),
        for (final device in _devices) _deviceRow(device, compact),
      ],
    );
  }

  Widget _deviceRow(Map<String, Object?> device, bool compact) {
    final node = device['nodeId'] as String;
    final offline = device['local'] != true && device['online'] != true;
    final canExecute = device['canExecute'] == true;
    final title = Text(_deviceName(node));
    final status = Text(
      offline
          ? _text('离线', 'Offline', 'Hors ligne')
          : canExecute
          ? _text('可执行', 'Available', 'Disponible')
          : _text('无执行权限', 'Cannot execute', 'Exécution indisponible'),
    );
    final actions = [
      IconButton(
        tooltip: mossNodeSettingsLabel(context),
        icon: const Icon(Icons.extension_outlined),
        onPressed: _busy || offline
            ? null
            : () => openMossNodeSettings(
                context,
                clients: widget.clients,
                targetNodeId: node,
              ),
      ),
      IconButton(
        key: ValueKey(('moss-policy', node)),
        tooltip: _text(
          '后台执行策略',
          'Background policy',
          'Exécution en arrière-plan',
        ),
        icon: const Icon(Icons.tune),
        onPressed: _busy || !canExecute || offline
            ? null
            : () => showMossExecutionPolicy(context, widget.clients, device),
      ),
    ];
    if (compact) {
      return Padding(
        padding: const EdgeInsets.only(top: 8),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            title,
            Row(
              children: [
                Expanded(child: status),
                ...actions,
              ],
            ),
          ],
        ),
      );
    }
    return MemoryOption(
      title: title,
      subtitle: status,
      trailing: Row(mainAxisSize: MainAxisSize.min, children: actions),
    );
  }

  Future<void> _openAnswer(_Task task, String revision) {
    final key = _key(task);
    final cell = _cells[key];
    if (cell == null) return Future<void>.value();
    return showMossTaskAnswer(
      context,
      clients: widget.clients,
      worker: key.worker,
      id: key.id,
      dueAt: key.dueAt!,
      revision: revision,
      changes: cell,
      isCurrent: () =>
          mounted &&
          cell.value != null &&
          mossAnswerRevision(cell.value!) == revision,
    );
  }

  void _newTask() {
    _refresh?.cancel();
    _requestId++;
    _title.clear();
    _instruction.clear();
    _interval.clear();
    setState(() {
      _immediate = true;
      _selectedDevice = null;
      _externalOpen = false;
      _externalAgent = null;
      _error = null;
      _refreshError = null;
      _firstRun = DateTime.now().add(const Duration(minutes: 10));
      _draftId = nextCoreLinkRequestId(prefix: 'moss-task');
    });
  }

  void _createTask() {
    if (!_form.currentState!.validate()) return;
    final task = {
      'id': _draftId,
      'title': _title.text.trim(),
      'instruction': _instruction.text.trim(),
    };
    if (_immediate) {
      final agent = _externalAgent;
      _request(
        {
          'kind': 'run_now',
          ...task,
          if (agent != null)
            'route': {
              'nodeId': agent.nodeId,
              'externalAgent': {'id': agent.id, 'version': agent.version},
            },
        },
        device: agent?.nodeId,
        closeEditor: true,
      );
      return;
    }
    _request({
      'kind': 'create',
      'schedule': {
        ...task,
        'firstRunAt': _firstRun.millisecondsSinceEpoch,
        'intervalMinutes': int.tryParse(_interval.text.trim()),
      },
    }, closeEditor: true);
  }

  void _selectExternal(_ExternalAgent? agent) {
    setState(() => _externalAgent = agent);
    if (agent == null) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final preview = _externalPreview.currentContext;
      if (preview != null) Scrollable.ensureVisible(preview);
    });
  }

  Future<void> _setTime() async {
    final now = DateTime.now();
    final date = await showDatePicker(
      context: context,
      builder: (c, child) => Theme(data: mossNightTheme(c), child: child!),
      initialDate: _firstRun.isBefore(now) ? now : _firstRun,
      firstDate: DateUtils.dateOnly(now),
      lastDate: DateTime(now.year + 10),
    );
    if (date == null || !mounted) return;
    final time = await showTimePicker(
      context: context,
      builder: (c, child) => Theme(data: mossNightTheme(c), child: child!),
      initialTime: TimeOfDay.fromDateTime(_firstRun),
    );
    if (time == null || !mounted) return;
    setState(() {
      _firstRun = DateTime(
        date.year,
        date.month,
        date.day,
        time.hour,
        time.minute,
      );
    });
  }

  String _formatTime(DateTime date) {
    final localizations = MaterialLocalizations.of(context);
    return '${localizations.formatMediumDate(date)} '
        '${localizations.formatTimeOfDay(TimeOfDay.fromDateTime(date))}';
  }

  Future<void> _remove(Map<String, Object?> task) async {
    final l10n = AppLocalizations.of(context)!;
    final confirmed = await _taskPrompt<bool>(
      context: context,
      builder: (dialogContext) => MemoryDialog(
        title: Text(_text('移除任务？', 'Remove task?', 'Supprimer la tâche ?')),
        content: Text(task['title'] as String),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(dialogContext).pop(false),
            child: Text(l10n.cancel),
          ),
          FilledButton(
            onPressed: () => Navigator.of(dialogContext).pop(true),
            child: Text(_text('移除', 'Remove', 'Supprimer')),
          ),
        ],
      ),
    );
    if (confirmed == true && mounted) {
      await _request({
        'kind': 'remove',
        'id': task['id'],
      }, device: task['worker'] as String);
    }
  }

  bool _inFlight(Map<String, Object?> task) => const {
    'queued',
    'dispatching',
    'unconfirmed',
    'blocked',
    'removing',
    'running',
    'pausing',
    'paused',
    'resuming',
    'waiting_user',
    'waiting_login',
    'waiting_external',
    'waiting_device',
    'waiting_approval',
    'waiting_event',
    'interrupted',
    'cancelling',
    'publishing',
  }.contains(task['status']);

  String _status(Map<String, Object?> task) {
    final status = _stateName(task);
    return [if (status.isNotEmpty) status, ..._stats(task)].join(' · ');
  }

  String _stateName(_Task task) => switch (task['status']) {
    'pending' => _text(
      '等待前置步骤',
      'Waiting for prerequisites',
      'En attente des prérequis',
    ),
    'dispatching' => _text('派发中', 'Dispatching', 'Envoi'),
    'unconfirmed' => _text(
      '等待设备回执',
      'Awaiting receipt',
      'En attente de confirmation',
    ),
    'blocked' => _text('有步骤待处理', 'Step needs attention', 'Étape à vérifier'),
    'removing' => _text(
      '正在移除各端记录',
      'Clearing records',
      'Suppression des données',
    ),
    'queued' => _text('排队中', 'Queued', 'En attente'),
    'running' => _text('执行中', 'Running', 'En cours'),
    'pausing' => _text(
      '将在当前步骤结束后暂停',
      'Pausing after this step',
      'Pause après cette étape',
    ),
    'paused' => _text('本次已暂停', 'Run paused', 'Exécution suspendue'),
    'resuming' => _text('等待继续', 'Resuming', 'Reprise en attente'),
    'waiting_user' => _text('等你补充', 'Needs input', 'Réponse attendue'),
    'waiting_login' => _text('等你登录', 'Sign-in required', 'Connexion requise'),
    'waiting_external' => _text(
      '等待外部回复',
      'Waiting for external reply',
      'En attente de la réponse externe',
    ),
    'waiting_device' => _text(
      '等待设备上线',
      'Waiting for device',
      'Appareil attendu',
    ),
    'waiting_event' => _text('等待事件', 'Waiting for event', 'Événement attendu'),
    'waiting_approval' => _text(
      '等你审批',
      'Needs approval',
      'Approbation requise',
    ),
    'interrupted' => _text(
      '中断，待核实',
      'Check interrupted step',
      'Étape interrompue à vérifier',
    ),
    'cancelling' => _text('正在取消', 'Cancelling', 'Annulation en cours'),
    'cancelled' => _text('已取消', 'Cancelled', 'Annulée'),
    'publishing' => _text('等待发送摘要', 'Summary pending', 'Résumé en attente'),
    'completed' => _text('已完成', 'Completed', 'Terminée'),
    'failed' => _text('未完成', 'Failed', 'Échec'),
    _ => '',
  };
  List<String> _stats(_Task task) {
    final elapsed = task['elapsedMs'] as int?;
    final steps = task['completedSteps'] as int?;
    return [
      if (elapsed != null) _duration(elapsed),
      if (steps != null && steps > 0)
        _text('已执行 $steps 步', '$steps steps', '$steps étapes'),
      if (task['pendingInput'] == true)
        _text('已收到补充要求', 'Update received', 'Consigne reçue'),
      if (task['wakeAt'] case final int wakeAt)
        _formatTime(DateTime.fromMillisecondsSinceEpoch(wakeAt)),
    ];
  }

  String _duration(int milliseconds) {
    final elapsed = Duration(milliseconds: milliseconds);
    final seconds = elapsed.inSeconds.remainder(60).toString().padLeft(2, '0');
    return '${elapsed.inMinutes}:$seconds';
  }

  Future<void> _control(
    Map<String, Object?> task,
    String kind, {
    String? text,
    bool? allow,
  }) => _request({
    'kind': kind,
    'id': task['id'],
    'dueAt': task['dueAt'],
    if (kind != 'cancel') 'revision': task['revision'],
    if (kind == 'decide' || kind == 'reply') 'requestId': task['requestId'],
    'text': ?text,
    'allow': ?allow,
  }, device: task['worker'] as String);

  Future<void> _answer(Map<String, Object?> task, {bool append = false}) async {
    final revise = task['status'] == 'completed' && task['canRevise'] == true;
    final form = {
      ...task,
      if (revise || append) ...{
        'status': 'editing',
        'question': revise
            ? _text('你想怎样修订这份结果？', 'What should change?', 'Que faut-il modifier ?')
            : _text('补充本次任务的要求', 'Add instructions', 'Ajouter une consigne'),
        'fields': null,
      },
    };
    if (!mossValidAskForm(form)) {
      setState(() => _refreshError = _text(
          '问题格式无效，请刷新任务。', 'Invalid question. Refresh the task.',
          'Question invalide. Actualisez la tâche.',
      ));
      return;
    }
    final answer = await _taskPrompt<String>(context: context, builder: (dialog) =>
      Center(child: SingleChildScrollView(
        padding: const EdgeInsets.all(16),
        child: MossAskPanel(
          task: form,
          onCollapse: () => Navigator.pop(dialog),
          onAnswer: (value) async => Navigator.pop(dialog, value),
        ),
      )),
    );
    if (mounted && answer != null) {
      await _control(
        task,
        revise
            ? 'revise'
            : append
            ? 'append'
            : 'reply',
        text: answer,
      );
    }
  }

  Future<void> _answerInlineAsk(
    MossReceiptKey run, String revision, String request, String answer,
  ) async {
    if (_busy) throw StateError('Task controls are busy');
    _refresh?.cancel();
    final id = ++_requestId;
    setState(() => _busy = true);
    try {
      final reply = await submitMossAsk(widget.clients, run: run,
        revision: revision, request: request, answer: answer);
      if (!mounted || id != _requestId) return;
      setState(() => _reconcile([
        for (final task in _tasks)
          if (task['worker'] != run.worker) task,
        ..._workerRows(run.worker, reply),
      ]));
    } finally {
      if (mounted && id == _requestId) {
        setState(() => _busy = false);
        _scheduleRefresh();
      }
    }
  }

  Future<void> _review(Map<String, Object?> task) async {
    final worker = task['worker'] as String;
    final external = _externalId(task);
    _refresh?.cancel();
    _requestId++;
    setState(() {
      _busy = true;
      _error = null;
    });
    final Map operation;
    try {
      final result = await widget.clients.chatRuntimeHolderMain
          .manageMossSchedules(
            targetNodeId: worker,
            command: {
              'kind': 'review',
              'id': task['id'],
              'dueAt': task['dueAt'],
              'revision': task['revision'],
              'requestId': task['requestId'],
            },
          );
      if (result is! Map ||
          result['name'] is! String ||
          result['parameters'] is! Map ||
          (external != null && !_matchesExternalReview(external, result))) {
        throw StateError(
          _text(
            '无法读取待确认操作',
            'Cannot read this operation',
            'Opération indisponible',
          ),
        );
      }
      operation = result;
    } catch (error) {
      if (mounted) setState(() => _error = error);
      return;
    } finally {
      if (mounted) {
        setState(() => _busy = false);
        if (_error != null) _scheduleRefresh();
      }
    }
    if (!mounted) return;
    final allow = await _taskPrompt<bool>(
      context: context,
      builder: (dialog) => MemoryDialog(
        title: Text(
          _text('确认本次操作', 'Review operation', 'Vérifier cette opération'),
        ),
        content: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(task['title'] as String),
            SelectableText('${_deviceName(worker)} · $worker'),
            const SizedBox(height: 12),
            if (external != null)
              _externalReview(external, operation)
            else
              SelectableText(
                const JsonEncoder.withIndent('  ').convert(operation),
              ),
            const SizedBox(height: 12),
            Text(
              _text(
                '仅授权所示的一次操作。',
                'Applies only to the operation shown.',
                'Valable pour cette opération uniquement.',
              ),
            ),
          ],
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(dialog, false),
            child: Text(_text('拒绝', 'Deny', 'Refuser')),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(dialog, true),
            child: Text(_text('允许一次', 'Allow once', 'Autoriser une fois')),
          ),
        ],
      ),
    );
    if (!mounted) return;
    if (allow == null) {
      _scheduleRefresh();
      return;
    }
    await _control(task, 'decide', allow: allow);
  }

  Widget _taskRow(Map<String, Object?> task) {
    final status = task['status'];
    final online = task['snapshot'] != true;
    final external = _externalId(task);
    final interrupted = external != null && status == 'interrupted';
    final ordinary = external == null && status != 'waiting_external';
    final plan = task['plan'] == true && task['revisingPlan'] != true;
    final group = task['group'] as Map?;
    final worker = task['worker'] as String;
    final steps = (task['steps'] as List?)?.whereType<Map>();
    final active = _inFlight(task);
    final canCancel =
        task['dueAt'] is int &&
        active &&
        !interrupted &&
        status != 'cancelling' &&
        status != 'removing' &&
        status != 'publishing';
    final canEdit = task['revision'] is String && task['dueAt'] is int;
    final canCheck =
        interrupted &&
        online &&
        canEdit &&
        (task['revision'] as String).trim().isNotEmpty &&
        task['canCheckExternal'] == true;
    final milestones =
        (task['milestones'] as List?)?.whereType<String>().toList() ??
        const <String>[];
    // A replicated snapshot can still include its last checkpoint after
    // completion. Only a live run can present it as the current step.
    final showProgress =
        active &&
        status != 'cancelling' &&
        status != 'publishing' &&
        status != 'removing';
    final stage = showProgress ? task['stage'] as String? : null;
    final question =
        showProgress &&
            (status == 'interrupted' ||
                (status is String && status.startsWith('waiting_')))
        ? task['question'] as String?
        : null;
    final askRun = online && mossIsAskStatus(status) && mossValidAskForm(task)
        ? mossReceiptOccurrence(task)
        : null;
    final askRevision = mossReceiptRevision(task['revision']);
    final askRequest = mossReceiptRevision(task['requestId']);
    final raw =
        (task['summary'] ?? (showProgress ? task['result'] : null)) as String?;
    final key = _key(task);
    final expanded = _expanded.contains(key) || _focus != null;
    final result = raw == null ? null : _summaryText(raw, compact: !expanded);
    final tint = _tint(task);
    final stamp = _stamp(task);
    final state = _status(task);
    final scheduled = task['background'] != true && task['nextRunAt'] is int;
    final flag = state.isEmpty
        ? scheduled && task['enabled'] != true
              ? _text('已暂停', 'Paused', 'En pause')
              : _text('已安排', 'Scheduled', 'Planifiée')
        : state;
    final focused = _focus != null;
    final title = task['title'] as String;
    final description = (task['instruction'] as String?)?.trim();
    final showInstruction =
        expanded &&
        description != null &&
        description.isNotEmpty &&
        description != title &&
        description != result;
    final handoff =
        focused &&
        key.id.startsWith('turn-') &&
        title == '对话续办' &&
        showInstruction;
    final terminal = task['terminalNode'];
    final metadata = [
      _deviceName(worker),
      if (terminal is String && terminal.isNotEmpty && terminal != worker)
        '${_text('最近终端', 'Last terminal', 'Dernier terminal')} ${_deviceName(terminal)}',
      if (external != null) _externalSource(external),
      if (group != null) '${group['planId']} / ${group['key']}',
      if (!online) _text('同步快照', 'Snapshot', 'Copie synchronisée'),
      if (!online && task['updatedAt'] is int)
        _text('更新于 ', 'Updated ', 'Mise à jour ') +
            mossClock(task['updatedAt'] as int),
      if (focused && stamp != null)
        _formatTime(DateTime.fromMillisecondsSinceEpoch(stamp)),
    ].join(' · ');
    void toggle() => setState(() {
      if (!_expanded.remove(key)) _expanded.add(key);
    });
    final heading = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Expanded(
              child: handoff
                  ? SelectableText(
                      description,
                      style: const TextStyle(
                        color: mossWhite,
                        fontSize: 16,
                        height: 1.45,
                        fontWeight: FontWeight.w600,
                      ),
                    )
                  : Text(
                      title,
                      maxLines: expanded ? null : 2,
                      overflow: expanded ? null : TextOverflow.ellipsis,
                      style: TextStyle(
                        color: mossWhite,
                        fontSize: focused ? 17 : 15,
                        height: 1.4,
                        fontWeight: FontWeight.w600,
                      ),
                    ),
            ),
            if (!focused)
              Icon(
                expanded
                    ? Icons.keyboard_arrow_up_rounded
                    : Icons.keyboard_arrow_down_rounded,
                size: 19,
                color: mossMuted,
              ),
          ],
        ),
        const SizedBox(height: 4),
        Text(
          metadata,
          style: const TextStyle(fontSize: 12, color: mossMuted, height: 1.4),
        ),
      ],
    );
    return Container(
      key: ValueKey(('moss-task', worker, task['id'], task['dueAt'])),
      decoration: focused
          ? null
          : mossPlate(tint).copyWith(borderRadius: BorderRadius.circular(16)),
      padding: focused
          ? EdgeInsets.zero
          : const EdgeInsets.fromLTRB(14, 10, 14, 9),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (focused) heading else MossPress(onTap: toggle, child: heading),
          if (showInstruction && !handoff)
            _taskText(description, const Color(0xffd5e2f0)),
          if (focused)
            const Padding(
              padding: EdgeInsets.only(top: 12, bottom: 3),
              child: Divider(height: 1, color: Color(0x21bddaff)),
            ),
          Padding(
            padding: const EdgeInsets.only(top: 7, bottom: 3),
            child: Wrap(
              spacing: 10,
              runSpacing: 4,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    MossTaskGlyph(
                      status as String? ?? 'scheduled',
                      color: tint,
                      size: 16,
                    ),
                    const SizedBox(width: 7),
                    Flexible(
                      child: Text(
                        flag,
                        style: TextStyle(
                          color: tint,
                          fontSize: 12.5,
                          fontWeight: FontWeight.w600,
                          height: 1.4,
                        ),
                      ),
                    ),
                  ],
                ),
                if (task['plan'] == true || scheduled)
                  Text(
                    task['plan'] == true
                        ? _text('任务组', 'Plan', 'Plan')
                        : task['enabled'] == true
                        ? _text('定时', 'Scheduled', 'Planifiée')
                        : _text(
                            '定时已暂停',
                            'Schedule paused',
                            'Planification en pause',
                          ),
                    style: const TextStyle(color: mossLilac, fontSize: 12),
                  ),
              ],
            ),
          ),
          if (stage != null && stage.isNotEmpty && stage != result)
            _taskText(stage, mossMuted),
          if (interrupted && !canCheck)
            Text(
              _text(
                '外部执行结果未知，当前无法复查。请向外部服务核实，不要自动重发。',
                'The external result is unknown and cannot be checked here. Verify with the service. Do not resend automatically.',
                'Résultat externe inconnu et invérifiable ici. Vérifiez auprès du service sans renvoi automatique.',
              ),
            ),
          if (steps != null && steps.isNotEmpty) ...[
            if (!expanded) _planStrip(steps.toList()),
            if (expanded)
              for (final step in steps)
                _taskText(
                  '${step['key']} · ${step['title']} · ${_deviceName(step['worker'] as String)} · '
                  '${_status({'status': step['status']})}${(step['dependsOn'] as List).isEmpty ? '' : ' ← ${(step['dependsOn'] as List).join(', ')}'}',
                  mossMuted,
                ),
          ],
          if (result != null && result.isNotEmpty)
            if (expanded)
              _taskText(result, mossWhite)
            else
              MossPress(
                onTap: toggle,
                child: Align(
                  alignment: Alignment.centerLeft,
                  child: Text(
                    result,
                    maxLines: 2,
                    overflow: TextOverflow.ellipsis,
                    style: const TextStyle(
                      color: Color(0xffd5e2f0),
                      height: 1.45,
                      fontSize: 13,
                    ),
                  ),
                ),
              ),
          if (task['failure'] case {
            'reason': final String reason,
            'retryable': final bool retryable,
          })
            Text(
              [
                if (result?.contains(reason) != true) reason,
                if (ordinary)
                  retryable
                      ? _text(
                          '核对后可继续',
                          'Can resume after checking',
                          'Reprise après vérification',
                        )
                      : _text(
                          '请先修正问题',
                          'Resolve the issue first',
                          'Corrigez d’abord le problème',
                        ),
              ].join(' · '),
              style: Theme.of(context).textTheme.bodySmall,
            ),
          if (expanded && askRun != null && askRevision != null && askRequest != null &&
              !MossActivityFeed.of(widget.clients).wasAnswered(askRun, askRequest))
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 8),
              child: MossAskPanel(
                key: ValueKey((askRun, askRevision, askRequest)),
                task: task,
                onAnswer: (answer) => _answerInlineAsk(
                  askRun, askRevision, askRequest, answer,
                ),
              ),
            )
          else if (question != null && question.isNotEmpty)
            _taskText(question, mossGold),
          if (scheduled && task['enabled'] == true)
            _taskText(
              _text('下次执行 · ', 'Next run · ', 'Prochaine exécution · ') +
                  _formatTime(
                    DateTime.fromMillisecondsSinceEpoch(
                      task['nextRunAt'] as int,
                    ),
                  ),
              mossLilac,
            ),
          if (online && ordinary && scheduled)
            MemorySwitch(
              title: Text(_text('后续定时执行', 'Future runs', 'Exécutions futures')),
              value: task['enabled'] == true,
              onChanged: _busy
                  ? null
                  : (value) => _request({
                      'kind': 'set_enabled',
                      'id': task['id'],
                      'enabled': value,
                    }, device: worker),
            ),
          if (milestones.isNotEmpty &&
              (milestones.length > 1 || stage == null || stage.isEmpty)) ...[
            Align(
              alignment: Alignment.centerLeft,
              child: MemoryPill.icon(
                icon: Icon(
                  _milestones.contains(key)
                      ? Icons.expand_less
                      : Icons.timeline_rounded,
                ),
                label: Text(_text('阶段记录', 'Milestones', 'Étapes')),
                onPressed: () => setState(() {
                  if (!_milestones.remove(key)) _milestones.add(key);
                }),
              ),
            ),
            if (_milestones.contains(key))
              for (final step in milestones) _taskText(step, mossMuted),
          ],
          const SizedBox(height: 6),
          Wrap(
            spacing: 7,
            runSpacing: 3,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              if (mossAnswerRevision(task) case final revision?)
                MemoryPill.icon(
                  primary: true,
                  icon: const Icon(Icons.article_outlined),
                  label: Text(
                    _text(
                      '打开完整答复',
                      'Open full answer',
                      'Ouvrir la réponse complète',
                    ),
                  ),
                  onPressed: _busy ? null : () => _openAnswer(task, revision),
                ),
              if (online) ...[
                if (canCheck)
                  MemoryPill(
                    primary: true,
                    onPressed: _busy
                        ? null
                        : () => _control(task, 'check_external'),
                    child: Text(
                      _text('复查状态', 'Check status', 'Vérifier l’état'),
                    ),
                  ),
                if (canEdit &&
                    status == 'waiting_approval' &&
                    task['requestId'] is String)
                  MemoryPill(
                    primary: true,
                    onPressed: _busy ? null : () => _review(task),
                    child: Text(_text('查看并审批', 'Review', 'Vérifier')),
                  ),
                if (status == 'waiting_login')
                  MemoryPill(
                    onPressed: _busy
                        ? null
                        : () => MossBrowserController.instance.choose(
                            context,
                            clients: widget.clients,
                          ),
                    child: Text(mossBrowserLabel(context)),
                  ),
                if (canEdit && ordinary &&
                    (status == 'waiting_event' || status == 'interrupted'))
                  MemoryPill(
                    primary: true,
                    onPressed: _busy ? null : () => _answer(task),
                    child: Text(
                      _text(
                        '回复并继续',
                        'Reply and resume',
                        'Répondre et reprendre',
                      ),
                    ),
                  ),
                if (ordinary &&
                    canEdit &&
                    (status == 'running' ||
                        plan &&
                            (status == 'blocked' ||
                                status == 'waiting_device')))
                  MemoryPill(
                    onPressed: _busy ? null : () => _control(task, 'pause'),
                    child: Text(
                      plan
                          ? _text('暂停派发', 'Pause dispatch', 'Suspendre l’envoi')
                          : _text('暂停本次', 'Pause run', 'Suspendre'),
                    ),
                  ),
                if (ordinary &&
                    canEdit &&
                    status == 'completed' &&
                    task['canRevise'] == true)
                  MemoryPill(
                    onPressed: _busy ? null : () => _answer(task),
                    child: Text(
                      _text('修订结果', 'Revise result', 'Réviser le résultat'),
                    ),
                  ),
                if (ordinary &&
                    canEdit &&
                    (status == 'paused' || status == 'failed'))
                  MemoryPill(
                    primary: true,
                    onPressed: _busy ? null : () => _control(task, 'resume'),
                    child: Text(_text('继续执行', 'Resume', 'Reprendre')),
                  ),
                if (ordinary &&
                    !plan &&
                    canEdit &&
                    canCancel &&
                    status != 'queued' &&
                    status != 'resuming')
                  MemoryPill(
                    onPressed: _busy ? null : () => _answer(task, append: true),
                    child: Text(
                      _text('追加要求', 'Add instructions', 'Ajouter une consigne'),
                    ),
                  ),
                if (canCancel && group == null)
                  MemoryPill(
                    danger: true,
                    onPressed: _busy ? null : () => _control(task, 'cancel'),
                    child: Text(
                      plan
                          ? _text('取消整组', 'Cancel plan', 'Annuler le plan')
                          : _text('取消本次', 'Cancel run', 'Annuler'),
                    ),
                  ),
                if (!active && group == null && expanded)
                  MemoryTool(
                    tooltip: _text('移除任务', 'Remove task', 'Supprimer la tâche'),
                    icon: const Icon(
                      Icons.delete_outline_rounded,
                      color: mossRose,
                    ),
                    onPressed: _busy ? null : () => _remove(task),
                  ),
              ],
            ],
          ),
        ],
      ),
    );
  }

  String? _required(String? value) => value == null || value.trim().isEmpty
      ? _text('请填写此项', 'Required', 'Champ obligatoire')
      : null;

  Widget _editor() => Form(
    key: _form,
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        TextFormField(
          controller: _title,
          enabled: !_busy,
          maxLength: 100,
          decoration: InputDecoration(
            labelText: _text('任务名称', 'Task name', 'Nom de la tâche'),
          ),
          validator: _required,
        ),
        const SizedBox(height: 10),
        TextFormField(
          controller: _instruction,
          enabled: !_busy,
          minLines: 3,
          maxLines: 6,
          maxLength: 8000,
          decoration: InputDecoration(
            labelText: _text(
              '让 Moss 做什么',
              'What should Moss do?',
              'Que doit faire Moss ?',
            ),
          ),
          validator: _required,
        ),
        MemorySwitch(
          title: Text(
            _text('立即在后台执行', 'Run now in background', 'Exécuter maintenant'),
          ),
          value: _immediate,
          onChanged: _busy
              ? null
              : (value) => setState(() {
                  _immediate = value;
                  if (!value) _externalAgent = null;
                }),
        ),
        if (_immediate && _devices.isNotEmpty)
          MossPress(
            onTap: _busy ? null : () => setState(() {
              _externalOpen = !_externalOpen;
              _selectedDevice = null;
              _externalAgent = null;
            }),
            child: Align(
              alignment: Alignment.centerLeft,
              child: Text(_externalOpen
                  ? _text('使用 MOSS · 跟随对话模型', 'Use MOSS · Follow chat model', 'Utiliser MOSS · Modèle du chat')
                  : _text('委派给外部 Agent…', 'Delegate to an external agent…', 'Déléguer à un agent externe…')),
            ),
          ),
        if (_immediate && _externalOpen && _devices.isNotEmpty)
          DropdownButtonFormField<String>(
            initialValue: _selectedDevice ?? _worker!.activeNodeId,
            isExpanded: true,
            decoration: InputDecoration(
              labelText: _text('执行设备', 'Run on', 'Exécuter sur'),
            ),
            items: [
              for (final device in _devices)
                if (device['canExecute'] == true || device['local'] == true)
                  DropdownMenuItem(
                    value: device['nodeId'] as String,
                    enabled:
                        device['online'] == true &&
                        device['canExecute'] == true,
                    child: Text(
                      _deviceName(device['nodeId'] as String),
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
            ],
            onChanged: _busy
                ? null
                : (id) => setState(() {
                    if (id != (_selectedDevice ?? _worker!.activeNodeId)) {
                      _externalAgent = null;
                    }
                    _selectedDevice = id;
                  }),
          ),
        if (_immediate && _externalOpen && _worker != null)
          Padding(
            padding: const EdgeInsets.only(top: 16),
            child: _externalEditor(_selectedDevice ?? _worker!.activeNodeId),
          ),
        if (!_immediate) ...[
          const SizedBox(height: 10),
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: MemoryPill.icon(
              onPressed: _busy ? null : _setTime,
              icon: const Icon(Icons.calendar_today_outlined, size: 16),
              label: Text(_formatTime(_firstRun)),
            ),
          ),
          const SizedBox(height: 10),
          TextFormField(
            controller: _interval,
            enabled: !_busy,
            keyboardType: TextInputType.number,
            decoration: InputDecoration(
              labelText: _text(
                '重复间隔（分钟）',
                'Repeat interval (minutes)',
                'Intervalle (minutes)',
              ),
              helperText: _text(
                '留空只执行一次',
                'Leave blank to run once',
                'Laisser vide pour une seule exécution',
              ),
            ),
            validator: (value) {
              if (value == null || value.trim().isEmpty) return null;
              final minutes = int.tryParse(value.trim());
              return minutes == null || minutes < 1 || minutes > 525600
                  ? _text(
                      '请输入 1 至 525600',
                      'Enter 1 to 525600',
                      'Saisir de 1 à 525600',
                    )
                  : null;
            },
          ),
        ],
      ],
    ),
  );

  String _errorMessage(Object error) =>
      error is CoreLinkError ? error.message : error.toString();

  Widget _errorNotice(Object error) => Semantics(
    liveRegion: true,
    child: Padding(
      padding: const EdgeInsets.symmetric(vertical: 8),
      child: SelectableText(
        _errorMessage(error),
        style: TextStyle(color: Theme.of(context).colorScheme.error),
      ),
    ),
  );

  @override
  Widget build(BuildContext context) => _timeline();
}
