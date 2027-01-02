// ignore_for_file: file_names

import 'dart:async';

import 'package:desktop_drop/desktop_drop.dart';
import 'package:flutter/material.dart';
import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:operit_ui/operit_ui.dart';

import '../../../../../../../core/proxy/generated/CoreProxyModels.g.dart'
    as core_proxy;
import 'package:operit2/l10n/AppLocalization.dart';
import '../../../../../../common/layout/OverlayGeometry.dart';
import '../../../../../../common/components/OperitModalOverlay.dart';
import '../../../../../../theme/OperitTheme.dart';
import '../../../../voice_input/ChatVoiceInputCard.dart';
import '../../../../voice_input/ChatVoiceInputSession.dart';
import '../../../../viewmodel/ChatViewModel.dart';
import '../../../ChatLayoutMetrics.dart';
import '../agent/AgentInputMenuPopup.dart';
import '../agent/AgentModelSelectorPopup.dart';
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

class ClassicChatInputSection extends StatefulWidget {
  const ClassicChatInputSection({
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
  final bool Function()? onMentionEnter;
  final KeyEventResult Function(KeyEvent event)? onMentionKeyEvent;

  /// Creates the mutable state for the classic input section.
  @override
  State<ClassicChatInputSection> createState() =>
      _ClassicChatInputSectionState();
}

class _ClassicChatInputSectionState extends State<ClassicChatInputSection>
    with WidgetsBindingObserver {
  final GlobalKey _inputMenuPopupTargetKey = GlobalKey();
  final GlobalKey _attachmentPopupTargetKey = GlobalKey();
  OverlayEntry? _inputMenuPopupEntry;
  final GlobalKey<InputMenuPopupTransitionState> _inputMenuTransitionKey =
      GlobalKey<InputMenuPopupTransitionState>();
  int _inputMenuContextGeneration = 0;
  int _inputMenuOverlayGeneration = 0;
  bool _inputMenuClosing = false;
  OverlayEntry? _attachmentPopupEntry;
  bool _draggingFiles = false;
  bool _inputExpanded = false;

  /// Starts input listeners and observes viewport metric changes.
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    widget.controller.addListener(_handleInputChanged);
  }

  /// Rebinds input listeners and expires menu requests when their chat changes.
  @override
  void didUpdateWidget(covariant ClassicChatInputSection oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.currentChatId != widget.currentChatId ||
        oldWidget.viewModel != widget.viewModel) {
      _inputMenuContextGeneration++;
      _dismissInputMenuPopup();
    }
    if (oldWidget.controller != widget.controller) {
      oldWidget.controller.removeListener(_handleInputChanged);
      widget.controller.addListener(_handleInputChanged);
    }
  }

