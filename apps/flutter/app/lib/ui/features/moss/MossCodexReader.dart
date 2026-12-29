// ignore_for_file: file_names
part of 'MossCodex.dart';

const _quiet = TextStyle(color: mossMuted, fontSize: 12, height: 1.5);
const _headline = TextStyle(
  color: mossWhite,
  fontSize: 17,
  fontWeight: FontWeight.w600,
  height: 1.4,
);

extension _Reader on _Page {
  String _title(CodexThread t) =>
      t.title.isEmpty ? tr('无标题', 'Untitled', 'Sans titre') : t.title;

  Widget _devicePill(MossPeer peer) {
    final paired = _pairedNodes.contains(peer.id);
    final blocked = paired && !peer.canExecute;
    final status = switch ((paired, blocked, peer.online)) {
      (false, _, _) => tr('待配对', 'Pair device', 'À jumeler'),
      (true, true, _) => tr(
        '执行权限受限',
        'Execution restricted',
        'Exécution restreinte',
      ),
      (true, false, false) => tr(
        '离线，可重连',
        'Offline · Reconnect',
        'Hors ligne · Reconnecter',
      ),
      _ => null,
    };
    return MemoryPill.icon(
      key: ValueKey('codex-source-${peer.id}'),
      selected: _node == peer.id,
      icon: Icon(
        blocked
            ? Icons.lock_outline_rounded
            : paired
            ? Icons.laptop_rounded
            : Icons.qr_code_scanner_rounded,
      ),
      onPressed: _busy || blocked
          ? null
          : paired
          ? () => _select(peer.id)
          : () => _pairDevice(peer),
      label: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(_name(peer.id), overflow: TextOverflow.ellipsis),
          if (status != null)
            Text(status, style: _quiet, overflow: TextOverflow.ellipsis),
        ],
      ),
    );
  }

  Widget _catalog(MossDeployment d) {
    final local = d.local;
    final c = context;
    return ListView.builder(
      key: const PageStorageKey('codex-index'),
      controller: _directory,
      padding: const EdgeInsets.only(bottom: 24),
      itemCount: _threads.length + 2,
      itemBuilder: (_, index) {
        if (index == 0) {
          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Container(
                padding: const EdgeInsets.all(18),
                decoration: BoxDecoration(
                  borderRadius: BorderRadius.circular(24),
                  border: Border.all(color: const Color(0x44bddcff)),
                  gradient: const LinearGradient(
                    colors: [
                      Color(0xff1f3959),
                      Color(0xff11243c),
                      Color(0xff163943),
                    ],
                    begin: Alignment.topLeft,
                    end: Alignment.bottomRight,
                  ),
                ),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Row(
                      children: [
                        const Icon(
                          Icons.terminal_rounded,
                          color: mossMint,
                          size: 24,
                        ),
                        const SizedBox(width: 9),
                        const Expanded(child: Text('Codex', style: _headline)),
                        Text(
                          tr('实验版', 'Preview', 'Aperçu'),
                          style: _quiet.copyWith(color: mossMint),
                        ),
                      ],
                    ),
                    const SizedBox(height: 10),
                    Text(
                      tr(
                        '历史只读。打开一条对话，连接官方桌面窗口查看实时进度。',
                        'History is read-only. Open a chat to connect to the live desktop window.',
                        'Historique en lecture seule. Ouvrez une discussion pour voir la fenêtre en direct.',
                      ),
                      style: _quiet,
                    ),
                    const SizedBox(height: 15),
                    Wrap(
                      spacing: 7,
                      runSpacing: 7,
                      children: [
                        MemoryPill.icon(
                          key: const ValueKey('codex-local'),
                          selected: _listed && _node == local,
                          icon: const Icon(Icons.devices_rounded),
                          onPressed: _busy ? null : () => _select(local),
                          label: Text(_name(local)),
                        ),
                        for (final p in d.devices) _devicePill(p),
                      ],
                    ),
                  ],
                ),
              ),
              const SizedBox(height: 15),
              if (_listed) ...[
                Wrap(
                  spacing: 7,
                  runSpacing: 6,
                  children: [
                    for (final archived in [false, true])
                      MemoryPill(
                        selected: archived == _archived,
                        onPressed: _busy ? null : () => _filter(archived),
                        child: Text(
                          archived
                              ? tr('归档', 'Archived', 'Archives')
                              : tr('最近', 'Recent', 'Récentes'),
                        ),
                      ),
                  ],
                ),
                const SizedBox(height: 12),
              ],
            ],
          );
        }
        if (index > _threads.length) {
          if (!_listed) return const SizedBox.shrink();
          if (_nextThread != null) {
            return Center(
              child: MemoryPill(
                onPressed: _busy ? null : () => _list(more: true),
                child: Text(tr('更多对话', 'More chats', 'Autres discussions')),
              ),
            );
          }
          return _threads.isEmpty
              ? Text(
                  tr('没有可见对话', 'No visible chats', 'Aucune discussion visible'),
                  style: _quiet,
                )
              : const SizedBox.shrink();
        }
        final row = _threads[index - 1];
        final active = row.id == _opened?.id;
        final when =
            '${mossDay(c, row.updatedAt)}  ${mossClock(row.updatedAt)}';
        return Padding(
          padding: const EdgeInsets.only(bottom: 9),
          child: MossPress(
            key: ValueKey('codex-thread-${row.id}'),
            onTap: _busy ? null : () => _read(row),
            selected: active,
            child: DecoratedBox(
              decoration: BoxDecoration(
                borderRadius: BorderRadius.circular(19),
                color: active ? const Color(0xff213b51) : MemoryInk.glass,
                border: Border.all(
                  color: active ? mossGold : const Color(0x32bcdbf5),
                ),
              ),
              child: Padding(
                padding: const EdgeInsets.fromLTRB(16, 14, 13, 14),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      _title(row),
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                      style: _headline.copyWith(fontSize: 15),
                    ),
                    const SizedBox(height: 7),
                    Wrap(
                      spacing: 8,
                      runSpacing: 3,
                      children: [
                        if (row.project.isNotEmpty)
                          Text(
                            row.project,
                            style: _quiet.copyWith(color: mossSky),
                          ),
                        Text(when, style: _quiet),
                      ],
                    ),
                  ],
                ),
              ),
            ),
          ),
        );
      },
    );
  }

  Widget _detail(CodexThread thread) {
    final textTurns = _turns.where((e) => e.lines.isNotEmpty).toList();
    final lines = textTurns.expand((t) => t.lines);
    final tokens = lines.fold<int>(0, (n, line) => n + line.tokens);
    final summary = _digest ? codexDigest(_turns) : const <CodexExcerpt>[];
    final byId = {for (final t in _turns) t.id: t};
    final source = tr('你', 'You', 'Vous');
    final complete = _nextTurn == null && _issue == null && !_busy;
    final scope = tr(
      '已读 ${_turns.length} 轮 · 正文约 $tokens tokens',
      '${_turns.length} turns read · ~$tokens text tokens',
      '${_turns.length} tours lus · ~$tokens jetons de texte',
    );
    final short = summary
        .map((s) => '${s.role == 'user' ? source : 'Codex'} · ${s.text}')
        .join('\n\n');
    final range = complete
        ? tr('已到最早记录', 'Start of history', 'Début de l’historique')
        : tr('仅已加载部分', 'Loaded portion only', 'Partie chargée uniquement');
    final count = _digest ? summary.length : _turns.length;
    return ListView.builder(
      controller: _reader,
      key: ValueKey('codex-read-${thread.id}'),
      padding: const EdgeInsets.only(bottom: 30),
      itemCount: count + 2,
      itemBuilder: (_, index) {
        if (index == 0) {
          return Padding(
            padding: const EdgeInsets.only(bottom: 13),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  _title(thread),
                  style: _headline,
                  maxLines: 3,
                  overflow: TextOverflow.ellipsis,
                ),
                const SizedBox(height: 8),
                Text('$scope · $range', style: _quiet),
                const SizedBox(height: 12),
                Wrap(
                  spacing: 6,
                  runSpacing: 6,
                  children: [
                    if (!_archived)
                      MemoryPill.icon(
                        key: const ValueKey('codex-desktop'),
                        primary: true,
                        onPressed: _busy ? null : () => _desktop(thread),
                        icon: const Icon(Icons.desktop_windows_outlined),
                        label: Text(
                          _node == _deployment!.local
                              ? tr(
                                  '在桌面 App 打开',
                                  'Open in desktop app',
                                  'Ouvrir dans l’application',
                                )
                              : tr(
                                  '连接实时窗口',
                                  'Live window',
                                  'Fenêtre en direct',
                                ),
                        ),
                      ),
                    MemoryPill(
                      selected: !_digest,
                      onPressed: () => _project(false),
                      child: Text(tr('原文', 'Original', 'Original')),
                    ),
                    MemoryPill.icon(
                      key: const ValueKey('codex-compress'),
                      selected: _digest,
                      icon: const Icon(Icons.auto_awesome_rounded),
                      onPressed: textTurns.isEmpty || _busy
                          ? null
                          : () => _project(true),
                      label: Text(tr('本地压缩', 'Condense', 'Condenser')),
                    ),
                    if (_digest)
                      MemoryTool(
                        tooltip: tr(
                          '复制摘录',
                          'Copy excerpts',
                          'Copier les extraits',
                        ),
                        icon: const Icon(Icons.copy_rounded),
                        onPressed: () => _copy(
                          'Codex · ${_title(thread)}\n$scope · $range\n\n$short',
                        ),
                      ),
                  ],
                ),
                const SizedBox(height: 10),
                Text(
                  _digest
                      ? tr(
                          '按时间正序摘录首个要求和近期问答，省略处以 … 标注。点摘录查看该轮原文。',
                          'First request and recent exchanges, oldest first. Tap an excerpt to read the turn.',
                          'Première demande et échanges récents, par ordre chronologique. Touchez un extrait pour relire le tour.',
                        )
                      : tr(
                          '最近的轮次在上 · 仅展示提问与最终回复',
                          'Newest turns first · requests and final replies only',
                          'Tours récents en premier · demandes et réponses finales',
                        ),
                  style: _quiet.copyWith(color: _digest ? mossGold : mossMuted),
                ),
                if (_digest)
                  Text(
                    tr(
                      '${lines.length} 条正文 → ${summary.length} 条摘录 · ${summary.fold<int>(0, (n, s) => n + s.text.runes.length)} 字符',
                      '${lines.length} messages → ${summary.length} excerpts',
                      '${lines.length} messages → ${summary.length} extraits',
                    ),
                    style: _quiet,
                  ),
              ],
            ),
          );
        }
        if (index > count) {
          if (_nextTurn != null) {
            return Center(
              child: MemoryPill(
                key: const ValueKey('codex-older'),
                onPressed: _busy ? null : () => _read(thread, more: true),
                child: Text(
                  tr(
                    '读取更早的轮次',
                    'Load older turns',
                    'Charger les tours précédents',
                  ),
                ),
              ),
            );
          }
          return count == 0 && complete
              ? Text(tr('暂无文字记录', 'No text yet', 'Aucun texte'), style: _quiet)
              : const SizedBox.shrink();
        }
        if (!_digest) return _turnCard(_turns[index - 1]);
        final item = summary[index - 1];
        return MossPress(
          key: ValueKey('codex-excerpt-$index'),
          onTap: () => _original(byId[item.id]!),
          child: MemoryPanel(
            margin: const EdgeInsets.only(bottom: 10),
            child: Padding(
              padding: const EdgeInsets.all(16),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Row(
                    children: [
                      Expanded(
                        child: Text(
                          item.role == 'user' ? source : 'Codex',
                          style: _quiet.copyWith(
                            color: item.role == 'user' ? mossSky : mossMint,
                          ),
                        ),
                      ),
                      const Icon(
                        Icons.north_east_rounded,
                        size: 16,
                        color: mossGold,
                      ),
                    ],
                  ),
                  const SizedBox(height: 5),
                  Text(
                    item.text,
                    style: const TextStyle(color: mossWhite, height: 1.55),
                  ),
                ],
              ),
            ),
          ),
        );
      },
    );
  }

  Widget _turnCard(CodexTurn turn) {
    final status = switch (turn.status) {
      'interrupted' || 'inProgress' => tr(
        '存档状态 · 本轮未完结，实时进度请在 Codex 查看',
        'Unfinished in history · Check Codex for live progress',
        'Tour non finalisé dans l’historique · Voir Codex pour le suivi',
      ),
      'failed' => tr('存档状态 · 失败', 'Recorded as failed', 'Échec enregistré'),
      _ => '',
    };
    return MemoryPanel(
      margin: const EdgeInsets.only(bottom: 12),
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (turn.compacted)
              Text(
                tr('Codex 压缩记录', 'Codex compaction', 'Compression Codex'),
                style: _quiet,
              ),
            if (status.isNotEmpty)
              Text(status, style: _quiet.copyWith(color: mossGold)),
            if (!turn.compacted && turn.lines.isEmpty)
              Text(
                tr('本轮无公开文字', 'No visible text', 'Aucun texte visible'),
                style: _quiet,
              ),
            for (final line in turn.lines) ...[
              Padding(
                padding: const EdgeInsets.only(top: 6, bottom: 5),
                child: Text(
                  line.role == 'user' ? tr('你', 'You', 'Vous') : 'Codex',
                  style: _quiet.copyWith(
                    color: line.role == 'user' ? mossSky : mossMint,
                    fontWeight: FontWeight.w600,
                  ),
                ),
              ),
              SelectableText(
                line.text,
                style: const TextStyle(
                  color: mossWhite,
                  fontSize: 14,
                  height: 1.55,
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }
}
