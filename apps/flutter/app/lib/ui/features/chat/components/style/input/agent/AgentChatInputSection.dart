// ignore_for_file: file_names

import 'dart:async';
import 'dart:convert';

import 'package:desktop_drop/desktop_drop.dart';
import 'package:flutter/material.dart';
import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:operit_ui/operit_ui.dart';

import '../../../../../../../core/logging/ClientLogger.dart';
import '../../../../../../../core/application/PluginHotReload.dart';
import '../../../../../../common/contributions/ToolPkgChatUiCatalog.dart';
import '../../../../../../common/device/DeviceSpaceState.dart';
import '../../../../../../common/ModelDisplayName.dart';
import '../../../../../../main/navigation/ToolPkgCatalogChangeBus.dart';
import '../../../../../../../core/proxy/generated/CoreProxyModels.g.dart'
    as core_proxy;
import '../../../../../../../core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import '../../../../../../common/layout/OverlayGeometry.dart';
import '../../../../../../common/components/OperitModalOverlay.dart';
import '../../../../../../theme/OperitTheme.dart';
import '../../../../../moss/MossConversation.dart';
import '../../../../../moss/MossChrome.dart';
import '../../../../../settings/model/ProviderLogo.dart';
import '../../../../voice_input/ChatVoiceInputCard.dart';
import '../../../../voice_input/ChatVoiceInputSession.dart';
import '../../../../viewmodel/ChatViewModel.dart';
import '../../../ChatLayoutMetrics.dart';
import '../common/ChatAttachmentImagePreview.dart';
import '../common/ChatAttachmentMenuPopup.dart';
import '../common/ChatComposerSendActionMenu.dart';
import '../common/ChatComposerSlotHost.dart';
import '../common/ChatInputEnterShortcuts.dart';
import '../common/ChatMentionSuggestionPopup.dart';
import '../common/ChatPendingMessageQueuePanel.dart';
import '../common/ChatPastedImageHandler.dart';
import '../common/InputProcessingStatus.dart';
import '../../../../../../common/components/ValueListenableSelector.dart';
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
    this.hasBoundWorkspace = false,
    this.onAttachWorkspaceFile,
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
  final ValueListenable<core_proxy.InputProcessingState> inputState;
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
  final bool hasBoundWorkspace;
  final ValueChanged<String>? onAttachWorkspaceFile;
  final VoidCallback? onSettings;
  final VoidCallback? onModelSelector;
  final bool Function()? onMentionEnter;
  final KeyEventResult Function(KeyEvent event)? onMentionKeyEvent;

  @override
  State<AgentChatInputSection> createState() => _AgentChatInputSectionState();
}

class _ManagedPopupSlot {
  OverlayEntry? entry;
  final GlobalKey<InputMenuPopupTransitionState> transitionKey =
      GlobalKey<InputMenuPopupTransitionState>();
  int generation = 0;
  bool closing = false;

  bool get isOpen => entry != null && !closing;
}