  /// Refreshes action button state after text changes.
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
    _inputMenuPopupEntry?.markNeedsBuild();
    _attachmentPopupEntry?.markNeedsBuild();
  }

  /// Toggles the input height while preserving the active draft and focus.
  void _toggleInputExpansion() {
    final nextExpanded = !_inputExpanded;
    if (nextExpanded) {
      _dismissInputMenuPopup();
      _dismissAttachmentPopup();
    }
    setState(() {
      _inputExpanded = nextExpanded;
    });
    widget.focusNode.requestFocus();
  }

  /// Toggles the classic settings popup.
  void _toggleInputMenuPopup() {
    if (_inputMenuPopupEntry == null) {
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

  /// Toggles the attachment popup.
  void _toggleAttachmentPopup() {
    if (_attachmentPopupEntry == null) {
      _dismissInputMenuPopup();
      _showAttachmentPopup();
    } else {
      _dismissAttachmentPopup();
    }
  }

  /// Shows the input settings popup above the classic settings strip.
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
          alignEnd: false,
          maxWidth: 280,
          maxAllowedHeight: 380,
        );
        return _ClassicPopupShell(
          left: placement.left,
          bottom: placement.bottom,
          width: placement.width,
          maxHeight: placement.maxHeight,
          onDismiss: _dismissInputMenuPopupAnimated,
          semanticLabel: context.l10n.settings,
          child: InputMenuPopupTransition(
            key: _inputMenuTransitionKey,
            alignment: Alignment.bottomLeft,
            child: AgentInputMenuPopup(
              viewModel: viewModel,
              currentChatId: chatId,
              onDismiss: _dismissInputMenuPopup,
              isChatContextCurrent: isChatContextCurrent,
              leadingChildren: <Widget>[
                AgentModelMenuSection(
                  viewModel: viewModel,
                  currentChatId: chatId,
                  onDismiss: _dismissInputMenuPopup,
                ),
                const Divider(height: 1),
              ],
            ),
          ),
        );
      },
    );
    overlay.insert(_inputMenuPopupEntry!);
  }

  /// Shows the attachment popup above the classic input row.
  void _showAttachmentPopup() {
    final overlay = Overlay.of(context);
    _attachmentPopupEntry = OverlayEntry(
      builder: (context) {
        final placement = _popupPlacement(
          context,
          targetKey: _attachmentPopupTargetKey,
          alignEnd: true,
          maxWidth: 256,
        );
        return _ClassicPopupShell(
          left: placement.left,
          bottom: placement.bottom,
          width: placement.width,
          maxHeight: placement.maxHeight,
          onDismiss: _dismissAttachmentPopup,
          semanticLabel: context.l10n.addAttachment,
          child: ChatAttachmentMenuPopup(
            clients: widget.viewModel.clients,
            chatId: widget.currentChatId,
            viewModel: widget.viewModel,
            hasBoundWorkspace: widget.hasBoundWorkspace,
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
            onAttachLocation: _runAttachmentAction(widget.onAttachLocation),
            onAttachPackage: _dismissAttachmentPopup,
            onSelectPackage: _selectAttachmentPackage,
            onSelectWorkspaceFile: widget.onAttachWorkspaceFile == null
                ? null
                : _selectAttachmentWorkspaceFile,
          ),
        );
      },
    );
    overlay.insert(_attachmentPopupEntry!);
  }

  /// Resolves popup placement from a target key.
  _ClassicPopupPlacement _popupPlacement(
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
    final desiredLeft = alignEnd ? targetRect.right - width : targetRect.left;
    final maxLeft = overlaySize.width - rightPadding - width;
    final left = desiredLeft.clamp(horizontalPadding, maxLeft).toDouble();
    final bottom = overlaySize.height - targetRect.top + 8;
    final maxHeight = (targetRect.top - mediaQuery.padding.top - 20).clamp(
      96.0,
      maxAllowedHeight,
    );
    return _ClassicPopupPlacement(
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
      throw StateError('Classic popup target is not laid out.');
    }
    return overlayTargetRectOf(context, renderObject);
  }

  /// Updates the file drag hover state.
  void _setDraggingFiles(bool dragging) {
    if (_draggingFiles == dragging) {
      return;
    }
    setState(() {
      _draggingFiles = dragging;
    });
  }

  /// Wraps an attachment action so the popup closes after selection.
  VoidCallback? _runAttachmentAction(VoidCallback? action) {
    if (action == null) {
      return null;
    }
    return () {
      action();
      _dismissAttachmentPopup();
    };
  }

  void _selectAttachmentPackage(String packageName) {
    final trimmed = packageName.trim();
    _dismissAttachmentPopup();
    if (trimmed.isEmpty) {
      return;
    }
    widget.onAttachPackage?.call(trimmed);
  }

  void _selectAttachmentWorkspaceFile(String relativePath) {
    final trimmed = relativePath.trim();
    _dismissAttachmentPopup();
    if (trimmed.isEmpty) {
      return;
    }
    widget.onAttachWorkspaceFile?.call(trimmed);
  }

  /// Plays the reverse exit transition before removing the input settings popup.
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

  /// Removes the input settings popup.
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

  /// Removes the attachment popup.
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
    _removeInputMenuPopupImmediately(notify: false);
    _dismissAttachmentPopup();
    super.dispose();
  }

  /// Builds the classic chat input section.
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
    final snapshot = OperitTheme.of(context).themePreferenceSnapshot;
    final voiceTextStyle =
        Theme.of(context).textTheme.bodyMedium?.copyWith(height: 20 / 14) ??
        const TextStyle(fontSize: 14, height: 20 / 14);
    final hasDraftText = widget.controller.text.trim().isNotEmpty;
    final canSendMessage =
        widget.currentChatId != null && (hasDraftText || widget.attachments.isNotEmpty);
    final showCancelAction = processing && !canSendMessage;
    final showQueueAction = processing && canSendMessage;
    return Material(
      color: Colors.transparent,
      child: Align(
        alignment: Alignment.bottomCenter,
        child: ConstrainedBox(
          constraints: BoxConstraints(
            maxWidth: snapshot.bubbleWideLayoutEnabled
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
                child: ThemeComposerCard(
                  inputStyle: ThemePreferenceDefaults.INPUT_STYLE_CLASSIC,
                  floating: snapshot.chatInputFloating,
                  surfaceStyle: snapshot.surfaceStyleFor(
                    ThemeSurfaceRegion.input,
                  ),
                  backgroundColor: snapshot.inputBackgroundColor != null
                      ? Color(snapshot.inputBackgroundColor!)
                      : null,
                  roundedCorners: snapshot.inputRoundedCornersEnabled,
                  imageStyle: buildThemeInputImageStyle(snapshot),
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    children: <Widget>[
                      if (widget.attachments.isNotEmpty)
                        Padding(
                          padding: const EdgeInsets.only(bottom: 6),
                          child: _ClassicAttachmentStrip(
                            attachments: widget.attachments,
                            onRemoveAttachment: widget.onRemoveAttachment,
                            onPreviewAttachment: widget.onPreviewAttachment,
                          ),
                        ),
                      ChatVoiceInputSwitcher(
                        session: widget.voiceInput,
                        textStyle: voiceTextStyle,
                        textOrigin: themeClassicComposerTextOrigin.translate(
                          snapshot.chatSettingsButtonRightMargin - 8,
                          0,
                        ),
                        surfaceBottomInset: themeComposerBottomInset(
                          insets: themeClassicComposerInsets(
                            floating: snapshot.chatInputFloating,
                          ),
                          floating: snapshot.chatInputFloating,
                          systemBottomInset: MediaQuery.paddingOf(
                            context,
                          ).bottom,
                        ),
                        composer: _ClassicInputBody(
                          hintSuffix: widget.hintSuffix,
                          controller: widget.controller,
                          focusNode: widget.focusNode,
                          inputState: widget.inputState,
                          settingsKey: _inputMenuPopupTargetKey,
                          inputMenuOpen:
                              _inputMenuPopupEntry != null &&
                              !_inputMenuClosing,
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
                          sendDisabled: widget.currentChatId == null,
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
                          onAttachFiles: widget.onAttachFiles,
                          onPasteImages: widget.onPasteImages,
                          draggingFiles: _draggingFiles,
                          onDraggingFilesChanged: _setDraggingFiles,
                          onSettings: _toggleInputMenuPopup,
                          onAttach: _toggleAttachmentPopup,
                          onMentionEnter: widget.onMentionEnter,
                          onMentionKeyEvent: widget.onMentionKeyEvent,
                        ),
                      ),
                    ],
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

class _ClassicInputBody extends StatelessWidget {
  const _ClassicInputBody({
    required this.hintSuffix,
    required this.controller,
    required this.focusNode,
    required this.inputState,
    required this.settingsKey,
    required this.inputMenuOpen,
    required this.attachmentKey,
    required this.processing,
    required this.hasDraftText,
    required this.canSendMessage,
    required this.onSendQueueHead,
    required this.showCancelAction,
    required this.showQueueAction,
    required this.sendDisabled,
    required this.hostMissing,
    required this.onSendMessage,
    required this.onQueueMessage,
    this.onGuideMessage,
    this.onInterruptAndSendMessage,
    required this.onCancelMessage,
    required this.voiceInput,
    required this.inputExpanded,
    required this.onToggleInputExpansion,
    required this.onAttachFiles,
    required this.onPasteImages,
    required this.draggingFiles,
    required this.onDraggingFilesChanged,
    required this.onSettings,
    required this.onAttach,
    this.onMentionEnter,
    this.onMentionKeyEvent,
  });

  final String hintSuffix;
  final TextEditingController controller;
  final FocusNode focusNode;
  final ValueListenable<core_proxy.InputProcessingState> inputState;
  final GlobalKey settingsKey;
  final bool inputMenuOpen;
  final GlobalKey attachmentKey;
  final bool processing;
  final bool hasDraftText;
  final bool canSendMessage;
  final VoidCallback onSendQueueHead;
  final bool showCancelAction;
  final bool showQueueAction;
  final bool sendDisabled;
  final bool hostMissing;
  final VoidCallback onSendMessage;
  final VoidCallback onQueueMessage;
  final VoidCallback? onGuideMessage;
  final VoidCallback? onInterruptAndSendMessage;
  final VoidCallback onCancelMessage;
  final ChatVoiceInputSession voiceInput;
  final bool inputExpanded;
  final VoidCallback onToggleInputExpansion;
  final ValueChanged<List<String>>? onAttachFiles;
  final ValueChanged<List<PastedImageAttachmentPayload>>? onPasteImages;
  final bool draggingFiles;
  final ValueChanged<bool> onDraggingFilesChanged;
  final VoidCallback onSettings;
  final VoidCallback? onAttach;
  final bool Function()? onMentionEnter;
  final KeyEventResult Function(KeyEvent event)? onMentionKeyEvent;

  /// Builds the traditional text field and action buttons.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final l10n = context.l10n;
    final showMissingHost =
        hostMissing && !showCancelAction && !showQueueAction;
    final inputContent = ThemeClassicComposerBody(
      inputExpanded: inputExpanded,
      actionWidth:
          showQueueAction &&
              onGuideMessage != null &&
              onInterruptAndSendMessage != null
          ? 66
          : 36,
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
          child: ThemeClassicComposerTextEditor(
            contextMenuBuilder: ChatPastedImageHandler.buildContextMenu,
            controller: controller,
            focusNode: focusNode,
            hintText: '${l10n.askOperitHint}$hintSuffix',
            inputExpanded: inputExpanded,
            readOnly: false,
            hasDraftText: hasDraftText,
            transparentSurface:
                OperitTheme.of(context).themePreferenceSnapshot.surfaceStyleFor(
                  ThemeSurfaceRegion.input,
                ) !=
                ThemeSurfaceStyle.normal,
            settingsRightMargin: OperitTheme.of(
              context,
            ).themePreferenceSnapshot.chatSettingsButtonRightMargin,
            settings: KeyedSubtree(
              key: settingsKey,
              child: AnimatedContainer(
                duration: const Duration(milliseconds: 180),
                curve: Curves.easeOutCubic,
                decoration: BoxDecoration(
                  color: inputMenuOpen
                      ? colorScheme.primary.withValues(alpha: 0.14)
                      : Colors.transparent,
                  shape: BoxShape.circle,
                ),
                child: _ClassicIconTapTarget(
                  icon: Icons.tune_outlined,
                  iconWidget: InputMenuTuneSvgIcon(
                    size: 17,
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
                  size: 18,
                  targetSize: 34,
                  tooltip: l10n.settings,
                ),
              ),
            ),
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
      attachment: KeyedSubtree(
        key: attachmentKey,
        child: Material(
          color:
              (OperitTheme.of(
                    context,
                  ).themePreferenceSnapshot.inputAttachmentAsset?.isNotEmpty ??
                  false)
              ? Colors.transparent
              : colorScheme.surfaceContainerHighest,
          shape:
              (OperitTheme.of(
                    context,
                  ).themePreferenceSnapshot.inputAttachmentAsset?.isNotEmpty ??
                  false)
              ? const RoundedRectangleBorder()
              : const CircleBorder(),
          clipBehavior: Clip.antiAlias,
          child: _ClassicIconTapTarget(
            icon: Icons.add,
            color: colorScheme.onSurfaceVariant.withValues(alpha: 0.9),
            onTap: onAttach,
            imageAsset: OperitTheme.of(
              context,
            ).themePreferenceSnapshot.inputAttachmentAsset,
            imageSize: OperitTheme.of(
              context,
            ).themePreferenceSnapshot.inputAttachmentAssetSize,
            size: 20,
            targetSize: 34,
            tooltip: l10n.addAttachment,
          ),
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
          ValueListenableSelector<core_proxy.InputProcessingState, double>(
            valueListenable: inputState,
            select: inputProcessingProgress,
            builder: (context, progress) => _ClassicActionButton(
              key: const ValueKey<String>('chat.send'),
              imageAsset: sendDisabled || showMissingHost
                  ? null
                  : resolveThemeInputActionAsset(
                      OperitTheme.of(context).themePreferenceSnapshot,
                      isStop: showCancelAction,
                      isSend: showQueueAction || canSendMessage,
                    ),
              imageSize: sendDisabled || showMissingHost
                  ? null
                  : resolveThemeInputActionAssetSize(
                      OperitTheme.of(context).themePreferenceSnapshot,
                      isStop: showCancelAction,
                      isSend: showQueueAction || canSendMessage,
                    ),
              processing: processing,
              progress: progress,
              background: _classicActionBackground(
                colorScheme,
                showCancelAction: showCancelAction,
                showQueueAction: showQueueAction,
                canSend: canSendMessage,
              ),
              foreground: _classicActionForeground(
                colorScheme,
                showCancelAction: showCancelAction,
                showQueueAction: showQueueAction,
                canSend: canSendMessage,
              ),
              icon: sendDisabled
                  ? Icons.block
                  : showMissingHost
                  ? Icons.device_unknown
                  : _classicActionIcon(
                      showCancelAction: showCancelAction,
                      showQueueAction: showQueueAction,
                      canSend: canSendMessage,
                    ),
              tooltip: sendDisabled
                  ? l10n.chatPleaseCreateNewChat
                  : showCancelAction
                  ? l10n.cancel
                  : showQueueAction
                  ? l10n.chatQueueAddMessage
                  : showMissingHost
                  ? l10n.chatRouteClaimHostPrompt
                  : (canSendMessage ? l10n.send : l10n.chatVoiceInput),
              onPressed: sendDisabled ? null : () {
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

class _ClassicPopupShell extends StatelessWidget {
  const _ClassicPopupShell({
    required this.left,
    required this.bottom,
    required this.width,
    required this.maxHeight,
    required this.semanticLabel,
    required this.onDismiss,
    required this.child,
  });

  final double left;
  final double bottom;
  final double width;
  final double maxHeight;
  final String semanticLabel;
  final VoidCallback onDismiss;
  final Widget child;

  /// Builds a dismissible positioned popup shell.
  @override
  Widget build(BuildContext context) {
    return OperitModalOverlay(
      semanticLabel: semanticLabel,
      onDismiss: onDismiss,
      children: <Widget>[
        Positioned(
          left: left,
          bottom: bottom,
          width: width,
          child: GestureDetector(
            excludeFromSemantics: true,
            behavior: HitTestBehavior.opaque,
            onTap: () {},
            child: ConstrainedBox(
              constraints: BoxConstraints(maxHeight: maxHeight),
              child: child,
            ),
          ),
        ),
      ],
    );
  }
}

class _ClassicPopupPlacement {
  const _ClassicPopupPlacement({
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

class _ClassicAttachmentStrip extends StatelessWidget {
  const _ClassicAttachmentStrip({
    required this.attachments,
    required this.onRemoveAttachment,
    required this.onPreviewAttachment,
  });

  final List<AttachmentInfo> attachments;
  final ValueChanged<String>? onRemoveAttachment;
  final ValueChanged<AttachmentInfo>? onPreviewAttachment;

  /// Builds the horizontal attachment chip strip.
  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final hasImageAttachment = attachments.any(
      (attachment) => _classicIsAttachmentImage(attachment.mimeType),
    );
    return SizedBox(
      height: hasImageAttachment ? 58 : 32,
      child: ListView.separated(
        scrollDirection: Axis.horizontal,
        itemCount: attachments.length,
        separatorBuilder: (_, _) => const SizedBox(width: 6),
        itemBuilder: (context, index) {
          final attachment = attachments[index];
          return _ClassicAttachmentChip(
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

class _ClassicAttachmentChip extends StatelessWidget {
  const _ClassicAttachmentChip({
    required this.attachment,
    required this.colorScheme,
    required this.onRemoveAttachment,
    required this.onPreviewAttachment,
  });

  final AttachmentInfo attachment;
  final ColorScheme colorScheme;
  final ValueChanged<String>? onRemoveAttachment;
  final ValueChanged<AttachmentInfo>? onPreviewAttachment;

  /// Builds one attachment chip.
  @override
  Widget build(BuildContext context) {
    if (_classicIsAttachmentImage(attachment.mimeType)) {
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
                child: _ClassicAttachmentImageRemoveButton(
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
                    _classicAttachmentIcon(attachment.mimeType),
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
                _ClassicAttachmentRemoveButton(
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

class _ClassicAttachmentRemoveButton extends StatelessWidget {
  const _ClassicAttachmentRemoveButton({
    required this.tooltip,
    required this.color,
    required this.onTap,
  });

  final String tooltip;
  final Color color;
  final VoidCallback? onTap;

  /// Builds the remove button inside one attachment chip.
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

class _ClassicAttachmentImageRemoveButton extends StatelessWidget {
  const _ClassicAttachmentImageRemoveButton({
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

class _ClassicIconTapTarget extends StatelessWidget {
  const _ClassicIconTapTarget({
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

  /// Builds a fixed-size icon tap target.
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

class _ClassicActionButton extends StatelessWidget {
  const _ClassicActionButton({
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

  /// Builds the classic send, queue, or cancel button.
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
      buttonSize: 36,
      contentSize: 32,
      iconSize: 17,
    );
  }
}

/// Chooses an icon for the attachment MIME type.
IconData _classicAttachmentIcon(String mimeType) {
  if (_classicIsAttachmentImage(mimeType)) {
    return Icons.image;
  }
  return Icons.description;
}

/// Returns whether one attachment MIME type represents an image.
bool _classicIsAttachmentImage(String mimeType) {
  return mimeType.startsWith('image/');
}

/// Resolves a progress value for the classic action button ring.
/// Resolves the classic action button background color.
Color _classicActionBackground(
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

/// Resolves the classic action button foreground color.
Color _classicActionForeground(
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

/// Resolves the classic action button icon.
IconData _classicActionIcon({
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
    return Icons.send;
  }
  return Icons.mic;
}
