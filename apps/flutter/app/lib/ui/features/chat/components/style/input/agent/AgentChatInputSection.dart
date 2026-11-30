// ignore_for_file: file_names

import 'dart:async';
import 'dart:convert';

import 'package:desktop_drop/desktop_drop.dart';
import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart';

import '../../../../../../../core/logging/ClientLogger.dart';
import '../../../../../../../core/application/PluginHotReload.dart';
import '../../../../../../common/contributions/ToolPkgChatUiCatalog.dart';
import '../../../../../../main/navigation/ToolPkgCatalogChangeBus.dart';
import '../../../../../../../core/proxy/generated/CoreProxyModels.g.dart'
    as core_proxy;
import '../../../../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../../../../l10n/generated/app_localizations.dart';
import '../../../../../../common/layout/OverlayGeometry.dart';
import '../../../../../../theme/OperitTheme.dart';
import '../../../../../settings/model/ProviderLogo.dart';
import '../../../../voice_input/ChatVoiceInputCard.dart';
import '../../../../voice_input/ChatVoiceInputSession.dart';
import '../../../../viewmodel/ChatViewModel.dart';
import '../../../ChatLayoutMetrics.dart';
import '../common/AttachmentPackageSelectorDialog.dart';
import '../common/ChatAttachmentImagePreview.dart';
import '../common/ChatAttachmentMenuPopup.dart';
import '../common/ChatComposerSendActionMenu.dart';
import '../common/ChatComposerSlotHost.dart';
import '../common/ChatInputEnterShortcuts.dart';
import '../common/ChatMentionSuggestionPopup.dart';
import '../common/ChatPendingMessageQueuePanel.dart';
import '../common/ChatPastedImageHandler.dart';
import '../common/InputProcessingStatusLane.dart';
import '../common/PendingQueueMessageItem.dart';
import 'AgentInputMenuPopup.dart';
import 'AgentModelSelectorPopup.dart';

class AgentChatInputSection extends StatefulWidget {
  /// Creates the Agent composer with the shared registered attachment menu.
  const AgentChatInputSection({
    super.key,
    this.hintSuffix = '',
    this.hostMissing = false,
    required this.controller,
    required this.focusNode,
    required this.isLoading,
    required this.inputState,
    this.mentionSuggestionPanel,
    required this.viewModel,
    required this.currentChatId,
    required this.onSendMessage,
    required this.onQueueMessage,
    this.onGuideMessage,
    this.onInterruptAndSendMessage,
    required this.onCancelMessage,
    required this.voiceInput,
    this.pendingQueueMessages = const <PendingQueueMessageItem>[],
    this.isPendingQueueExpanded = true,
    this.onPendingQueueExpandedChange,
    this.onDeletePendingQueueMessage,
    this.onEditPendingQueueMessage,
    this.onSendPendingQueueMessage,
    this.onGuidePendingQueueMessage,
    this.attachments = const <AttachmentInfo>[],
    this.onRemoveAttachment,
    this.onPreviewAttachment,
    this.onAttachImage,
    this.onTakePhoto,
    this.onPluginAttachment,
    this.onAttachFile,
    this.onAttachFiles,
    this.onPasteImages,
    this.onAttachScreenContent,
    this.onAttachNotifications,
    this.onAttachLocation,
    this.onAttachPackage,
    this.onSettings,
    this.onModelSelector,
    this.onMentionEnter,
    this.onMentionKeyEvent,
  });

  final String hintSuffix;
  final bool hostMissing;
  final TextEditingController controller;
  final FocusNode focusNode;
  final bool isLoading;
  final core_proxy.InputProcessingState inputState;
  final Widget? mentionSuggestionPanel;
  final ChatViewModel viewModel;
  final String? currentChatId;
  final VoidCallback onSendMessage;
  final VoidCallback onQueueMessage;
  final VoidCallback? onGuideMessage;
  final VoidCallback? onInterruptAndSendMessage;
  final VoidCallback onCancelMessage;
  final ChatVoiceInputSession voiceInput;
  final List<PendingQueueMessageItem> pendingQueueMessages;
  final bool isPendingQueueExpanded;
  final ValueChanged<bool>? onPendingQueueExpandedChange;
  final ValueChanged<int>? onDeletePendingQueueMessage;
  final ValueChanged<int>? onEditPendingQueueMessage;
  final ValueChanged<int>? onSendPendingQueueMessage;
  final ValueChanged<int>? onGuidePendingQueueMessage;
  final List<AttachmentInfo> attachments;
  final ValueChanged<String>? onRemoveAttachment;
  final ValueChanged<AttachmentInfo>? onPreviewAttachment;
  final VoidCallback? onAttachImage;
  final VoidCallback? onTakePhoto;
  final ChatAttachmentCompletion? onPluginAttachment;
  final VoidCallback? onAttachFile;
  final ValueChanged<List<String>>? onAttachFiles;
  final ValueChanged<List<PastedImageAttachmentPayload>>? onPasteImages;
  final VoidCallback? onAttachScreenContent;
  final VoidCallback? onAttachNotifications;
  final VoidCallback? onAttachLocation;
  final ValueChanged<String>? onAttachPackage;
  final VoidCallback? onSettings;
  final VoidCallback? onModelSelector;
  final bool Function()? onMentionEnter;
  final KeyEventResult Function(KeyEvent event)? onMentionKeyEvent;

  @override
  State<AgentChatInputSection> createState() => _AgentChatInputSectionState();
}

