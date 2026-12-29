// ignore_for_file: file_names

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:mime/mime.dart';
import 'package:operit2/core/device/DeviceSurfaceController.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';

import '../../common/markdown/OutputFileActions.dart';
import '../chat/components/workspace/device/WorkspaceDeviceSurfaceContent.dart';
import '../chat/components/workspace/device/WorkspaceDeviceSurfacePicker.dart';

String mossBrowserLabel(BuildContext context) =>
    switch (Localizations.localeOf(context).languageCode) {
      'zh' => '浏览器',
      'fr' => 'Navigateur',
      _ => 'Browser',
    };

/// Coordinates remote browser selection and screenshot state for Moss sidebar entries.
class MossBrowserController extends ChangeNotifier {
  MossBrowserController();

  static final MossBrowserController instance = MossBrowserController();

  WorkspaceDeviceSurfaceSelection? _selection;
  Uint8List? _screenshot;
  bool _opening = false;

  WorkspaceDeviceSurfaceSelection? get selection => _selection;
  Uint8List? get screenshot => _screenshot;
  bool get opening => _opening;

  String? get title {
    final surface = _selection?.surface;
    if (surface == null) return null;
    return surface.title.isEmpty ? surface.packageName : surface.title;
  }

  void _select(WorkspaceDeviceSurfaceSelection selection) {
    if (selection.owner.nodeId != _selection?.owner.nodeId ||
        selection.surface.windowId != _selection?.surface.windowId) {
      _screenshot = null;
    }
    _selection = selection;
    notifyListeners();
  }

  Future<void> choose(
    BuildContext context, {
    required GeneratedCoreProxyClients clients,
  }) async {
    if (_opening) return;
    _opening = true;
    notifyListeners();
    try {
      final selection = await showWorkspaceDeviceSurfacePicker(
        context,
        clients: clients,
        browserWindowsOnly: true,
      );
      if (selection == null || !context.mounted) return;
      _select(selection);
      await _openSelected(context, selection, clients: clients);
    } finally {
      _opening = false;
      notifyListeners();
    }
  }

  /// Open a concrete owner/window pair directly from the sidebar inventory.
  Future<void> openWindow(
    BuildContext context,
    WorkspaceDeviceSurfaceSelection selection, {
    required GeneratedCoreProxyClients clients,
  }) async {
    if (_opening) return;
    _opening = true;
    try {
      _select(selection);
      await _openSelected(context, selection, clients: clients);
    } finally {
      _opening = false;
      notifyListeners();
    }
  }

  Future<void> _openSelected(
    BuildContext context,
    WorkspaceDeviceSurfaceSelection selection, {
    required GeneratedCoreProxyClients clients,
  }) {
    final surface = selection.surface;
    final windowTitle = surface.title.isEmpty
        ? surface.packageName
        : surface.title;
    return Navigator.of(context, rootNavigator: true).push<void>(
      MaterialPageRoute<void>(
        builder: (routeContext) => _MossBrowserSurface(
          selection: selection,
          title: windowTitle,
          clients: clients,
          onReselectBrowser: () async {
            final target = await showWorkspaceDeviceWindowPicker(
              routeContext,
              nodeId: selection.owner.nodeId,
              windowId: _selection?.surface.windowId,
              clients: clients,
              browserWindowsOnly: true,
            );
            if (target == null || !routeContext.mounted) return null;
            final selected = WorkspaceDeviceSurfaceSelection(
              selection.owner,
              target,
            );
            _select(selected);
            return selected;
          },
          onBrowserScreenshot: (bytes) async {
            _screenshot = bytes;
            notifyListeners();
            await showScreenshot(routeContext, bytes);
          },
        ),
      ),
    );
  }

  Future<void> showScreenshot(BuildContext context, [Uint8List? bytes]) {
    final imageBytes = bytes ?? _screenshot;
    if (imageBytes == null) return Future<void>.value();
    return showBrowserScreenshot(context, imageBytes);
  }
}

String _label(BuildContext context, String zh, String en, String fr) =>
    switch (Localizations.localeOf(context).languageCode) {
      'zh' => zh,
      'fr' => fr,
      _ => en,
    };

/// A previously captured image is independent of any current input lease.
Future<void> showBrowserScreenshot(BuildContext context, Uint8List bytes) {
  final mime = lookupMimeType('', headerBytes: bytes);
  if (mime != 'image/jpeg' && mime != 'image/png') {
    final error = _label(context, '浏览器返回了无效截图',
        'Invalid browser screenshot', 'Capture du navigateur invalide');
    ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(error)));
    return Future<void>.value();
  }
  final extension = mime == 'image/png' ? 'png' : 'jpg';
  return showOutputImagePreview(
    context,
    read: () => bytes,
    name: 'moss_browser_${DateTime.now().millisecondsSinceEpoch}.$extension',
    mime: mime!,
    title: _label(context, '浏览器截图', 'Browser screenshot', 'Capture du navigateur'),
  );
}