class _AgentChatInputSectionState extends State<AgentChatInputSection>
    with WidgetsBindingObserver {
  final LayerLink _modelPopupLink = LayerLink();
  final LayerLink _inputMenuPopupLink = LayerLink();
  final GlobalKey _modelPopupTargetKey = GlobalKey();
  final GlobalKey _inputMenuPopupTargetKey = GlobalKey();
  final GlobalKey _attachmentPopupTargetKey = GlobalKey();
  final GlobalKey _modelPopupWidgetKey = GlobalKey();
  final _ManagedPopupSlot _modelPopup = _ManagedPopupSlot();
  final _ManagedPopupSlot _inputMenuPopup = _ManagedPopupSlot();
  final _ManagedPopupSlot _attachmentPopup = _ManagedPopupSlot();
  int _inputMenuContextGeneration = 0;
  StreamSubscription<
    Map<core_proxy.FunctionType, core_proxy.FunctionModelBinding>
  >?
  _modelBindingSubscription;
  StreamSubscription<String>? _chatModelSubscription;
  StreamSubscription<List<core_proxy.ProviderProfile>>?
  _modelProfilesSubscription;
  StreamSubscription<void>? _modelCatalogSubscription;
  late DeviceSpaceState _modelSpace;
  late StreamSubscription<void> _modelSyncSubscription;
  bool _modelResolved = false;
  int _modelLabelGeneration = 0;
  int _modelRefreshContext = 0;
  bool _modelRefreshRunning = false;
  List<core_proxy.ProviderProfile> _modelProfiles = const [];
  bool _draggingFiles = false;
  bool _inputExpanded = false;
  String _modelLabel =
      AppLocalizationContext.current.uiAgentChatInputSectionMessage;
  String _modelProviderTypeId = '';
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
      _modelResolved = false;
      _modelRefreshRunning = false;
      _modelLabel = context.l10n.uiAgentChatInputSectionMessage;
      _modelProviderTypeId = '';
      _modelProviderName = '';
      _inputMenuContextGeneration++;
      _removePopupImmediately(_inputMenuPopup, rebuild: false);
      _removePopupImmediately(_modelPopup, rebuild: false);
      _removePopupImmediately(_attachmentPopup, rebuild: false);
      if (oldWidget.viewModel != widget.viewModel) {
        _modelBindingSubscription?.cancel();
        _chatModelSubscription?.cancel();
        _modelProfilesSubscription?.cancel();
        _modelCatalogSubscription?.cancel();
        _modelSyncSubscription.cancel();
        _modelSpace.detach();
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

  @override
  void reassemble() {
    _removePopupImmediately(_modelPopup, rebuild: false);
    _removePopupImmediately(_inputMenuPopup, rebuild: false);
    _removePopupImmediately(_attachmentPopup, rebuild: false);
    super.reassemble();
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
    _modelPopup.entry?.markNeedsBuild();
    _inputMenuPopup.entry?.markNeedsBuild();
    _attachmentPopup.entry?.markNeedsBuild();
  }

  /// Toggles the input height while preserving the active draft and focus.
  void _toggleInputExpansion() {
    setState(() {
      _inputExpanded = !_inputExpanded;
    });
    widget.focusNode.requestFocus();
  }

  void _toggleManagedPopup(
    _ManagedPopupSlot slot, {
    required List<_ManagedPopupSlot> others,
    required VoidCallback show,
  }) {
    if (slot.entry == null) {
      for (final other in others) {
        _removePopupImmediately(other, rebuild: false);
      }
      show();
      if (mounted) {
        setState(() {});
      }
    } else if (slot.closing) {
      slot.closing = false;
      slot.entry?.markNeedsBuild();
      slot.transitionKey.currentState?.cancelDismiss();
      if (mounted) {
        setState(() {});
      }
    } else {
      _dismissPopupAnimated(slot);
    }
  }

  void _toggleSettingsPopup() {
    widget.onModelSelector?.call();
    _toggleManagedPopup(
      _modelPopup,
      others: <_ManagedPopupSlot>[_inputMenuPopup, _attachmentPopup],
      show: _showModelSettingsPopup,
    );
  }

  void _openInputMenuPopup() {
    widget.onSettings?.call();
    _toggleManagedPopup(
      _inputMenuPopup,
      others: <_ManagedPopupSlot>[_modelPopup, _attachmentPopup],
      show: _showInputMenuPopup,
    );
  }

  void _openAttachmentPopup() {
    _toggleManagedPopup(
      _attachmentPopup,
      others: <_ManagedPopupSlot>[_modelPopup, _inputMenuPopup],
      show: _showAttachmentPopup,
    );
  }

  void _insertAnchoredPopup({
    required _ManagedPopupSlot slot,
    required GlobalKey targetKey,
    required bool alignEnd,
    required Alignment alignment,
    required double maxWidth,
    double maxAllowedHeight = 420.0,
    required Widget Function(BuildContext context, Animation<double> animation)
    builder,
  }) {
    final overlay = Overlay.of(context);
    ++slot.generation;
    slot.closing = false;
    slot.entry = OverlayEntry(
      builder: (context) {
        final targetRect = _targetRect(targetKey);
        final placement = _popupPlacement(
          context,
          targetKey: targetKey,
          alignEnd: alignEnd,
          maxWidth: maxWidth,
          maxAllowedHeight: maxAllowedHeight,
        );
        return OperitModalOverlay(
          onDismiss: () => _dismissPopupAnimated(slot),
          children: <Widget>[
            Positioned(
              left: placement.left,
              bottom: placement.bottom,
              width: placement.width,
              child: IgnorePointer(
                ignoring: slot.closing,
                child: GestureDetector(
                  excludeFromSemantics: true,
                  behavior: HitTestBehavior.opaque,
                  onTap: () {},
                  child: InputMenuPopupTransition(
                    key: slot.transitionKey,
                    alignment: alignment,
                    targetRect: targetRect,
                    popupLeft: placement.left,
                    popupWidth: placement.width,
                    builder: (context, animation) => ConstrainedBox(
                      constraints: BoxConstraints(
                        maxHeight: placement.maxHeight,
                      ),
                      child: builder(context, animation),
                    ),
                  ),
                ),
              ),
            ),
          ],
        );
      },
    );
    overlay.insert(slot.entry!);
  }

  void _showModelSettingsPopup() {
    _insertAnchoredPopup(
      slot: _modelPopup,
      targetKey: _modelPopupTargetKey,
      alignEnd: false,
      alignment: Alignment.bottomLeft,
      maxWidth: 300,
      builder: (context, animation) => AgentModelSelectorPopup(
        key: _modelPopupWidgetKey,
        viewModel: widget.viewModel,
        currentChatId: widget.currentChatId,
        settingsRevision: _modelLabelGeneration,
        onDismiss: () => _dismissPopupAnimated(_modelPopup),
        onModelChanged: _handleModelChanged,
        transitionAnimation: animation,
      ),
    );
  }

  /// Opens the shared registered context menu for this exact composer generation.
  void _showInputMenuPopup() {
    final viewModel = widget.viewModel;
    final chatId = widget.currentChatId;
    final generation = ++_inputMenuContextGeneration;

    /// Keeps detached presentations owned by this exact live composer context.
    bool isChatContextCurrent() =>
        mounted &&
        generation == _inputMenuContextGeneration &&
        widget.viewModel == viewModel &&
        widget.currentChatId == chatId;

    _insertAnchoredPopup(
      slot: _inputMenuPopup,
      targetKey: _inputMenuPopupTargetKey,
      alignEnd: true,
      alignment: Alignment.bottomRight,
      maxWidth: 280,
      maxAllowedHeight: 380,
      builder: (context, animation) => AgentInputMenuPopup(
        viewModel: viewModel,
        currentChatId: chatId,
        onDismiss: _dismissInputMenuPopup,
        isChatContextCurrent: isChatContextCurrent,
        transitionAnimation: animation,
      ),
    );
  }

  void _showAttachmentPopup() {
    _insertAnchoredPopup(
      slot: _attachmentPopup,
      targetKey: _attachmentPopupTargetKey,
      alignEnd: true,
      alignment: Alignment.bottomRight,
      maxWidth: 256,
      builder: (context, animation) => ChatAttachmentMenuPopup(
        clients: widget.viewModel.clients,
        chatId: widget.currentChatId,
        viewModel: widget.viewModel,
        hasBoundWorkspace: widget.hasBoundWorkspace,
        onDismiss: () => _dismissPopupAnimated(_attachmentPopup),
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
        onAttachLocation: _runAttachmentAction(widget.onAttachLocation),
        onAttachPackage: () => _dismissPopupAnimated(_attachmentPopup),
        onSelectPackage: _selectAttachmentPackage,
        onSelectWorkspaceFile: widget.onAttachWorkspaceFile == null
            ? null
            : _selectAttachmentWorkspaceFile,
        transitionAnimation: animation,
      ),
    );
  }

  void _setDraggingFiles(bool dragging) {
    if (_draggingFiles == dragging) {
      return;
    }
    setState(() {
      _draggingFiles = dragging;
    });
  }

  /// Refreshes unresolved bindings when newly created chats reach their host.
  void _watchCurrentModelLabel() {
    final clients = widget.viewModel.clients;
    _modelSpace = DeviceSpaceState.of(clients)..attach();
    _modelSyncSubscription = _modelSpace.syncCompletions.listen((_) {
      if (widget.currentChatId != null && !_modelResolved) {
        _requestModelRefresh();
      }
    });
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
    _modelPopup.entry?.markNeedsBuild();
    if (_modelRefreshRunning) return;
    _modelRefreshRunning = true;
    final context = _modelRefreshContext;
    unawaited(Future<void>.microtask(() => _drainModelRefreshes(context)));
  }

  /// Serializes subscription bursts and resolves only the latest pending selection.
  Future<void> _drainModelRefreshes(int context) async {
    try {
      while (mounted && context == _modelRefreshContext) {
        final generation = _modelLabelGeneration;
        await _refreshCurrentModelLabel(generation);
        if (generation == _modelLabelGeneration) break;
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

  /// Refreshes authoritative metadata while preserving this context's display.
  Future<void> _refreshCurrentModelLabel(int generation) async {
    if (!mounted) return;
    try {
      final clients = widget.viewModel.clients;
      final chatId = widget.currentChatId;
      final pending = ToolPkgChatUiCatalog(
        clients: clients,
      ).loadModelSelection(chatId: chatId);
      if (_modelPopup.entry == null) {
        prewarmAgentModelSelectorData(
          clients,
          chatId,
          forceRefresh: true,
          selection: pending,
        );
      }
      final selection = await pending;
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
        _modelResolved = true;
        _modelLabel = selection.labelUsing(
          (modelId) => modelDisplayName(
            modelId,
            listedName: listedNameInProfiles(
              _modelProfiles,
              providerId: binding?.providerId ?? '',
              modelId: binding?.modelId ?? '',
            ),
          ),
        );
        _modelProviderTypeId = boundProvider?.providerTypeId ?? '';
        _modelProviderName = boundProvider?.name ?? '';
      });
    } catch (error, stackTrace) {
      if (!mounted || generation != _modelLabelGeneration) return;
      setState(() {
        _modelResolved = false;
        _modelLabel =
            context.l10n.uiAgentChatInputSectionRefreshCurrentModelLabel;
        _modelProviderTypeId = '';
        _modelProviderName = '';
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
      _dismissPopupAnimated(_attachmentPopup);
    };
  }

  void _selectAttachmentPackage(String packageName) {
    final trimmed = packageName.trim();
    _dismissPopupAnimated(_attachmentPopup);
    if (trimmed.isEmpty) {
      return;
    }
    widget.onAttachPackage?.call(trimmed);
  }

  void _selectAttachmentWorkspaceFile(String relativePath) {
    final trimmed = relativePath.trim();
    _dismissPopupAnimated(_attachmentPopup);
    if (trimmed.isEmpty) {
      return;
    }
    widget.onAttachWorkspaceFile?.call(trimmed);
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

  /// Plays the reverse container-morph transition before removing [slot].
  void _dismissPopupAnimated(_ManagedPopupSlot slot) {
    if (slot.entry == null || slot.closing) {
      return;
    }
    final generation = slot.generation;
    slot.closing = true;
    slot.entry?.markNeedsBuild();
    if (mounted) {
      setState(() {});
    }
    final transition = slot.transitionKey.currentState;
    if (transition == null) {
      _removePopupImmediately(slot);
      return;
    }
    unawaited(
      transition.dismiss().whenComplete(() {
        if (!mounted || generation != slot.generation || !slot.closing) {
          return;
        }
        _removePopupImmediately(slot);
      }),
    );
  }

  void _removePopupImmediately(_ManagedPopupSlot slot, {bool rebuild = true}) {
    final wasOpen = slot.entry != null;
    slot.generation++;
    slot.closing = false;
    slot.entry?.remove();
    slot.entry = null;
    // During dispose() the element is already defunct, so a rebuild must not be requested.
    if (rebuild && wasOpen && mounted) {
      setState(() {});
    }
  }

  /// Removes only the input menu overlay, preserving its pending result handler.
  void _dismissInputMenuPopup() {
    _dismissPopupAnimated(_inputMenuPopup);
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
    _modelSyncSubscription.cancel();
    _modelSpace.detach();
    PluginHotReload.revision.removeListener(_requestModelRefresh);
    _modelLabelGeneration++;
    _removePopupImmediately(_modelPopup, rebuild: false);
    _removePopupImmediately(_inputMenuPopup, rebuild: false);
    _removePopupImmediately(_attachmentPopup, rebuild: false);
    super.dispose();
  }

  /// Subscribes the composer body only to changes in its processing controls.
  @override
  Widget build(BuildContext context) =>
      ValueListenableSelector<core_proxy.InputProcessingState, bool>(
        valueListenable: widget.inputState,
        select: (state) => widget.isLoading || state.isProcessing,
        builder: _buildComposer,
      );

  /// Builds the composer when its form configuration or active controls change.
  Widget _buildComposer(BuildContext context, bool processing) {
    final themePreferenceSnapshot = OperitTheme.of(
      context,
    ).themePreferenceSnapshot;
    final voiceTextStyle =
        Theme.of(context).textTheme.bodyMedium?.copyWith(height: 20 / 14) ??
        const TextStyle(fontSize: 14, height: 20 / 14);
    final hasDraftText = widget.controller.text.trim().isNotEmpty;
    final canSendMessage = hasDraftText || widget.attachments.isNotEmpty;
    final immediate = widget.currentChatId == mossConversationId;
    final showCancelAction =
        processing && !(immediate ? canSendMessage : hasDraftText);
    final showQueueAction = processing && hasDraftText && !immediate;

    Widget frame(Widget Function(EdgeInsets insets) builder) {
      if (immediate) {
        return MossComposerFrame(focus: widget.focusNode, builder: builder);
      }
      return ThemeComposerCard(
        inputStyle: ThemePreferenceDefaults.INPUT_STYLE_AGENT,
        floating: themePreferenceSnapshot.chatInputFloating,
        surfaceStyle: themePreferenceSnapshot.surfaceStyleFor(
          ThemeSurfaceRegion.input,
        ),
        backgroundColor: themePreferenceSnapshot.inputBackgroundColor != null
            ? Color(themePreferenceSnapshot.inputBackgroundColor!)
            : null,
        roundedCorners: themePreferenceSnapshot.inputRoundedCornersEnabled,
        imageStyle: buildThemeInputImageStyle(themePreferenceSnapshot),
        child: builder(themeAgentComposerInsets),
      );
    }

    return Material(
      color: Colors.transparent,
      child: Align(
        alignment: Alignment.bottomCenter,
        child: ConstrainedBox(
          constraints: BoxConstraints(
            maxWidth: immediate
                ? MossChrome.maxWidth + 36
                : themePreferenceSnapshot.bubbleWideLayoutEnabled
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
                child: frame(
                  (insets) => ChatVoiceInputSwitcher(
                    session: widget.voiceInput,
                    textStyle: voiceTextStyle,
                    textOrigin: themeAgentComposerTextOrigin,
                    surfaceBottomInset: themeComposerBottomInset(
                      insets: insets,
                      floating:
                          immediate ||
                          themePreferenceSnapshot.chatInputFloating,
                      systemBottomInset: MediaQuery.paddingOf(context).bottom,
                    ),
                    composer: _InputBody(
                      moss: immediate,
                      hintSuffix: widget.hintSuffix,
                      controller: widget.controller,
                      focusNode: widget.focusNode,
                      inputState: widget.inputState,
                      modelLabel: _modelLabel,
                      clients: widget.viewModel.clients,
                      modelProviderTypeId: _modelProviderTypeId,
                      modelProviderName: _modelProviderName,
                      modelSelectorOpen: _modelPopup.isOpen,
                      inputMenuOpen: _inputMenuPopup.isOpen,
                      attachmentOpen: _attachmentPopup.isOpen,
                      modelSelectorLink: _modelPopupLink,
                      modelSelectorKey: _modelPopupTargetKey,
                      settingsLink: _inputMenuPopupLink,
                      settingsKey: _inputMenuPopupTargetKey,
                      attachmentKey: _attachmentPopupTargetKey,
                      processing: processing,
                      hasDraftText: hasDraftText,
                      canSendMessage: canSendMessage,
                      onSendQueueHead: () {
                        if (widget.pendingQueueMessages.isNotEmpty) {
                          widget.onSendPendingQueueMessage?.call(
                            widget.pendingQueueMessages.first.id,
                          );
                        }
                      },
                      showCancelAction: showCancelAction,
                      showQueueAction: showQueueAction,
                      showSendOptions: processing && hasDraftText && !immediate,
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
    required this.moss,
    required this.hintSuffix,
    required this.controller,
    required this.focusNode,
    required this.inputState,
    required this.clients,
    required this.modelLabel,
    required this.modelProviderTypeId,
    required this.modelProviderName,
    required this.modelSelectorOpen,
    required this.inputMenuOpen,
    required this.attachmentOpen,
    required this.modelSelectorLink,
    required this.modelSelectorKey,
    required this.settingsLink,
    required this.settingsKey,
    required this.attachmentKey,
    required this.processing,
    required this.hasDraftText,
    required this.canSendMessage,
    required this.onSendQueueHead,
    required this.showCancelAction,
    required this.showQueueAction,
    required this.showSendOptions,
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

  final bool moss;
  final String hintSuffix;
  final TextEditingController controller;
  final FocusNode focusNode;
  final ValueListenable<core_proxy.InputProcessingState> inputState;
  final GeneratedCoreProxyClients clients;
  final String modelLabel;
  final String modelProviderTypeId;
  final String modelProviderName;

  final bool modelSelectorOpen;
  final bool inputMenuOpen;
  final bool attachmentOpen;
  final LayerLink modelSelectorLink;
  final GlobalKey modelSelectorKey;
  final LayerLink settingsLink;
  final GlobalKey settingsKey;
  final GlobalKey attachmentKey;
  final bool processing;
  final bool hasDraftText;
  final bool canSendMessage;
  final VoidCallback onSendQueueHead;
  final bool showCancelAction;
  final bool showQueueAction;
  final bool showSendOptions;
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
    final l10n = context.l10n;
    final showMissingHost =
        hostMissing && !showCancelAction && !showQueueAction;
    final modelLabelStyle =
        theme.textTheme.bodyMedium?.copyWith(
          color: moss ? MossChrome.of(context).text : colorScheme.onSurface,
          fontSize: moss ? 13.5 : null,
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
      settingsRightMargin: OperitTheme.of(
        context,
      ).themePreferenceSnapshot.chatSettingsButtonRightMargin,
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
        onSendQueueHead: onSendQueueHead,
        onMentionEnter: onMentionEnter,
        onMentionKeyEvent: onMentionKeyEvent,
        child: ChatPastedImageHandler(
          focusNode: focusNode,
          enabled: true,
          onPasteImages: onPasteImages,
          onPasteFiles: onAttachFiles,
          child: ThemeComposerTextEditor(
            contextMenuBuilder: ChatPastedImageHandler.buildContextMenu,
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
            pluginPackageName: ProviderLogo.pluginPackageOf(
              modelProviderTypeId,
            ),
            chevronColor: colorScheme.onSurfaceVariant,
            expanded: modelSelectorOpen,
          ),
        ),
      ),
      settings: CompositedTransformTarget(
        key: settingsKey,
        link: settingsLink,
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
          imageAsset: moss
              ? null
              : OperitTheme.of(
                  context,
                ).themePreferenceSnapshot.inputSettingsAsset,
          imageSize: OperitTheme.of(
            context,
          ).themePreferenceSnapshot.inputSettingsAssetSize,
          targetSize: moss ? 38 : 34,
          active: inputMenuOpen,
          tooltip: l10n.settings,
        ),
      ),
      attachment: KeyedSubtree(
        key: attachmentKey,
        child: _IconTapTarget(
          icon: Icons.add,
          color: attachmentOpen
              ? colorScheme.primary
              : colorScheme.onSurfaceVariant.withValues(alpha: 0.9),
          onTap: onAttach,
          imageAsset: moss
              ? null
              : OperitTheme.of(
                  context,
                ).themePreferenceSnapshot.inputAttachmentAsset,
          imageSize: OperitTheme.of(
            context,
          ).themePreferenceSnapshot.inputAttachmentAssetSize,
          size: 22,
          targetSize: moss ? 38 : 34,
          active: attachmentOpen,
          activeTurns: 0.125,
          tooltip: l10n.addAttachment,
        ),
      ),
      action: Row(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          if (showSendOptions &&
              onGuideMessage != null &&
              onInterruptAndSendMessage != null)
            ChatComposerSendActionMenu(
              allowQueue: showQueueAction,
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
          ValueListenableSelector<core_proxy.InputProcessingState, double>(
            valueListenable: inputState,
            select: inputProcessingProgress,
            builder: (context, progress) => _ActionButton(
              key: const ValueKey<String>('chat.send'),
              imageAsset: moss || showMissingHost
                  ? null
                  : resolveThemeInputActionAsset(
                      OperitTheme.of(context).themePreferenceSnapshot,
                      isStop: showCancelAction,
                      isSend: showQueueAction || canSendMessage,
                    ),
              imageSize: moss || showMissingHost
                  ? null
                  : resolveThemeInputActionAssetSize(
                      OperitTheme.of(context).themePreferenceSnapshot,
                      isStop: showCancelAction,
                      isSend: showQueueAction || canSendMessage,
                    ),
              processing: processing,
              progress: progress,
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
                      moss: moss,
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
                  tooltip: context.l10n.close,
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
                  tooltip: context.l10n.close,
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
    this.active = false,
    this.activeTurns = 0.0,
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
  final bool active;
  final double activeTurns;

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
      active: active,
      activeTurns: activeTurns,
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
  required bool moss,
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
  return moss ? Icons.graphic_eq_rounded : Icons.mic;
}
