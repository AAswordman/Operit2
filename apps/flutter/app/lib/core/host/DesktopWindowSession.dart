// ignore_for_file: file_names

/// Tracks main windows in launch order, including processes retained in the tray.
class DesktopWindowSession {
  final owners = <String, int>{};
  final visible = <String>{};
  final restore = <String>{};
  String? _lastClosed;
  int? _closedAt;

  /// Creates an empty desktop session.
  DesktopWindowSession();

  /// Reads a snapshot shared by the GUI processes of one installation.
  DesktopWindowSession.fromJson(Map<String, dynamic> json) {
    owners.addAll(Map<String, int>.from(json['owners'] as Map));
    visible.addAll((json['visible'] as List).cast<String>());
    restore.addAll((json['restore'] as List).cast<String>());
    _lastClosed = json['lastClosed'] as String?;
    _closedAt = json['closedAt'] as int?;
  }

  /// Persists the last close so adjacent events can be paired across processes.
  Map<String, Object?> toJson() => {
    'owners': owners,
    'visible': visible.toList(),
    'restore': restore.toList(),
    'lastClosed': _lastClosed,
    'closedAt': _closedAt,
  };

  /// Drops a dead owner without treating a crash as a user close.
  void release(String id) {
    owners.remove(id);
    visible.remove(id);
  }

  /// A launch or an explicit reopen ends the current sequence of closes.
  void show(String id) {
    visible.add(id);
    restore.remove(id);
    _lastClosed = null;
    _closedAt = null;
  }

  /// Adds both ends of each qualifying pair, even in chains longer than five seconds.
  void close(String id, int now) {
    if (!visible.remove(id)) return;
    final previous = _lastClosed;
    if (previous != null) {
      final gap = now - _closedAt!;
      if (gap >= 0 && gap <= 5000) restore.addAll([previous, id]);
    }
    _lastClosed = id;
    _closedAt = now;
  }

  /// Consumes one restore entry per launch, otherwise advances in registry order.
  String next(List<String> ids, String preferred) {
    restore.retainAll(ids);
    if (restore.isNotEmpty) return restore.first;
    if (visible.isEmpty) return preferred;
    final start = ids.indexOf(visible.last) + 1;
    for (var offset = 0; offset < ids.length; offset++) {
      final id = ids[(start + offset) % ids.length];
      if (!visible.contains(id)) return id;
    }
    return ids[start % ids.length];
  }
}