class _AgentChatInputSectionState extends State<AgentChatInputSection>
    with WidgetsBindingObserver {
  final LayerLink _modelPopupLink = LayerLink();
  final LayerLink _inputMenuPopupLink = LayerLink();
  final GlobalKey _modelPopupTargetKey = GlobalKey();
  final GlobalKey _inputMenuPopupTargetKey = GlobalKey();
  final GlobalKey _attachmentPopupTargetKey = GlobalKey();
  OverlayEntry? _modelPopupEntry;
  OverlayEntry? _inputMenuPopupEntry;
  int _inputMenuContextGeneration = 0;
  OverlayEntry? _attachmentPopupEntry;
  final GlobalKey _modelPopupWidgetKey = GlobalKey();
  final GlobalKey<InputMenuPopupTransitionState> _inputMenuTransitionKey =
      GlobalKey<InputMenuPopupTransitionState>();
  int _inputMenuOverlayGeneration = 0;
  bool _inputMenuClosing = false;
  StreamSubscription<
    Map<core_proxy.FunctionType, core_proxy.FunctionModelBinding>
  >?
  _modelBindingSubscription;
  StreamSubscription<String>? _chatModelSubscription;
  StreamSubscription<List<core_proxy.ProviderProfile>>?
  _modelProfilesSubscription;
  StreamSubscription<void>? _modelCatalogSubscription;
  int _modelLabelGeneration = 0;
  int _modelRefreshContext = 0;
  bool _modelRefreshRunning = false;
  bool _modelRefreshPending = false;
  int _modelSettingsRevision = 0;
  List<core_proxy.ProviderProfile> _modelProfiles = const [];
  bool _draggingFiles = false;
  bool _inputExpanded = false;
  String _modelLabel = '';
  String _modelProviderTypeId = '';
  String? _modelProviderPluginPackageName;
  String _modelProviderName = '';

  /// Starts input listeners and observes viewport metric changes.
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    widget.controller.addListener(_handleInputChanged);
    _watchCurrentModelLabel();
    PluginHotReload.revision.addListener(_requestModelRefresh);
  }

  /// Expires input menu requests when the actual chat or runtime owner changes.
  @override
  void didUpdateWidget(covariant AgentChatInputSection oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.currentChatId != widget.currentChatId ||
        oldWidget.viewModel != widget.viewModel) {
      // A new conversation must not queue behind the previous conversation's lookup.
      _modelRefreshContext++;
      _modelRefreshRunning = false;
      _inputMenuContextGeneration++;
      _dismissInputMenuPopup();
      _dismissModelSettingsPopup();
      if (oldWidget.viewModel != widget.viewModel) {
        _modelBindingSubscription?.cancel();
        _chatModelSubscription?.cancel();
        _modelProfilesSubscription?.cancel();
        _modelCatalogSubscription?.cancel();
        _watchCurrentModelLabel();
      }
      _requestModelRefresh();
    }
    if (oldWidget.controller != widget.controller) {
      oldWidget.controller.removeListener(_handleInputChanged);
      widget.controller.addListener(_handleInputChanged);
    }
  }

  void _handleInputChanged() {
    if (mounted) {
      setState(() {});
    }
  }

  /// Rebuilds open popups after the viewport finishes relayout.
  @override
  void didChangeMetrics() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _markOpenPopupsForBuild();
    });
  }

  /// Invalidates the placement of every open input popup.
  void _markOpenPopupsForBuild() {
    _modelPopupEntry?.markNeedsBuild();
    _inputMenuPopupEntry?.markNeedsBuild();
    _attachmentPopupEntry?.markNeedsBuild();
  }

  /// Toggles the input height while preserving the active draft and focus.
  void _toggleInputExpansion() {
    setState(() {
      _inputExpanded = !_inputExpanded;
    });
    widget.focusNode.requestFocus();
  }

  void _toggleSettingsPopup() {
    widget.onModelSelector?.call();
    if (_modelPopupEntry == null) {
      _dismissInputMenuPopup();
      _dismissAttachmentPopup();
      _showModelSettingsPopup();
    } else {
      _dismissModelSettingsPopup();
    }
    setState(() {});
  }

  void _openInputMenuPopup() {
    widget.onSettings?.call();
    if (_inputMenuPopupEntry == null) {
      _dismissModelSettingsPopup();
      _dismissAttachmentPopup();
      _showInputMenuPopup();
      if (mounted) {
        setState(() {});
      }
    } else if (_inputMenuClosing) {
      _inputMenuClosing = false;
      _inputMenuTransitionKey.currentState?.cancelDismiss();
      if (mounted) {
        setState(() {});
      }
    } else {
      _dismissInputMenuPopupAnimated();
    }
  }

  void _openAttachmentPopup() {
    if (_attachmentPopupEntry == null) {
      _dismissModelSettingsPopup();
      _dismissInputMenuPopup();
      _showAttachmentPopup();
    } else {
      _dismissAttachmentPopup();
    }
  }

  void _showModelSettingsPopup() {
    final overlay = Overlay.of(context);
    _modelPopupEntry = OverlayEntry(
      builder: (context) {
        final placement = _popupPlacement(
          context,
          targetKey: _modelPopupTargetKey,
          alignEnd: false,
          maxWidth: 300,
        );
        return Stack(
          children: <Widget>[
            Positioned.fill(
              child: Listener(
                behavior: HitTestBehavior.opaque,
                onPointerDown: (_) => _dismissModelSettingsPopup(),
                child: const SizedBox.expand(),
              ),
            ),
            Positioned(
              left: placement.left,
              bottom: placement.bottom,
              width: placement.width,
              child: GestureDetector(
                behavior: HitTestBehavior.opaque,
                onTap: () {},
                child: ConstrainedBox(
                  constraints: BoxConstraints(maxHeight: placement.maxHeight),
                  child: AgentModelSelectorPopup(
                    key: _modelPopupWidgetKey,
                    viewModel: widget.viewModel,
                    currentChatId: widget.currentChatId,
                    settingsRevision: _modelSettingsRevision,
                    onDismiss: _dismissModelSettingsPopup,
                    onModelChanged: _handleModelChanged,
                  ),
                ),
              ),
            ),
          ],
        );
      },
    );
    overlay.insert(_modelPopupEntry!);
  }

  /// Opens the shared registered context menu for this exact composer generation.
  void _showInputMenuPopup() {
    final overlay = Overlay.of(context);
    final viewModel = widget.viewModel;
    final chatId = widget.currentChatId;
    final generation = ++_inputMenuContextGeneration;
    ++_inputMenuOverlayGeneration;
    _inputMenuClosing = false;

    /// Keeps detached presentations owned by this exact live composer context.
    bool isChatContextCurrent() =>
        mounted &&
        generation == _inputMenuContextGeneration &&
        widget.viewModel == viewModel &&
        widget.currentChatId == chatId;
    _inputMenuPopupEntry = OverlayEntry(
      builder: (context) {
        final placement = _popupPlacement(
          context,
          targetKey: _inputMenuPopupTargetKey,
          alignEnd: true,
          maxWidth: 280,
          maxAllowedHeight: 380,
        );
        return Stack(
          children: <Widget>[
            Positioned.fill(
              child: Listener(
                behavior: HitTestBehavior.opaque,
                onPointerDown: (_) => _dismissInputMenuPopupAnimated(),
                child: const SizedBox.expand(),
              ),
            ),
            Positioned(
              left: placement.left,
              bottom: placement.bottom,
              width: placement.width,
              child: GestureDetector(
                behavior: HitTestBehavior.opaque,
                onTap: () {},
                child: InputMenuPopupTransition(
                  key: _inputMenuTransitionKey,
                  alignment: Alignment.bottomRight,
                  child: ConstrainedBox(
                    constraints: BoxConstraints(maxHeight: placement.maxHeight),
                    child: AgentInputMenuPopup(
                      viewModel: viewModel,
                      currentChatId: chatId,
                      onDismiss: _dismissInputMenuPopup,
                      isChatContextCurrent: isChatContextCurrent,
                      showNativeStatistics: false,
                    ),
                  ),
                ),
              ),
            ),
          ],
        );
      },
    );
    overlay.insert(_inputMenuPopupEntry!);
  }

  void _showAttachmentPopup() {
    final overlay = Overlay.of(context);
    _attachmentPopupEntry = OverlayEntry(
      builder: (context) {
        final placement = _popupPlacement(
          context,
          targetKey: _attachmentPopupTargetKey,
          alignEnd: true,
          maxWidth: 200,
        );
        return Stack(
          children: <Widget>[
            Positioned.fill(
              child: Listener(
                behavior: HitTestBehavior.opaque,
                onPointerDown: (_) => _dismissAttachmentPopup(),
                child: const SizedBox.expand(),
              ),
            ),
            Positioned(
              left: placement.left,
              bottom: placement.bottom,
              width: placement.width,
              child: GestureDetector(
                behavior: HitTestBehavior.opaque,
                onTap: () {},
                child: ConstrainedBox(
                  constraints: BoxConstraints(maxHeight: placement.maxHeight),
                  child: ChatAttachmentMenuPopup(
                    clients: widget.viewModel.clients,
                    chatId: widget.currentChatId,
                    onDismiss: _dismissAttachmentPopup,
                    onAttachmentResult: widget.onPluginAttachment,
                    onAttachImage: _runAttachmentAction(widget.onAttachImage),
                    onTakePhoto: _runAttachmentAction(widget.onTakePhoto),
                    onAttachFile: _runAttachmentAction(widget.onAttachFile),
                    onAttachScreenContent: _runAttachmentAction(
                      widget.onAttachScreenContent,
                    ),
                    onAttachNotifications: _runAttachmentAction(
                      widget.onAttachNotifications,
                    ),
                    onAttachLocation: _runAttachmentAction(
                      widget.onAttachLocation,
                    ),
                    onAttachPackage: _showAttachmentPackageSelector,
                  ),
                ),
              ),
            ),
          ],
        );
      },
    );
    overlay.insert(_attachmentPopupEntry!);
  }

  void _setDraggingFiles(bool dragging) {
    if (_draggingFiles == dragging) {
      return;
    }
    setState(() {
      _draggingFiles = dragging;
    });
  }

  void _watchCurrentModelLabel() {
    final clients = widget.viewModel.clients;
    try {
      _modelBindingSubscription = clients.preferencesFunctionalConfigManager
          .functionModelBindingFlow()
          .listen((bindings) {
            _requestModelRefresh();
          }, onError: _logModelLabelError);
      _modelProfilesSubscription = clients.preferencesModelConfigManager
          .getProviderProfilesFlow()
          .listen((profiles) {
            _modelProfiles = profiles;
            _requestModelRefresh();
          }, onError: _logModelLabelError);
      _chatModelSubscription = widget.viewModel.chatCore
          .chatHistoriesFlow()
          .map(
            (histories) => jsonEncode(
              histories
                  .where((history) => history.id == widget.currentChatId)
                  .map((history) => history.pluginExtensions)
                  .toList(),
            ),
          )
          .distinct()
          .listen((_) => _requestModelRefresh(), onError: _logModelLabelError);
      _modelCatalogSubscription = ToolPkgCatalogChangeBus.listen(
        _requestModelRefresh,
      );
      _requestModelRefresh();
    } catch (error, stackTrace) {
      _logModelLabelError(error, stackTrace);
    }
  }

  /// Refreshes open model controls in place and reloads the actual chat binding.
  void _requestModelRefresh() {
    if (!mounted) return;
    _modelLabelGeneration++;
    _modelRefreshPending = true;
    _modelSettingsRevision++;
    _modelPopupEntry?.markNeedsBuild();
    if (_modelRefreshRunning) return;
    _modelRefreshRunning = true;
    final context = _modelRefreshContext;
    unawaited(Future<void>.microtask(() => _drainModelRefreshes(context)));
  }

  /// Serializes subscription bursts and resolves only the latest pending selection.
  Future<void> _drainModelRefreshes(int context) async {
    try {
      while (mounted &&
          context == _modelRefreshContext &&
          _modelRefreshPending) {
        _modelRefreshPending = false;
        await _refreshCurrentModelLabel(_modelLabelGeneration);
      }
    } finally {
      if (context == _modelRefreshContext) _modelRefreshRunning = false;
    }
  }

  void _logModelLabelError(Object error, StackTrace stackTrace) {
    ClientLogger.w(
      'Unable to observe current model label',
      tag: 'AgentChatInputSection',
      error: error,
      stackTrace: stackTrace,
    );
  }

  /// Resolves display metadata from the same owner and model rule as execution.
  Future<void> _refreshCurrentModelLabel(int generation) async {
    if (!mounted) return;
    setState(() {
      _modelLabel = '加载中...';
      _modelProviderTypeId = '';
      _modelProviderName = '';
      _modelProviderPluginPackageName = null;
    });
    try {
      final clients = widget.viewModel.clients;
      final selection = await ToolPkgChatUiCatalog(
        clients: clients,
      ).loadModelSelection(chatId: widget.currentChatId);
      final catalogEntries = await clients.application
          .getProviderCatalogEntries();
      if (!mounted || generation != _modelLabelGeneration) return;
      final binding = selection.singleBinding;
      core_proxy.ProviderProfile? boundProvider;
      for (final provider in _modelProfiles) {
        if (provider.id == binding?.providerId &&
            provider.models.any((model) => model.id == binding?.modelId)) {
          boundProvider = provider;
          break;
        }
      }
      setState(() {
        _modelLabel = selection.label;
        _modelProviderTypeId = boundProvider?.providerTypeId ?? '';
        _modelProviderName = boundProvider?.name ?? '';
        _modelProviderPluginPackageName = ProviderLogo.pluginPackageOf(
          catalogEntries,
          _modelProviderTypeId,
        );
      });
    } catch (error, stackTrace) {
      if (!mounted || generation != _modelLabelGeneration) return;
      setState(() {
        _modelLabel = '模型配置不可用';
        _modelProviderTypeId = '';
        _modelProviderName = '';
        _modelProviderPluginPackageName = null;
      });
      _logModelLabelError(error, stackTrace);
    }
  }

  /// Reloads authoritative selection after this conversation's model changes.
  void _handleModelChanged(
    String modelId, {
    String? providerTypeId,
    String? providerName,
  }) {
    _requestModelRefresh();
  }

  VoidCallback? _runAttachmentAction(VoidCallback? action) {
    if (action == null) {
      return null;
    }
    return () {
      action();
      _dismissAttachmentPopup();
    };
  }

  Future<void> _showAttachmentPackageSelector() async {
    _dismissAttachmentPopup();
    final packageName = await showAttachmentPackageSelectorDialog(
      context: context,
      viewModel: widget.viewModel,
    );
    if (packageName == null || packageName.trim().isEmpty) {
      return;
    }
    widget.onAttachPackage?.call(packageName);
  }

  /// Places popups using the anchor and dimensions of their owning Overlay.
  _PopupPlacement _popupPlacement(
    BuildContext context, {
    required GlobalKey targetKey,
    required bool alignEnd,
    required double maxWidth,
    double maxAllowedHeight = 420.0,
  }) {
    final mediaQuery = MediaQuery.of(context);
    final overlaySize = overlaySizeOf(context);
    final horizontalPadding = 12.0 + mediaQuery.padding.left;
    final rightPadding = 12.0 + mediaQuery.padding.right;
    final availableWidth = overlaySize.width - horizontalPadding - rightPadding;
    final width = availableWidth < maxWidth ? availableWidth : maxWidth;
    final targetRect = _targetRect(targetKey);
    final targetLeft = targetRect.left;
    final targetRight = targetRect.right;
    final desiredLeft = alignEnd ? targetRight - width : targetLeft;
    final maxLeft = overlaySize.width - rightPadding - width;
    final left = desiredLeft.clamp(horizontalPadding, maxLeft).toDouble();
    final targetTop = targetRect.top;
    final bottom = overlaySize.height - targetTop + 8;
    final maxHeight = (targetTop - mediaQuery.padding.top - 20).clamp(
      96.0,
      maxAllowedHeight,
    );
    return _PopupPlacement(
      left: left,
      bottom: bottom,
      width: width,
      maxHeight: maxHeight.toDouble(),
    );
  }

  /// Reads the anchor rectangle in the popup Overlay coordinate space.
  Rect _targetRect(GlobalKey targetKey) {
    final renderObject = targetKey.currentContext?.findRenderObject();
    if (renderObject is! RenderBox || !renderObject.hasSize) {
      throw StateError('Popup target is not laid out.');
    }
    return overlayTargetRectOf(context, renderObject);
  }

  void _dismissModelSettingsPopup({bool rebuild = true}) {
    final wasOpen = _modelPopupEntry != null;
    _modelPopupEntry?.remove();
    _modelPopupEntry = null;
    // During dispose() the element is already defunct, so a rebuild must not be requested.
    if (rebuild && wasOpen && mounted) {
      setState(() {});
    }
  }

  /// Plays the reverse exit transition before removing the input menu overlay.
  void _dismissInputMenuPopupAnimated() {
    if (_inputMenuPopupEntry == null || _inputMenuClosing) {
      return;
    }
    final generation = _inputMenuOverlayGeneration;
    _inputMenuClosing = true;
    if (mounted) {
      setState(() {});
    }
    final transition = _inputMenuTransitionKey.currentState;
    if (transition == null) {
      _removeInputMenuPopupImmediately();
      return;
    }
    unawaited(
      transition.dismiss().whenComplete(() {
        if (!mounted ||
            generation != _inputMenuOverlayGeneration ||
            !_inputMenuClosing) {
          return;
        }
        _removeInputMenuPopupImmediately();
      }),
    );
  }

  /// Removes only the input menu overlay, preserving its pending result handler.
  void _dismissInputMenuPopup() {
    _removeInputMenuPopupImmediately();
  }

  void _removeInputMenuPopupImmediately({bool notify = true}) {
    final wasOpen = _inputMenuPopupEntry != null;
    _inputMenuOverlayGeneration++;
    _inputMenuClosing = false;
    _inputMenuPopupEntry?.remove();
    _inputMenuPopupEntry = null;
    if (notify && wasOpen && mounted) {
      setState(() {});
    }
  }

  void _dismissAttachmentPopup() {
    _attachmentPopupEntry?.remove();
    _attachmentPopupEntry = null;
  }

  /// Releases listeners, viewport observation, and open popup entries.
  @override
  void dispose() {
    _inputMenuContextGeneration++;
    WidgetsBinding.instance.removeObserver(this);
    widget.controller.removeListener(_handleInputChanged);
    _modelBindingSubscription?.cancel();
    _chatModelSubscription?.cancel();
    _modelProfilesSubscription?.cancel();
    _modelCatalogSubscription?.cancel();
    PluginHotReload.revision.removeListener(_requestModelRefresh);
    _modelLabelGeneration++;
    _dismissModelSettingsPopup(rebuild: false);
    _removeInputMenuPopupImmediately(notify: false);
    _dismissAttachmentPopup();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final themePreferenceSnapshot = OperitTheme.of(
      context,
    ).themePreferenceSnapshot;
    final voiceTextStyle =
        Theme.of(context).textTheme.bodyMedium?.copyWith(height: 20 / 14) ??
        const TextStyle(fontSize: 14, height: 20 / 14);
    final processing = widget.isLoading || widget.inputState.isProcessing;
    final hasDraftText = widget.controller.text.trim().isNotEmpty;
    final canSendMessage = hasDraftText || widget.attachments.isNotEmpty;
    final showCancelAction = processing && !hasDraftText;
    final showQueueAction = processing && hasDraftText;

    return Material(
      color: Colors.transparent,
      child: Align(
        alignment: Alignment.bottomCenter,
        child: ConstrainedBox(
          constraints: BoxConstraints(
            maxWidth: themePreferenceSnapshot.bubbleWideLayoutEnabled
                ? chatWideContentMaxWidth
                : chatContentMaxWidth,
          ),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              if (widget.currentChatId != null)
                ChatComposerSlotHost(
                  viewModel: widget.viewModel,
                  chatId: widget.currentChatId!,
                  isProcessing: processing,
                  pendingQueueCount: widget.pendingQueueMessages.length,
                ),
              if (widget.pendingQueueMessages.isNotEmpty)
                ChatPendingMessageQueuePanel(
                  queuedMessages: widget.pendingQueueMessages,
                  expanded: widget.isPendingQueueExpanded,
                  onExpandedChange: widget.onPendingQueueExpandedChange,
                  onDeleteMessage: widget.onDeletePendingQueueMessage,
                  onEditMessage: widget.onEditPendingQueueMessage,
                  onSendMessage: widget.onSendPendingQueueMessage,
                  onGuideMessage: widget.onGuidePendingQueueMessage,
                  canGuide: processing,
                ),
              ChatMentionSuggestionPopup(
                panel: widget.mentionSuggestionPanel,
                dismissBehavior: HitTestBehavior.translucent,
                child: ThemeComposerCard(
                  inputStyle: ThemePreferenceDefaults.INPUT_STYLE_AGENT,
                  floating: themePreferenceSnapshot.chatInputFloating,
                  transparentSurface:
                      themePreferenceSnapshot.transparentSurfaceEnabled,
                  backgroundColor:
                      themePreferenceSnapshot.inputBackgroundColor != null
                      ? Color(themePreferenceSnapshot.inputBackgroundColor!)
                      : null,
                  roundedCorners:
                      themePreferenceSnapshot.inputRoundedCornersEnabled,
                  imageStyle: buildThemeInputImageStyle(
                    themePreferenceSnapshot,
                  ),
                  child: ChatVoiceInputSwitcher(
                    session: widget.voiceInput,
                    textStyle: voiceTextStyle,
                    textOrigin: themeAgentComposerTextOrigin,
                    surfaceBottomInset: themeComposerBottomInset(
                      insets: themeAgentComposerInsets,
                      floating: themePreferenceSnapshot.chatInputFloating,
                      systemBottomInset: MediaQuery.paddingOf(context).bottom,
                    ),
                    composer: _InputBody(
                      hintSuffix: widget.hintSuffix,
                      controller: widget.controller,
                      focusNode: widget.focusNode,
                      inputState: widget.inputState,
                      modelLabel: _modelLabel,
                      clients: widget.viewModel.clients,
                      modelProviderTypeId: _modelProviderTypeId,
                      modelProviderName: _modelProviderName,
                      modelProviderPluginPackageName:
                          _modelProviderPluginPackageName,
                      modelSelectorOpen: _modelPopupEntry != null,
                      inputMenuOpen:
                          _inputMenuPopupEntry != null && !_inputMenuClosing,
                      modelSelectorLink: _modelPopupLink,
                      modelSelectorKey: _modelPopupTargetKey,
                      settingsLink: _inputMenuPopupLink,
                      settingsKey: _inputMenuPopupTargetKey,
                      attachmentKey: _attachmentPopupTargetKey,
                      processing: processing,
                      hasDraftText: hasDraftText,
                      canSendMessage: canSendMessage,
                      showCancelAction: showCancelAction,
                      showQueueAction: showQueueAction,
                      hostMissing: widget.hostMissing,
                      onSendMessage: widget.onSendMessage,
                      onQueueMessage: widget.onQueueMessage,
                      onGuideMessage: widget.onGuideMessage,
                      onInterruptAndSendMessage:
                          widget.onInterruptAndSendMessage,
                      onCancelMessage: widget.onCancelMessage,
                      voiceInput: widget.voiceInput,
                      inputExpanded: _inputExpanded,
                      onToggleInputExpansion: _toggleInputExpansion,
                      attachments: widget.attachments,
                      onRemoveAttachment: widget.onRemoveAttachment,
                      onPreviewAttachment: widget.onPreviewAttachment,
                      onAttachFiles: widget.onAttachFiles,
                      onPasteImages: widget.onPasteImages,
                      draggingFiles: _draggingFiles,
                      onDraggingFilesChanged: _setDraggingFiles,
                      onAttach: _openAttachmentPopup,
                      onSettings: _openInputMenuPopup,
                      onModelSelector: _toggleSettingsPopup,
                      onMentionEnter: widget.onMentionEnter,
                      onMentionKeyEvent: widget.onMentionKeyEvent,
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

const double _modelSelectorLogoSize = 14;

class _ModelSelectorIdentity extends StatelessWidget {
  const _ModelSelectorIdentity({
    required this.label,
    required this.style,
    required this.providerTypeId,
    required this.fallbackName,
    required this.clients,
    required this.pluginPackageName,
    required this.chevronColor,
    required this.expanded,
  });
  final String label;

  final TextStyle style;
  final String providerTypeId;
  final String fallbackName;

  /// The Core connection a plugin package's logo is read through, and the package
  /// behind the provider when a plugin registers it.
  final GeneratedCoreProxyClients clients;
  final String? pluginPackageName;
  final Color chevronColor;
  final bool expanded;
  @override
  Widget build(BuildContext context) => ThemeComposerModelIdentity(
    label: label,
    style: style,
    chevronColor: chevronColor,
    expanded: expanded,
    logoBuilder: providerTypeId.isNotEmpty || label.isNotEmpty
        ? (size) => ProviderLogo(
            providerTypeId: providerTypeId,
            fallbackName: fallbackName,
            size: size,
            showBackdrop: false,
            clients: clients,
            pluginPackageName: pluginPackageName,
          )
        : null,
  );
}

class _InputBody extends StatelessWidget {
  const _InputBody({
    required this.hintSuffix,
    required this.controller,
    required this.focusNode,
    required this.inputState,
    required this.clients,
    required this.modelLabel,
    required this.modelProviderTypeId,
    required this.modelProviderName,
    required this.modelProviderPluginPackageName,
    required this.modelSelectorOpen,
    required this.inputMenuOpen,
    required this.modelSelectorLink,
    required this.modelSelectorKey,
    required this.settingsLink,
    required this.settingsKey,
    required this.attachmentKey,
    required this.processing,
    required this.hasDraftText,
    required this.canSendMessage,
    required this.showCancelAction,
    required this.showQueueAction,
    required this.hostMissing,
    required this.onSendMessage,
    required this.onQueueMessage,
    this.onGuideMessage,
    this.onInterruptAndSendMessage,
    required this.onCancelMessage,
    required this.voiceInput,
    required this.inputExpanded,
    required this.onToggleInputExpansion,
    required this.attachments,
    required this.onRemoveAttachment,
    required this.onPreviewAttachment,
    required this.onAttachFiles,
    required this.onPasteImages,
    required this.draggingFiles,
    required this.onDraggingFilesChanged,
    required this.onAttach,
    required this.onSettings,
    required this.onModelSelector,
    this.onMentionEnter,
    this.onMentionKeyEvent,
  });

  final String hintSuffix;
  final TextEditingController controller;
  final FocusNode focusNode;
  final core_proxy.InputProcessingState inputState;
  final GeneratedCoreProxyClients clients;
  final String modelLabel;
  final String modelProviderTypeId;
  final String modelProviderName;
  final String? modelProviderPluginPackageName;

  final bool modelSelectorOpen;
  final bool inputMenuOpen;
  final LayerLink modelSelectorLink;
  final GlobalKey modelSelectorKey;
  final LayerLink settingsLink;
  final GlobalKey settingsKey;
  final GlobalKey attachmentKey;
  final bool processing;
  final bool hasDraftText;
  final bool canSendMessage;
  final bool showCancelAction;
  final bool showQueueAction;
  final bool hostMissing;
  final VoidCallback onSendMessage;
  final VoidCallback onQueueMessage;
  final VoidCallback? onGuideMessage;
  final VoidCallback? onInterruptAndSendMessage;
  final VoidCallback onCancelMessage;
  final ChatVoiceInputSession voiceInput;
  final bool inputExpanded;
  final VoidCallback onToggleInputExpansion;
  final List<AttachmentInfo> attachments;
  final ValueChanged<String>? onRemoveAttachment;
  final ValueChanged<AttachmentInfo>? onPreviewAttachment;
  final ValueChanged<List<String>>? onAttachFiles;
  final ValueChanged<List<PastedImageAttachmentPayload>>? onPasteImages;
  final bool draggingFiles;
  final ValueChanged<bool> onDraggingFilesChanged;
  final VoidCallback? onAttach;
  final VoidCallback? onSettings;
  final VoidCallback? onModelSelector;
  final bool Function()? onMentionEnter;
  final KeyEventResult Function(KeyEvent event)? onMentionKeyEvent;

  /// Builds the Agent composer with animated input expansion.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final l10n = AppLocalizations.of(context)!;
    final showMissingHost =
        hostMissing && !showCancelAction && !showQueueAction;
    final modelLabelStyle =
        theme.textTheme.bodyMedium?.copyWith(
          color: colorScheme.onSurface,
          height: 1,
          leadingDistribution: TextLeadingDistribution.even,
        ) ??
        TextStyle(
          color: colorScheme.onSurface,
          fontSize: _modelSelectorLogoSize,
          height: 1,
          leadingDistribution: TextLeadingDistribution.even,
        );
    final inputContent = ThemeAgentComposerBody(
      attachments: <Widget>[
        if (attachments.isNotEmpty)
          _AttachmentStrip(
            attachments: attachments,
            onRemoveAttachment: onRemoveAttachment,
            onPreviewAttachment: onPreviewAttachment,
          ),
      ],
      editor: ChatInputEnterShortcuts(
        controller: controller,
        inputExpanded: inputExpanded,
        canSendMessage: canSendMessage,
        onSendMessage: onSendMessage,
        onMentionEnter: onMentionEnter,
        onMentionKeyEvent: onMentionKeyEvent,
        child: ChatPastedImageHandler(
          focusNode: focusNode,
          enabled: true,
          onPasteImages: onPasteImages,
          child: ThemeComposerTextEditor(
            controller: controller,
            focusNode: focusNode,
            hintText: '${l10n.askOperitHint}$hintSuffix',
            inputExpanded: inputExpanded,
            readOnly: false,
            contentInsertionConfiguration:
                chatPastedImageContentInsertionConfiguration(
                  onPasteImages: onPasteImages,
                ),
            onToggleExpansion: onToggleInputExpansion,
            expandTooltip: l10n.expandInput,
            collapseTooltip: l10n.collapseInput,
          ),
        ),
      ),
      modelSelector: CompositedTransformTarget(
        key: modelSelectorKey,
        link: modelSelectorLink,
        child: ThemeComposerModelSelector(
          expanded: modelSelectorOpen,
          onTap: onModelSelector,
          identity: _ModelSelectorIdentity(
            label: modelLabel,
            style: modelLabelStyle,
            providerTypeId: modelProviderTypeId,
            fallbackName: modelProviderName.isNotEmpty
                ? modelProviderName
                : modelLabel,
            clients: clients,
            pluginPackageName: modelProviderPluginPackageName,
            chevronColor: colorScheme.onSurfaceVariant,
            expanded: modelSelectorOpen,
          ),
        ),
      ),
      settings: CompositedTransformTarget(
        key: settingsKey,
        link: settingsLink,
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 180),
          curve: Curves.easeOutCubic,
          decoration: BoxDecoration(
            color: inputMenuOpen
                ? colorScheme.primary.withValues(alpha: 0.14)
                : Colors.transparent,
            shape: BoxShape.circle,
          ),
          child: _IconTapTarget(
            icon: Icons.tune_outlined,
            iconWidget: InputMenuTuneSvgIcon(
              size: 18,
              color: inputMenuOpen
                  ? colorScheme.primary
                  : colorScheme.onSurfaceVariant,
            ),
            color: inputMenuOpen
                ? colorScheme.primary
                : colorScheme.onSurfaceVariant,
            onTap: onSettings,
            imageAsset: OperitTheme.of(
              context,
            ).themePreferenceSnapshot.inputSettingsAsset,
            imageSize: OperitTheme.of(
              context,
            ).themePreferenceSnapshot.inputSettingsAssetSize,
            targetSize: 34,
            tooltip: l10n.settings,
          ),
        ),
      ),
      attachment: KeyedSubtree(
        key: attachmentKey,
        child: _IconTapTarget(
          icon: Icons.add,
          color: colorScheme.onSurfaceVariant.withValues(alpha: 0.9),
          onTap: onAttach,
          imageAsset: OperitTheme.of(
            context,
          ).themePreferenceSnapshot.inputAttachmentAsset,
          imageSize: OperitTheme.of(
            context,
          ).themePreferenceSnapshot.inputAttachmentAssetSize,
          size: 24,
          tooltip: l10n.addAttachment,
        ),
      ),
      action: Row(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          if (showQueueAction &&
              onGuideMessage != null &&
              onInterruptAndSendMessage != null)
            ChatComposerSendActionMenu(
              onAction: (action) {
                if (action == ChatComposerSendAction.queue) {
                  onQueueMessage();
                } else if (action == ChatComposerSendAction.guide) {
                  onGuideMessage!();
                } else {
                  onInterruptAndSendMessage!();
                }
              },
            ),
          _ActionButton(
            key: const ValueKey<String>('chat.send'),
            imageAsset: showMissingHost
                ? null
                : resolveThemeInputActionAsset(
                    OperitTheme.of(context).themePreferenceSnapshot,
                    isStop: showCancelAction,
                    isSend: showQueueAction || canSendMessage,
                  ),
            imageSize: showMissingHost
                ? null
                : resolveThemeInputActionAssetSize(
                    OperitTheme.of(context).themePreferenceSnapshot,
                    isStop: showCancelAction,
                    isSend: showQueueAction || canSendMessage,
                  ),
            processing: processing,
            progress: _progressFor(inputState),
            background: _actionBackground(
              colorScheme,
              showCancelAction: showCancelAction,
              showQueueAction: showQueueAction,
              canSend: canSendMessage,
            ),
            foreground: _actionForeground(
              colorScheme,
              showCancelAction: showCancelAction,
              showQueueAction: showQueueAction,
              canSend: canSendMessage,
            ),
            icon: showMissingHost
                ? Icons.device_unknown
                : _actionIcon(
                    showCancelAction: showCancelAction,
                    showQueueAction: showQueueAction,
                    canSend: canSendMessage,
                  ),
            tooltip: showCancelAction
                ? l10n.cancel
                : showQueueAction
                ? l10n.chatQueueAddMessage
                : showMissingHost
                ? l10n.chatRouteClaimHostPrompt
                : (canSendMessage ? l10n.send : ''),
            onPressed: () {
              if (showCancelAction) {
                onCancelMessage();
              } else if (showQueueAction) {
                onQueueMessage();
              } else if (showMissingHost || canSendMessage) {
                onSendMessage();
              } else {
                voiceInput.start();
              }
            },
          ),
        ],
      ),
    );
    return DropTarget(
      enable: onAttachFiles != null,
      onDragEntered: (_) => onDraggingFilesChanged(true),
      onDragExited: (_) => onDraggingFilesChanged(false),
      onDragDone: (details) {
        onDraggingFilesChanged(false);
        final paths = details.files.map((file) => file.path).toList();
        onAttachFiles?.call(paths);
      },
      child: Stack(
        children: <Widget>[
          inputContent,
          Positioned.fill(
            child: IgnorePointer(
              child: AnimatedOpacity(
                opacity: draggingFiles ? 1 : 0,
                duration: const Duration(milliseconds: 120),
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    color: colorScheme.primary.withValues(alpha: 0.08),
                    borderRadius: BorderRadius.circular(18),
                    border: Border.all(
                      color: colorScheme.primary.withValues(alpha: 0.55),
                      width: 1.4,
                    ),
                  ),
                  child: Center(
                    child: Icon(
                      Icons.attach_file,
                      color: colorScheme.primary.withValues(alpha: 0.9),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _AttachmentStrip extends StatelessWidget {
  const _AttachmentStrip({
    required this.attachments,
    required this.onRemoveAttachment,
    required this.onPreviewAttachment,
  });

  final List<AttachmentInfo> attachments;
  final ValueChanged<String>? onRemoveAttachment;
  final ValueChanged<AttachmentInfo>? onPreviewAttachment;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final hasImageAttachment = attachments.any(
      (attachment) => _isAttachmentImage(attachment.mimeType),
    );
    return SizedBox(
      height: hasImageAttachment ? 58 : 32,
      child: ListView.separated(
        scrollDirection: Axis.horizontal,
        padding: const EdgeInsets.fromLTRB(12, 0, 12, 6),
        itemCount: attachments.length,
        separatorBuilder: (_, _) => const SizedBox(width: 6),
        itemBuilder: (context, index) {
          final attachment = attachments[index];
          return _AttachmentChip(
            attachment: attachment,
            colorScheme: colorScheme,
            onRemoveAttachment: onRemoveAttachment,
            onPreviewAttachment: onPreviewAttachment,
          );
        },
      ),
    );
  }
}

class _AttachmentChip extends StatelessWidget {
  const _AttachmentChip({
    required this.attachment,
    required this.colorScheme,
    required this.onRemoveAttachment,
    required this.onPreviewAttachment,
  });

  final AttachmentInfo attachment;
  final ColorScheme colorScheme;
  final ValueChanged<String>? onRemoveAttachment;
  final ValueChanged<AttachmentInfo>? onPreviewAttachment;

  @override
  Widget build(BuildContext context) {
    if (_isAttachmentImage(attachment.mimeType)) {
      return Tooltip(
        message: attachment.fileName,
        child: SizedBox(
          width: 52,
          height: 52,
          child: Stack(
            children: <Widget>[
              Positioned.fill(
                child: Material(
                  color: colorScheme.surfaceContainerHighest.withValues(
                    alpha: 0.7,
                  ),
                  borderRadius: BorderRadius.circular(12),
                  clipBehavior: Clip.antiAlias,
                  child: InkWell(
                    onTap: onPreviewAttachment == null
                        ? null
                        : () => onPreviewAttachment!(attachment),
                    child: ChatAttachmentImagePreview(
                      attachmentPath: attachment.filePath,
                      fileName: attachment.fileName,
                    ),
                  ),
                ),
              ),
              Positioned(
                top: 3,
                right: 3,
                child: _AttachmentImageRemoveButton(
                  tooltip: AppLocalizations.of(context)!.close,
                  onTap: onRemoveAttachment == null
                      ? null
                      : () => onRemoveAttachment!(attachment.filePath),
                ),
              ),
            ],
          ),
        ),
      );
    }

    return Tooltip(
      message: attachment.fileName,
      child: Material(
        color: colorScheme.surfaceContainerHighest.withValues(alpha: 0.7),
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(13),
          side: BorderSide(color: colorScheme.outline.withValues(alpha: 0.5)),
        ),
        clipBehavior: Clip.antiAlias,
        child: InkWell(
          onTap: onPreviewAttachment == null
              ? null
              : () => onPreviewAttachment!(attachment),
          child: SizedBox(
            height: 26,
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: <Widget>[
                Padding(
                  padding: const EdgeInsets.only(left: 6),
                  child: Icon(
                    _attachmentIcon(attachment.mimeType),
                    size: 14,
                    color: colorScheme.primary,
                  ),
                ),
                const SizedBox(width: 4),
                ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 80),
                  child: Text(
                    attachment.fileName,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: Theme.of(context).textTheme.bodySmall?.copyWith(
                      color: colorScheme.onSurface,
                    ),
                  ),
                ),
                _AttachmentRemoveButton(
                  tooltip: AppLocalizations.of(context)!.close,
                  color: colorScheme.onSurfaceVariant,
                  onTap: onRemoveAttachment == null
                      ? null
                      : () => onRemoveAttachment!(attachment.filePath),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class _AttachmentRemoveButton extends StatelessWidget {
  const _AttachmentRemoveButton({
    required this.tooltip,
    required this.color,
    required this.onTap,
  });

  final String tooltip;
  final Color color;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    return Tooltip(
      message: tooltip,
      child: InkResponse(
        onTap: onTap,
        radius: 8,
        containedInkWell: true,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(3, 2, 5, 2),
          child: Icon(Icons.close, size: 10, color: color),
        ),
      ),
    );
  }
}

class _AttachmentImageRemoveButton extends StatelessWidget {
  const _AttachmentImageRemoveButton({
    required this.tooltip,
    required this.onTap,
  });

  final String tooltip;
  final VoidCallback? onTap;

  /// Builds the overlaid remove button for an image attachment preview.
  @override
  Widget build(BuildContext context) {
    return Tooltip(
      message: tooltip,
      child: Material(
        color: Colors.black.withValues(alpha: 0.55),
        shape: const CircleBorder(),
        clipBehavior: Clip.antiAlias,
        child: InkResponse(
          onTap: onTap,
          radius: 9,
          containedInkWell: true,
          child: const SizedBox(
            width: 18,
            height: 18,
            child: Icon(Icons.close, size: 10, color: Colors.white),
          ),
        ),
      ),
    );
  }
}

/// Returns whether one attachment MIME type represents an image.
bool _isAttachmentImage(String mimeType) {
  return mimeType.startsWith('image/');
}

IconData _attachmentIcon(String mimeType) {
  if (_isAttachmentImage(mimeType)) {
    return Icons.image;
  }
  return Icons.description;
}

class _PopupPlacement {
  const _PopupPlacement({
    required this.left,
    required this.bottom,
    required this.width,
    required this.maxHeight,
  });

  final double left;
  final double bottom;
  final double width;
  final double maxHeight;
}

class _IconTapTarget extends StatelessWidget {
  const _IconTapTarget({
    required this.icon,
    required this.color,
    required this.onTap,
    required this.tooltip,
    this.iconWidget,
    this.imageAsset,
    this.imageSize,
    this.size = 20,
    this.targetSize = 36,
  });

  final IconData icon;
  final Color color;
  final VoidCallback? onTap;
  final String tooltip;
  final Widget? iconWidget;
  final String? imageAsset;
  final double? imageSize;
  final double size;
  final double targetSize;

  @override
  Widget build(BuildContext context) {
    return ThemeComposerIconTarget(
      icon: icon,
      color: color,
      onTap: onTap,
      tooltip: tooltip,
      iconWidget: iconWidget,
      imageAsset: imageAsset,
      imageSize: imageSize,
      size: size,
      targetSize: targetSize,
    );
  }
}

class _ActionButton extends StatelessWidget {
  const _ActionButton({
    super.key,
    required this.processing,
    required this.progress,
    required this.background,
    required this.foreground,
    required this.icon,
    required this.tooltip,
    required this.onPressed,
    this.imageAsset,
    this.imageSize,
  });

  final bool processing;
  final double? progress;
  final Color background;
  final Color foreground;
  final IconData icon;
  final String tooltip;
  final VoidCallback? onPressed;
  final String? imageAsset;
  final double? imageSize;

  @override
  Widget build(BuildContext context) {
    return ThemeComposerActionButton(
      processing: processing,
      progress: progress,
      background: background,
      foreground: foreground,
      icon: icon,
      tooltip: tooltip,
      imageAsset: imageAsset,
      imageSize: imageSize,
      onPressed: onPressed,
    );
  }
}

double _progressFor(core_proxy.InputProcessingState state) {
  return switch (state.kind) {
    'Processing' => 0.3,
    'Connecting' => 0.6,
    'Summarizing' => summaryStageProgress(state.message),
    'ToolProgress' => state.progress.clamp(0, 1),
    _ => 1,
  };
}

Color _actionBackground(
  ColorScheme colorScheme, {
  required bool showCancelAction,
  required bool showQueueAction,
  required bool canSend,
}) {
  if (showCancelAction) {
    return colorScheme.error;
  }
  if (showQueueAction) {
    return colorScheme.tertiary;
  }
  if (canSend) {
    return colorScheme.primary;
  }
  return colorScheme.primary;
}

Color _actionForeground(
  ColorScheme colorScheme, {
  required bool showCancelAction,
  required bool showQueueAction,
  required bool canSend,
}) {
  if (showCancelAction) {
    return colorScheme.onError;
  }
  if (showQueueAction) {
    return colorScheme.onTertiary;
  }
  return colorScheme.onPrimary;
}

IconData _actionIcon({
  required bool showCancelAction,
  required bool showQueueAction,
  required bool canSend,
}) {
  if (showCancelAction) {
    return Icons.close;
  }
  if (showQueueAction) {
    return Icons.add;
  }
  if (canSend) {
    return Icons.arrow_upward;
  }
  return Icons.mic;
}
