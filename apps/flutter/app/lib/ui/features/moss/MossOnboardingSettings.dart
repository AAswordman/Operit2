// ignore_for_file: file_names
part of 'MossWelcome.dart';

class _StartPage extends StatefulWidget {
  const _StartPage({required this.flow});
  final _MossOnboardingState flow;
  @override
  State<_StartPage> createState() => _StartPageState();
}

class _StartPageState extends State<_StartPage> with _FormLook {
  _MossOnboardingState get flow => widget.flow;
  GeneratedCoreProxyClients get clients => flow.widget.clients;
  String get local => flow.deployment.local;
  MossModelChoices? choices;
  core.AiPermissionMode? mode;
  core.BindingRouteStatus? route;
  bool loading = true;
  bool conflict = false;
  String? error;
  bool get busy => loading || flow.saving;
  MossModelChoice? get chosen => choices?.resolve(flow.model);
  bool get configured => chosen?.missingKey == false;
  String get here => tr('本机', 'This device', 'Cet appareil');
  String get follow => tr('跟随默认', 'Default', 'Par défaut');
  String get missing => tr('需要配置', 'Setup needed', 'À configurer');
  String get modelTitle => tr('对话模型', 'Chat model', 'Modèle de discussion');
  String get rightsTitle => tr('工具权限', 'Tool access', 'Accès aux outils');
  String get workerTitle =>
      tr('后台设备', 'Background device', 'Appareil en arrière-plan');
  String get permission => switch (mode) {
    core.AiPermissionMode.disabled => tr('已禁用', 'Disabled', 'Désactivé'),
    core.AiPermissionMode.readOnly => tr('只读', 'Read only', 'Lecture seule'),
    core.AiPermissionMode.workspaceWrite => tr(
      '工作区读写',
      'Workspace write',
      'Écriture dans l’espace',
    ),
    core.AiPermissionMode.full => tr('完全访问', 'Full access', 'Accès complet'),
    null => '—',
  };
  String get worker => flow.worker ?? route!.ownerNodeId;
  String label(String id) {
    if (id == local) return here;
    final device = flow.deployment.devices.where((d) => d.id == id).firstOrNull;
    return device == null ? id : flow.deployment.label(device);
  }

  @override
  void initState() {
    super.initState();
    load();
  }

  Future<core.BindingRouteStatus> readOwner() =>
      clients.serverCoreNodeRouter.bindingRouteStatus(key: mossConversationId);

  Future<void> load() async {
    try {
      final (models, permission, devices, owner) = await (
        MossModelChoices.load(clients, local),
        clients.permissionsToolPermissionSystem.getAiPermissionMode(),
        MossDeployment.inspect(clients, local),
        readOwner(),
      ).wait;
      if (!mounted) return;
      if (!owner.activeIsLocal ||
          owner.activeNodeId != local ||
          devices.revision != flow.deployment.revision ||
          !flow.peers.every(
            (id) => devices.devices.any((d) => d.id == id && d.canExecute),
          )) {
        changed();
        return;
      }
      flow.deployment = devices;
      if (!flow.modelEdited) flow.model = models.independent;
      choices = models;
      mode = permission;
      route = owner;
    } catch (_) {
      if (mounted) {
        choices = null;
        error = tr(
          '无法读取本机设置，请重试。',
          'Could not read settings. Try again.',
          'Impossible de lire les réglages. Réessayez.',
        );
      }
    } finally {
      if (mounted) setState(() => loading = false);
    }
  }

  void changed() {
    conflict = true;
    error = tr(
      '设备或设置已有更新。请重新载入并确认，未保存的填写内容会清除。',
      'Settings changed. Reload and review. This clears unsaved edits.',
      'Réglages modifiés. Recharger efface les modifications non enregistrées.',
    );
  }

  Future<void> refresh() async {
    if (busy) return;
    setState(() {
      loading = true;
      error = null;
    });
    if (!conflict) {
      await load();
      return;
    }
    try {
      final (profile, devices) = await (
        MossSetupProfile.load(clients, local),
        MossDeployment.inspect(clients, local),
      ).wait;
      if (mounted) flow.reset(profile, devices);
    } catch (_) {
      if (mounted) {
        setState(() {
          loading = false;
          changed();
        });
      }
    }
  }