/// These hosts surface native capture errors as strings through Core Link.
enum MossCaptureFailure {
  encoder,
  display,
  windowClosed,
  unavailable,
  denied;

  static MossCaptureFailure? parse(String message) {
    final text = message.toLowerCase();
    if (text.contains('h.264 encoder') || text.contains('h264 encoder')) {
      return encoder;
    }
    if (text.contains('window has ended') ||
        text.contains('window closed') ||
        text.contains('window preview was closed')) {
      return windowClosed;
    }
    if (text.contains('x11 request failed') ||
        text.contains('x11 display is unavailable') ||
        text.contains('cannot be matched to one native x11 client')) {
      return display;
    }
    if (text.contains('chrome is unavailable') ||
        text.contains('invalid moss browser target')) {
      return unavailable;
    }
    if (text.contains('route_permission_denied') ||
        text.contains('permission denied')) {
      return denied;
    }
    return null;
  }

  String describe(BuildContext context) => switch (this) {
    encoder => _label(context, '来源设备缺少可用的 H.264 编码器，无法开启实时视频',
        'No H.264 encoder on the source device. Live video is unavailable.',
        'Pas d’encodeur H.264 disponible sur la source. Vidéo indisponible.'),
    display => _label(context, '来源设备无法采集 X11 画面，请检查显示会话和窗口',
        'X11 capture failed. Check the source display session and window.',
        'Échec de capture X11. Vérifiez la session et la fenêtre sources.'),
    windowClosed => _label(context, '原窗口已关闭，请重新选择',
        'Window closed. Select another window.', 'Fenêtre fermée. Choisissez une autre fenêtre.'),
    unavailable => _label(context, '来源设备的浏览器预览不可用',
        'Browser preview unavailable on source', 'Aperçu indisponible sur la source'),
    denied => _label(context, '来源设备未授权此操作', 'Permission denied by source',
        'Accès refusé par la source'),
  };
}

/// The shared viewer owns the controller lifetime and the input channel.
/// Only its control state can confirm a manual takeover.
class _MossBrowserSurface extends StatefulWidget {
  const _MossBrowserSurface({
    required this.selection,
    required this.title,
    required this.clients,
    required this.onReselectBrowser,
    required this.onBrowserScreenshot,
  });

  final WorkspaceDeviceSurfaceSelection selection;
  final String title;
  final GeneratedCoreProxyClients clients;
  final Future<WorkspaceDeviceSurfaceSelection?> Function() onReselectBrowser;
  final Future<void> Function(Uint8List) onBrowserScreenshot;

  @override
  State<_MossBrowserSurface> createState() => _MossBrowserSurfaceState();
}

class _MossBrowserSurfaceState extends State<_MossBrowserSurface> {
  late final _surface = DeviceSurfaceController(
    nodeId: widget.selection.owner.nodeId,
    windowId: widget.selection.surface.windowId,
    clients: widget.clients,
    useSnapshots: true,
  );

  String _status(BuildContext context) {
    final error = _surface.error;
    if (error != null) {
      final reason = MossCaptureFailure.parse(error);
      if (reason != null) return reason.describe(context);
      return _label(context, '获取画面失败，未接管', 'Capture failed · No control',
          'Échec de capture · Sans contrôle');
    }
    if (_surface.controlError != null) {
      final reason = MossCaptureFailure.parse(_surface.controlError!);
      final failed = _label(context, '接管失败', 'Control failed', 'Échec du contrôle');
      return '$failed · ${reason?.describe(context) ?? _surface.controlError}';
    }
    if (_surface.releasingControl) {
      return _label(context, '正在释放控制', 'Releasing control', 'Fin du contrôle');
    }
    if (_surface.connectingControl) {
      return _label(context, '正在请求接管', 'Requesting control', 'Demande de contrôle');
    }
    if (_surface.controlling) {
      return _label(context, '手动控制中', 'Manual control active', 'Contrôle manuel actif');
    }
    return _label(context, '仅查看 · 未接管', 'View only · No control', 'Affichage seul');
  }

  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        Expanded(
          child: WorkspaceDeviceSurfaceContent(
            owner: widget.selection.owner,
            windowId: widget.selection.surface.windowId,
            title: widget.title,
            createController: (_, _) => _surface,
            onReselectBrowser: widget.onReselectBrowser,
            onBrowserScreenshot: widget.onBrowserScreenshot,
          ),
        ),
        Material(
          color: Theme.of(context).colorScheme.surfaceContainer,
          child: SafeArea(
            top: false,
            child: ListenableBuilder(
              listenable: _surface,
              builder: (context, _) => Semantics(
                liveRegion: true,
                child: Container(
                  width: double.infinity,
                  padding: const EdgeInsets.symmetric(vertical: 5, horizontal: 12),
                  child: Text(
                    _status(context),
                    textAlign: TextAlign.center,
                    maxLines: 3,
                    overflow: TextOverflow.ellipsis,
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }
}