  Future<void> finish() async {
    if (busy || conflict) return;
    if (!configured) {
      await selectModel();
      return;
    }
    final node = local;
    final service = clients;
    final owner = route!;
    final target = worker;
    final selected = flow.model;
    final modelSnapshot = choices!;
    final devices = flow.deployment;
    final selection = flow.peers;
    final profile = flow.profile;
    final edits = flow.skip ? <String, String>{} : flow.person!.editsToSave;
    final verify = tr(
      '无法核实设置，请刷新后重试。',
      'Could not verify settings. Refresh and retry.',
      'Actualisez pour vérifier les réglages.',
    );
    final cannotMove = tr(
      '未能切换后台设备。请确认两台设备在线，且没有启用或运行中的定时任务。',
      'Check both devices are online and no schedules are active.',
      'Vérifiez les deux appareils et les tâches planifiées en cours.',
    );
    final retry = tr(
      '部分设置可能已生效。请刷新后核对。',
      'Some settings may have been applied. Refresh to review.',
      'Certains réglages ont pu changer. Actualisez pour vérifier.',
    );
    String failure = verify;
    setState(() {
      error = null;
    });
    flow.setSaving(true);
    try {
      final (latest, models, ownerNow, current, rights) = await (
        MossSetupProfile.load(service, node),
        MossModelChoices.load(service, node),
        readOwner(),
        MossDeployment.inspect(service, node),
        service.permissionsToolPermissionSystem.getAiPermissionMode(),
      ).wait;
      if (!mounted) return;
      final switchOwner = target != owner.ownerNodeId;
      if (current.revision != devices.revision ||
          !ownerNow.activeIsLocal ||
          ownerNow.activeNodeId != node ||
          ownerNow.ownerNodeId != owner.ownerNodeId ||
          ownerNow.generation != owner.generation ||
          mode != rights ||
          models.independent != modelSnapshot.independent ||
          models.standard != modelSnapshot.standard ||
          models.resolve(selected) != chosen ||
          !selection.every(
            (id) => current.devices.any((d) => d.id == id && d.canExecute),
          ) ||
          latest.learning != profile.learning ||
          latest.sharing != profile.sharing ||
          (!flow.skip &&
              mossSetupFields.keys.any(
                (p) =>
                    latest.version(p) != profile.version(p) ||
                    latest.locked(p) != profile.locked(p),
              ))) {
        changed();
        return;
      }
      if (switchOwner &&
          (!ownerNow.ownerReachable ||
              (target != node &&
                  (!selection.contains(target) ||
                      !current.devices.any(
                        (d) => d.id == target && d.online && d.canExecute,
                      ))))) {
        error = cannotMove;
        return;
      }
      final command = latest.changes(
        edits,
        learn: flow.learning,
        share: flow.sharing,
      );
      failure = tr(
        '未能验证设置。请检查人设内容是否包含敏感信息，或刷新设置后重试。',
        'Could not validate the setup. Check for sensitive details or refresh and retry.',
        'Validation impossible. Vérifiez les données sensibles ou actualisez et réessayez.',
      );
      final validation = await service.chatRuntimeHolderMain.manageMossMemory(
        targetNodeId: node,
        command: {...command, 'validateOnly': true},
      );
      if (!mounted) return;
      if (validation is! Map || validation['valid'] != true) {
        throw StateError('Unverified draft');
      }
      // Changing a worker is explicit. Never take over an offline binding.
      if (switchOwner) {
        failure = cannotMove;
        final result = await service.serverRuntimeRemoteLinkService
            .changeChatExecutionDevice(
              chatId: mossConversationId,
              targetNodeId: target,
            );
        if (!mounted) return;
        if (result.ownerNodeId != target ||
            result.activeNodeId != node ||
            !result.activeIsLocal) {
          throw StateError('Unverified background device');
        }
        route = result;
        flow.worker = null;
      }
      failure = retry;
      if (selected != models.independent) {
        await service.chatRuntimeHolderMain.setChatModelBinding(
          chatId: mossConversationId,
          binding: models.binding(selected),
        );
        if (!mounted) return;
        final saved = await MossModelChoices.load(service, node);
        if (!mounted) return;
        if (saved.independent != selected ||
            saved.resolve(selected) != chosen) {
          changed();
          return;
        }
        choices = saved;
        flow.modelEdited = false;
      }
      if (!latest.verifies(command)) {
        final result = await service.chatRuntimeHolderMain.manageMossMemory(
          targetNodeId: node,
          command: command,
        );
        if (!mounted) return;
        if (result is! Map || result['done'] != true) {
          throw StateError('Unverified setup');
        }
      }
      final savedProfile = await MossSetupProfile.load(service, node);
      if (!mounted) return;
      if (!savedProfile.verifies(command)) {
        changed();
        return;
      }
      flow.profile = savedProfile;
      // A new device is marked configured only after every other step.
      await current.save(service, selection);
      if (mounted) flow.widget.onFinished(savedProfile);
    } catch (_) {
      if (mounted) error = failure;
    } finally {
      if (mounted) flow.setSaving(false);
    }
  }

  Widget choice(String title, String detail, bool selected, VoidCallback? tap) {
    return _Press(
      onTap: tap,
      selected: selected,
      child: Padding(
        padding: const EdgeInsets.all(15),
        child: Row(
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    title,
                    style: type(
                      15,
                      bold: true,
                      color: tap == null ? muted : ink,
                    ),
                  ),
                  const SizedBox(height: 4),
                  note(detail),
                ],
              ),
            ),
            const SizedBox(width: 9),
            _Glyph(
              selected ? _Mark.on : _Mark.off,
              selected ? blue : muted,
              22,
            ),
          ],
        ),
      ),
    );
  }

  Widget sheetHead(BuildContext ctx, String title) => Row(
    children: [
      Expanded(child: Text(title, style: type(19, bold: true))),
      _Press(
        label: tr('关闭', 'Close', 'Fermer'),
        onTap: () => Navigator.pop(ctx),
        child: Center(child: _icon('close', muted)),
      ),
    ],
  );

  String info(MossModelChoice? item) {
    if (item == null) return missing;
    return [
      item.name,
      item.local ? tr('本机推理', 'On device', 'Sur cet appareil') : item.provider,
      if (item.missingKey) missing,
    ].join(' · ');
  }

  Future<void> selectModel() async {
    if (busy || choices == null) return;
    final models = choices!;
    final standard = models.resolve(null);
    final configure = await sheet<bool>((ctx) {
      void choose(MossModelKey? key) {
        setState(() {
          flow.model = key;
          flow.modelEdited = true;
          error = null;
        });
        Navigator.pop(ctx, false);
      }

      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          sheetHead(ctx, modelTitle),
          note(
            tr(
              '只更改 MOSS 的模型。选择服务商模型时，对话请求会发给该服务商。',
              'Only MOSS changes. Provider models receive your chat requests.',
              'Seul MOSS change. Les requêtes sont envoyées au fournisseur du modèle.',
            ),
          ),
          const SizedBox(height: 12),
          _Panel(
            _Surface.group,
            child: Column(
              children: [
                choice(
                  follow,
                  info(standard),
                  flow.model == null,
                  standard?.missingKey == false ? () => choose(null) : null,
                ),
                for (final m in models.models)
                  if (m.id != models.standard) ...[
                    line(16),
                    choice(
                      m.name,
                      [
                        m.provider,
                        if (m.local)
                          tr('本机推理', 'On device', 'Sur cet appareil'),
                        if (m.missingKey) missing,
                      ].join(' · '),
                      m.id == flow.model,
                      m.missingKey ? null : () => choose(m.id),
                    ),
                  ],
              ],
            ),
          ),
          primary(
            tr('管理模型配置', 'Manage models', 'Gérer les modèles'),
            () => Navigator.pop(ctx, true),
            'moss-manage-models',
          ),
        ],
      );
    });
    if (configure != true || !mounted) return;
    await Navigator.of(context).push<void>(
      PageRouteBuilder<void>(
        pageBuilder: (ctx, _, _) => Material(
          color: Theme.of(ctx).colorScheme.surface,
          child: SafeArea(
            child: Column(
              children: [
                Padding(
                  padding: const EdgeInsets.symmetric(
                    horizontal: 14,
                    vertical: 6,
                  ),
                  child: Row(
                    children: [
                      back(() => Navigator.pop(ctx)),
                      const SizedBox(width: 12),
                      Expanded(
                        child: Text(modelTitle, style: type(17, bold: true)),
                      ),
                    ],
                  ),
                ),
                Expanded(child: ModelSettingsPanel(clients: clients)),
              ],
            ),
          ),
        ),
      ),
    );
    if (mounted) await refresh();
  }

  Future<void> selectWorker() async {
    if (busy) return;
    await sheet<void>((ctx) {
      void choose(String id) {
        setState(() {
          flow.worker = id == route!.ownerNodeId ? null : id;
          error = null;
        });
        Navigator.pop(ctx);
      }

      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          sheetHead(ctx, workerTitle),
          note(
            tr(
              '选择经常在线的设备执行定时任务和整理记忆。即时对话仍从本机发起。',
              'Choose an online device for schedules and memory review. Chat starts here.',
              'Choisissez un appareil pour les tâches planifiées et la mémoire. Les échanges commencent ici.',
            ),
          ),
          const SizedBox(height: 14),
          _Panel(
            _Surface.group,
            child: Column(
              children: [
                choice(
                  here,
                  tr('当前设备', 'Current device', 'Appareil actuel'),
                  worker == local,
                  route!.ownerReachable ? () => choose(local) : null,
                ),
                for (final p in flow.deployment.devices)
                  if (flow.peers.contains(p.id)) ...[
                    line(16),
                    choice(
                      label(p.id),
                      [
                        p.platform,
                        p.online
                            ? tr('在线', 'Online', 'En ligne')
                            : tr('离线', 'Offline', 'Hors ligne'),
                      ].join(' · '),
                      worker == p.id,
                      route!.ownerReachable && p.online && p.canExecute
                          ? () => choose(p.id)
                          : null,
                    ),
                  ],
              ],
            ),
          ),
          const SizedBox(height: 12),
          note(
            tr(
              '仅列出第一步选中的设备。当前后台设备离线时不能切换。已有定时任务不会迁移。',
              'Only selected devices appear. The current owner must be online to switch. Existing schedules do not move.',
              'Seuls les appareils choisis apparaissent. Le responsable doit être en ligne. Les tâches existantes restent en place.',
            ),
          ),
          if (flow.worker != null)
            action(
              tr('保留原设备', 'Keep current device', 'Conserver l’appareil'),
              () => choose(route!.ownerNodeId),
            ),
          action(tr('刷新状态', 'Refresh devices', 'Actualiser'), () {
            Navigator.pop(ctx);
            refresh();
          }, icon: 'sync'),
        ],
      );
    });
  }

  void explain(bool rights) {
    final lines = rights
        ? [
            tr(
              '本机当前权限为「$permission」。更改全局权限也会影响普通对话。',
              'This device uses “$permission”. Changes to this setting also affect regular chats.',
              'Cet appareil utilise « $permission ». Ce réglage concerne aussi les autres discussions.',
            ),
            tr(
              '每台设备按自己的权限执行。加入协作不会额外授权。需要修改时，请前往 Operit 工具设置。',
              'Each device keeps its own access. Manage permissions in Operit tool settings.',
              'Chaque appareil garde ses autorisations. Modifiez-les dans les réglages des outils.',
            ),
          ]
        : [
            tr(
              '开启自动学习后，明确的长期偏好可以直接生效。整理对话可能调用记忆模型并产生用量。关闭后仍能手动记住或忘记。',
              'Learning can apply explicit preferences immediately. Review may use model credits. You can always add or forget notes manually.',
              'Les préférences explicites peuvent s’appliquer immédiatement. Les bilans peuvent consommer des crédits. L’édition manuelle reste possible.',
            ),
            tr(
              '普通对话只能使用你允许共享的已确认条目。人设、称呼和问候仅用于 MOSS。',
              'Regular chats only use confirmed entries allowed for sharing. Your persona, names and greeting stay in MOSS.',
              'Seules les entrées confirmées et partagées passent aux autres discussions. Personnalité, noms et accueil restent dans MOSS.',
            ),
            tr(
              '同一 Space 的设备按已有设置同步记忆。选「只有本机」只限制从这里发起的新任务和工具调用。',
              'Space sync settings remain unchanged. This device only limits new tasks and tool calls initiated here.',
              'La synchronisation Space reste inchangée. Le choix local limite les nouvelles tâches et les outils lancés ici.',
            ),
          ];
    unawaited(
      sheet<void>(
        (ctx) => Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            sheetHead(
              ctx,
              rights
                  ? rightsTitle
                  : tr(
                      '记忆与同步',
                      'Memory and sync',
                      'Mémoire et synchronisation',
                    ),
            ),
            for (final text in lines)
              Padding(
                padding: const EdgeInsets.only(top: 12),
                child: Text(text, style: type(14).copyWith(height: 1.65)),
              ),
          ],
        ),
      ),
    );
  }

  Widget toggle(bool on) => AnimatedContainer(
    duration: speed,
    width: 47,
    height: 28,
    decoration: BoxDecoration(
      color: on ? const Color(0xff297eff) : muted.withValues(alpha: .32),
      borderRadius: BorderRadius.circular(16),
    ),
    padding: const EdgeInsets.all(3),
    child: AnimatedAlign(
      duration: speed,
      curve: Curves.easeOutCubic,
      alignment: on ? Alignment.centerRight : Alignment.centerLeft,
      child: const DecoratedBox(
        decoration: BoxDecoration(
          color: Colors.white,
          shape: BoxShape.circle,
          boxShadow: [
            BoxShadow(
              color: Color(0x24133156),
              blurRadius: 4,
              offset: Offset(0, 2),
            ),
          ],
        ),
        child: SizedBox.square(dimension: 22),
      ),
    ),
  );

  Widget row(
    String icon,
    String title,
    String detail,
    VoidCallback tap, {
    String? value,
    bool? active,
  }) {
    final colors = switch (icon) {
      'shield' => const [Color(0xff45dbc0), Color(0xff009887)],
      'spark' => const [Color(0xffffbb57), Color(0xffff7140)],
      'clock' => const [Color(0xffae98ff), Color(0xff7150e3)],
      _ => const [Color(0xff6bc1ff), Color(0xff1c6df4)],
    };
    return _Press(
      key: ValueKey('moss-setting-$icon'),
      onTap: busy || conflict ? null : tap,
      checked: active,
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: 14, horizontal: 15),
        child: LayoutBuilder(
          builder: (_, box) {
            final stack =
                value != null &&
                box.maxWidth < MediaQuery.textScalerOf(context).scale(14) * 18;
            return Row(
              children: [
                DecoratedBox(
                  decoration: BoxDecoration(
                    borderRadius: BorderRadius.circular(11),
                    gradient: LinearGradient(
                      colors: colors,
                      begin: Alignment.topLeft,
                      end: Alignment.bottomRight,
                    ),
                  ),
                  child: SizedBox.square(
                    dimension: 34,
                    child: Center(child: _icon(icon, Colors.white, 19)),
                  ),
                ),
                const SizedBox(width: 12),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(title, style: type(14.5, bold: true)),
                      const SizedBox(height: 4),
                      note(detail),
                      if (stack) Text(value, style: type(12.5, color: blue)),
                    ],
                  ),
                ),
                const SizedBox(width: 9),
                if (active != null)
                  toggle(active)
                else ...[
                  if (!stack && value != null)
                    ConstrainedBox(
                      constraints: BoxConstraints(maxWidth: box.maxWidth * .29),
                      child: Text(
                        value,
                        style: type(12.5, color: muted),
                        textAlign: TextAlign.end,
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                  const SizedBox(width: 4),
                  _icon('chevron', muted, 14),
                ],
              ],
            );
          },
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final loaded = choices != null && route != null;
    final owner = route;
    final outOfScope =
        owner != null &&
        flow.worker == null &&
        !owner.ownerIsLocal &&
        !flow.peers.contains(owner.ownerNodeId);
    return page(
      clients: clients,
      step: 2,
      onBack: flow.saving ? null : () => flow.go(1),
      title: tr('开始前，确认一下', 'One last check', 'Dernière vérification'),
      subtitle: tr(
        '随时可以在设置里调整。',
        'You can change these settings later.',
        'Modifiez ces réglages à tout moment.',
      ),
      children: [
        if (loading)
          Padding(
            padding: const EdgeInsets.all(24),
            child: note(
              tr('正在读取设置…', 'Loading settings…', 'Chargement…'),
              center: true,
            ),
          ),
        if (loaded && !loading) ...[
          heading(tr('对话与执行', 'Chat and tools', 'Discussion et outils')),
          _Panel(
            _Surface.group,
            child: Column(
              children: [
                row(
                  'model',
                  modelTitle,
                  info(chosen),
                  selectModel,
                  value: !configured
                      ? tr('去配置', 'Set up', 'Configurer')
                      : flow.model == null
                      ? follow
                      : tr('单独指定', 'Custom', 'Personnalisé'),
                ),
                line(61),
                row(
                  'shield',
                  rightsTitle,
                  tr(
                    '沿用本机的全局权限',
                    'Uses this device’s settings',
                    'Réglages de cet appareil',
                  ),
                  () => explain(true),
                  value: permission,
                ),
                if (flow.peers.isNotEmpty) ...[
                  line(61),
                  row(
                    'clock',
                    workerTitle,
                    tr(
                      '定时任务和记忆整理',
                      'Schedules and memory review',
                      'Tâches et mémoire',
                    ),
                    selectWorker,
                    value: label(worker),
                  ),
                ],
              ],
            ),
          ),
          if (outOfScope || owner?.ownerReachable == false)
            Padding(
              padding: const EdgeInsets.only(top: 10),
              child: note(
                tr(
                  '原后台设备${owner!.ownerReachable ? "未选中" : "已离线"}。已有任务保持原归属，本机对话仍可用。',
                  'The current worker is offline or outside your selection. Existing tasks stay there. Chat is available here.',
                  'L’appareil actuel est hors ligne ou non sélectionné. Ses tâches restent en place. La discussion reste disponible.',
                ),
              ),
            ),
          heading(
            tr('记忆与学习', 'Memory and learning', 'Mémoire et apprentissage'),
          ),
          _Panel(
            _Surface.group,
            child: Column(
              children: [
                row(
                  'spark',
                  tr('自动学习', 'Automatic learning', 'Apprentissage automatique'),
                  flow.learning
                      ? tr(
                          '记住你明确说出的长期偏好。经验和技能由你确认。',
                          'Learn explicit preferences. You approve lessons and skills.',
                          'Retenir vos préférences explicites. Vous validez les acquis et compétences.',
                        )
                      : tr(
                          '停止自动整理，仍可手动记住或忘记。',
                          'Manual memory edits remain available.',
                          'Les modifications manuelles restent possibles.',
                        ),
                  () => setState(() => flow.learning = !flow.learning),
                  active: flow.learning,
                ),
                line(61),
                row(
                  'chat',
                  tr(
                    '普通对话使用经验',
                    'Share with regular chats',
                    'Partager avec les discussions',
                  ),
                  flow.sharing
                      ? tr(
                          '只使用已确认且允许共享的条目，不带入人设和称呼。',
                          'Only confirmed, shareable notes. Names and persona stay private.',
                          'Entrées confirmées et partageables uniquement. Noms et personnalité restent privés.',
                        )
                      : tr(
                          '普通对话不使用 MOSS 经验。',
                          'Regular chats do not use MOSS experience.',
                          'Les autres discussions n’utilisent pas ces acquis.',
                        ),
                  () => setState(() => flow.sharing = !flow.sharing),
                  active: flow.sharing,
                ),
              ],
            ),
          ),
          _Press(
            onTap: busy ? null : () => explain(false),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 4),
              child: Row(
                children: [
                  _icon('sync', muted, 15),
                  const SizedBox(width: 6),
                  Flexible(
                    child: note(
                      tr(
                        '设备同步沿用 Space 设置。',
                        'Sync follows Space settings.',
                        'Synchronisation selon Space.',
                      ),
                    ),
                  ),
                  const SizedBox(width: 6),
                  Flexible(
                    child: Text(
                      tr('了解详情', 'Learn more', 'En savoir plus'),
                      style: type(12.5, color: blue),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ],
        if (error != null) ...[
          Semantics(
            liveRegion: true,
            child: Text(
              error!,
              style: type(13, color: Theme.of(context).colorScheme.error),
            ),
          ),
          action(
            conflict
                ? tr('重新载入', 'Reload', 'Recharger')
                : tr('刷新设置', 'Refresh settings', 'Actualiser'),
            busy ? null : refresh,
            icon: 'sync',
          ),
        ],
        if (loaded && !loading)
          primary(
            flow.saving
                ? tr('正在保存…', 'Saving…', 'Enregistrement…')
                : configured
                ? tr('开始使用 MOSS', 'Start using MOSS', 'Démarrer MOSS')
                : tr('选择对话模型', 'Choose a model', 'Choisir un modèle'),
            busy || conflict ? null : finish,
            'moss-start',
          ),
      ],
    );
  }
}
