// ignore_for_file: file_names

import 'dart:async';
import 'dart:math' as math;
import 'dart:ui' show lerpDouble;

import 'package:flutter/material.dart';
import 'package:operit2/ui/common/markdown/MarkdownCodeTypeface.dart';
import 'package:flutter/services.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../../core/host/SelectedFileInput.dart' show SelectedFileInput;
import '../../../core/logging/ClientLogger.dart';
import '../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import '../../../core/runtime/RuntimeBootstrapManager.dart';
import '../../../core/backup/ChatBackupService.dart';
import '../../../core/snapshot/SnapshotImportUploader.dart';
import '../../../l10n/generated/app_localizations.dart';
import '../../common/StorageDirectorySelectionError.dart';
import '../../common/DeviceSpaceDiscoveryPanel.dart';
import '../../common/OperitLogoMark.dart';
import '../../common/ModelDisplayName.dart';
import '../../common/RuntimeBootstrapScreen.dart';
import '../../common/ChatBackupDirectoryPanel.dart';
import '../../common/ChatBackupRestorePanel.dart';
import '../../common/components/CommonNetworkErrorView.dart';
import '../../main/navigation/StartupRouteStrategy.dart';
import '../../theme/OperitFormStyles.dart';

enum _AiSetupPage {
  intro,
  agreement,
  storage,
  backup,
  mode,
  permission,
  model,
  import,
  deviceSpace,
  restore,
}

const String _operit1SnapshotImportLogTag = 'Operit1SnapshotImport';

void registerOnboardingStartupRoute(StartupRouteRegistry registry) {
  registry.register(const OnboardingStartupRouteStrategy());
}

class OnboardingStartupRouteStrategy extends StartupRouteStrategy {
  const OnboardingStartupRouteStrategy();

  static const GeneratedCoreProxyClients _clients = GeneratedCoreProxyClients(
    ProxyCoreRuntimeBridge(),
  );
  static const String _preferencesFileName = 'onboarding_preferences';
  static const String _guideSeenKey = 'ai_setup_guide_seen';
  static const String _agreementAcceptedVersionKey =
      'accepted_agreement_version';
  static const String _currentAgreementVersion = '2026-07-15';

  @override
  Future<StartupRouteDecision?> resolve() async {
    final localStorage = RuntimeBootstrapManager.instance.config;
    var agreementAccepted = false;
    if (localStorage.confirmed) {
      agreementAccepted = await _isCurrentAgreementAccepted();
      final configured = await _hasConfiguredChatModel();
      final guideSeen = await _readGuideSeen();
      if (agreementAccepted && (configured || guideSeen)) {
        return null;
      }
    }
    return StartupRouteDecision(
      builder: (context, complete) => _AiSetupGuidePage(
        clients: _clients,
        agreementRequired: !agreementAccepted,
        onComplete: () => _finishGuide(complete),
        onSkip: () => _finishGuide(complete),
      ),
    );
  }

  static Future<void> _finishGuide(
    StartupRouteCompleteCallback complete,
  ) async {
    await _markGuideSeen();
    complete();
  }

  static Future<bool> _readGuideSeen() async {
    final value = await _clients.preferencesPreferenceStorageManager
        .getPreference(fileName: _preferencesFileName, key: _guideSeenKey);
    if (value == null) {
      return false;
    }
    return switch (value) {
      true => true,
      false => false,
      _ => throw FormatException('invalid ai setup guide flag: $value'),
    };
  }

  static Future<void> _markGuideSeen() {
    return _clients.preferencesPreferenceStorageManager.setPreference(
      fileName: _preferencesFileName,
      key: _guideSeenKey,
      value: true,
    );
  }

  /// Checks whether the current agreement version has been accepted.
  static Future<bool> _isCurrentAgreementAccepted() async {
    final acceptedVersion = await _clients.preferencesPreferenceStorageManager
        .getPreference(
          fileName: _preferencesFileName,
          key: _agreementAcceptedVersionKey,
        );
    return acceptedVersion == _currentAgreementVersion;
  }

  /// Persists acceptance of the current agreement version.
  static Future<void> _markCurrentAgreementAccepted() {
    return _clients.preferencesPreferenceStorageManager.setPreference(
      fileName: _preferencesFileName,
      key: _agreementAcceptedVersionKey,
      value: _currentAgreementVersion,
    );
  }

  static Future<bool> _hasConfiguredChatModel() async {
    final modelManager = _clients.preferencesModelConfigManager;
    final functionManager = _clients.preferencesFunctionalConfigManager;
    final chatBinding = await functionManager.getModelBindingForFunction(
      functionType: core_proxy.FunctionType.chat,
    );
    final providers = await modelManager.getProviderProfiles();

    core_proxy.ProviderProfile? boundProvider;
    for (final provider in providers) {
      if (provider.id == chatBinding.providerId) {
        boundProvider = provider;
        break;
      }
    }
    if (boundProvider == null) {
      return false;
    }

    var boundModelExists = false;
    for (final model in boundProvider.models) {
      if (model.id == chatBinding.modelId) {
        boundModelExists = true;
        break;
      }
    }
    if (!boundModelExists) {
      return false;
    }

    if (boundProvider.endpoint.trim().isEmpty) {
      return false;
    }
    return _providerHasApiKey(boundProvider);
  }

  /// Checks the credential source selected by the provider configuration.
  static bool _providerHasApiKey(core_proxy.ProviderProfile provider) {
    if (!provider.useMultipleApiKeys) {
      return provider.apiKey.trim().isNotEmpty;
    }
    return provider.apiKeyPool.any(
      (entry) =>
          entry.isEnabled &&
          entry.key.trim().isNotEmpty &&
          entry.availabilityStatus !=
              core_proxy.ApiKeyAvailabilityStatus.unavailable,
    );
  }
}

class _AiSetupGuidePage extends StatefulWidget {
  const _AiSetupGuidePage({
    required this.clients,
    required this.agreementRequired,
    required this.onComplete,
    required this.onSkip,
  });

  final GeneratedCoreProxyClients clients;
  final bool agreementRequired;
  final Future<void> Function() onComplete;
  final Future<void> Function() onSkip;

  @override
  State<_AiSetupGuidePage> createState() => _AiSetupGuidePageState();
}

class _AiSetupGuidePageState extends State<_AiSetupGuidePage>
    with TickerProviderStateMixin, WidgetsBindingObserver {
  final PageController _pageController = PageController();
  final GlobalKey<FormState> _modelFormKey = GlobalKey<FormState>();
  final TextEditingController _endpointController = TextEditingController();
  final TextEditingController _apiKeyController = TextEditingController();
  final TextEditingController _runtimeRootController = TextEditingController();
  final TextEditingController _workspaceRootController =
      TextEditingController();
  Timer? _agreementCountdownTimer;
  int _currentPage = 0;
  int _agreementWaitSeconds = 0;
  bool _agreementAccepted = false;
  Future<void>? _coreSetupFuture;
  bool _storageConfirmed = false;

  /// Base roots are chosen once for the machine. A later identity must not
  /// select them again after the runtime has already mounted them.
  late final bool _storageSelectionRequired;
  bool _loadingStoragePaths = false;
  bool _savingStorage = false;
  bool _savingModel = false;
  bool _loadingModels = false;
  bool _readingOperit1Snapshot = false;
  bool _importingOperit1Snapshot = false;
  bool _requestingPermission = false;
  bool _preparingLocalSetup = false;
  bool _deviceSpaceDiscoveryBusy = false;
  bool _chatBackupRestored = false;
  bool _chatRestoreBusy = false;
  StreamSubscription<core_proxy.Operit1SnapshotImportProgress>?
  _operit1ImportProgressSubscription;
  String? _selectedProviderTypeId;
  String? _configuredProviderId;
  String? _selectedModelId;
  _AiSetupStartMode? _selectedStartMode;
  core_proxy.Operit1SnapshotPreview? _operit1Snapshot;
  core_proxy.Operit1SnapshotImportProgress? _operit1ImportProgress;
  SnapshotImportSession? _operit1SnapshotSession;
  String? _operit1SnapshotFileName;
  List<core_proxy.ProviderCatalogEntry> _catalogEntries =
      const <core_proxy.ProviderCatalogEntry>[];
  List<core_proxy.AvailableProviderModel> _availableModels =
      const <core_proxy.AvailableProviderModel>[];
  String? _setupError;
  bool _providerConfirmed = false;
  List<_OnboardingRequirement> _requirements = const <_OnboardingRequirement>[];

  late final AnimationController _introAnimationController;
  late final AnimationController _introExitController;

  static const String _defaultProviderId = 'DEEPSEEK';

  /// Returns the welcome page index.
  int get _introPageIndex => _pages.indexOf(_AiSetupPage.intro);

  /// Returns the user agreement page index.
  int get _agreementPageIndex => _pages.indexOf(_AiSetupPage.agreement);

  /// Returns the system authorization page index.
  int get _permissionPageIndex => _pages.indexOf(_AiSetupPage.permission);

  /// Returns the storage configuration page index.
  int get _storagePageIndex => _pages.indexOf(_AiSetupPage.storage);

  /// Returns the startup mode page index.
  int get _modePageIndex => _pages.indexOf(_AiSetupPage.mode);

  /// Returns the model configuration page index.
  int get _modelPageIndex => _pages.indexOf(_AiSetupPage.model);

  /// Returns the import page index.
  int get _importPageIndex => _pages.indexOf(_AiSetupPage.import);

  /// Returns the device-space joining page index.
  int get _deviceSpacePageIndex => _pages.indexOf(_AiSetupPage.deviceSpace);

  /// Returns the number of pages in the selected onboarding branch.
  int get _pageCount => _pages.length;

  /// Returns the complete page sequence for the selected onboarding branch.
  List<_AiSetupPage> get _pages {
    final commonPages = <_AiSetupPage>[
      _AiSetupPage.intro,
      if (widget.agreementRequired) _AiSetupPage.agreement,
      if (_storageSelectionRequired) _AiSetupPage.storage,
      _AiSetupPage.mode,
    ];
    return switch (_selectedStartMode) {
      null => commonPages,
      _AiSetupStartMode.quickStart => <_AiSetupPage>[
        ...commonPages,
        _AiSetupPage.permission,
        _AiSetupPage.backup,
        _AiSetupPage.model,
      ],
      _AiSetupStartMode.operit1Import => <_AiSetupPage>[
        ...commonPages,
        _AiSetupPage.permission,
        _AiSetupPage.backup,
        _AiSetupPage.import,
      ],
      _AiSetupStartMode.deviceSpace => <_AiSetupPage>[
        ...commonPages,
        _AiSetupPage.permission,
        _AiSetupPage.backup,
        _AiSetupPage.deviceSpace,
      ],
      _AiSetupStartMode.chatRestore => <_AiSetupPage>[
        ...commonPages,
        _AiSetupPage.permission,
        _AiSetupPage.backup,
        _AiSetupPage.restore,
        _AiSetupPage.model,
      ],
    };
  }

  /// Reports whether the agreement page is currently visible.
  bool get _isAgreementPage => _currentPage == _agreementPageIndex;
  bool get _isStoragePage => _currentPage == _storagePageIndex;

  /// Reports whether directory authorization is the current onboarding step.
  bool get _isBackupPage => _pages[_currentPage] == _AiSetupPage.backup;

  /// Reports whether the previous-installation recovery step is visible.
  bool get _isRestorePage => _pages[_currentPage] == _AiSetupPage.restore;
  bool get _isModePage => _currentPage == _modePageIndex;
  bool get _isModelPage => _currentPage == _modelPageIndex;
  bool get _isImportPage => _currentPage == _importPageIndex;

  /// Reports whether the device-space joining page is currently visible.
  bool get _isDeviceSpacePage => _currentPage == _deviceSpacePageIndex;

  bool get _isPermissionPage => _currentPage == _permissionPageIndex;

  core_proxy.ProviderCatalogEntry get _selectedCatalog {
    for (final entry in _catalogEntries) {
      if (entry.providerTypeId == _selectedProviderTypeId) {
        return entry;
      }
    }
    throw StateError('selected provider type is not in catalog');
  }

  core_proxy.ProviderCatalogEntry _deepseekCatalog(
    List<core_proxy.ProviderCatalogEntry> entries,
  ) {
    for (final entry in entries) {
      if (entry.providerTypeId == 'DEEPSEEK') {
        return entry;
      }
    }
    throw StateError('DEEPSEEK provider type is not in catalog');
  }

  @override
  void initState() {
    super.initState();
    ChatBackupService.instance.addListener(_backupChanged);
    _agreementAccepted = !widget.agreementRequired;
    _agreementWaitSeconds = widget.agreementRequired ? 5 : 0;
    WidgetsBinding.instance.addObserver(this);
    _introAnimationController = AnimationController(
      vsync: this,
      duration: const Duration(milliseconds: 3000),
    )..forward();
    _introExitController = AnimationController(
      vsync: this,
      duration: const Duration(milliseconds: 760),
    );
    final localStorage = RuntimeBootstrapManager.instance.config;
    _storageSelectionRequired = !localStorage.confirmed;
    _storageConfirmed = localStorage.confirmed;
    if (_storageConfirmed) {
      _runtimeRootController.text = localStorage.runtimeRoot;
      _workspaceRootController.text = localStorage.workspaceRoot;
      unawaited(
        _loadStoragePaths(localStorage.runtimeRoot, localStorage.workspaceRoot),
      );
    } else {
      unawaited(_loadDefaultStoragePaths());
    }
    if (_storageConfirmed) {
      unawaited(_startCoreSetupForPersistedStorage());
    }
  }

  @override
  void dispose() {
    ChatBackupService.instance.removeListener(_backupChanged);
    WidgetsBinding.instance.removeObserver(this);
    final session = _operit1SnapshotSession;
    if (session != null) {
      unawaited(session.discard());
    }
    _agreementCountdownTimer?.cancel();
    _operit1ImportProgressSubscription?.cancel();
    _introAnimationController.dispose();
    _introExitController.dispose();
    _pageController.dispose();
    _endpointController.dispose();
    _apiKeyController.dispose();
    _runtimeRootController.dispose();
    _workspaceRootController.dispose();
    super.dispose();
  }

  /// Refreshes the onboarding continue button after directory validation changes.
  void _backupChanged() {
    if (mounted) setState(() {});
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed && _isPermissionPage) {
      _refreshPermissionSnapshot();
    }
  }

  /// Starts the one Core setup task required after storage configuration.
  Future<void> _startCoreSetup() {
    final activeSetup = _coreSetupFuture;
    if (activeSetup != null) {
      return activeSetup;
    }
    final setup = _loadSetupData();
    _coreSetupFuture = setup;
    return setup.catchError((Object error, StackTrace stackTrace) {
      if (identical(_coreSetupFuture, setup)) {
        _coreSetupFuture = null;
      }
      Error.throwWithStackTrace(error, stackTrace);
    });
  }

  /// Records failures while loading setup for already configured storage.
  Future<void> _startCoreSetupForPersistedStorage() async {
    try {
      await _startCoreSetup();
    } catch (error, stackTrace) {
      ClientLogger.e(
        'Core setup failed for confirmed local storage',
        tag: 'Onboarding',
        error: error,
        stackTrace: stackTrace,
      );
    }
  }

  /// Loads the platform default runtime and workspace roots.
  Future<void> _loadDefaultStoragePaths() async {
    setState(() {
      _loadingStoragePaths = true;
      _setupError = null;
    });
    try {
      final paths = await RuntimeBootstrapManager.instance
          .localRuntimeStorageDefaultPaths();
      if (!mounted) {
        return;
      }
      setState(() {
        _runtimeRootController.text = paths.runtimeRoot;
        _workspaceRootController.text = paths.workspaceRoot;
      });
    } catch (error) {
      if (!mounted) {
        return;
      }
      setState(() {
        _setupError = '$error';
      });
    } finally {
      if (mounted) {
        setState(() {
          _loadingStoragePaths = false;
        });
      }
    }
  }

  /// Validates explicit runtime and workspace roots with the platform host.
  Future<void> _loadStoragePaths(
    String runtimeRoot,
    String workspaceRoot,
  ) async {
    setState(() {
      _loadingStoragePaths = true;
      _setupError = null;
    });
    try {
      await RuntimeBootstrapManager.instance.localRuntimeStoragePathsForRoots(
        runtimeRoot,
        workspaceRoot,
      );
    } catch (error) {
      if (!mounted) {
        return;
      }
      setState(() {
        _setupError = error is SameStorageDirectoryException
            ? AppLocalizations.of(context)!.storageDirectoriesMustDiffer
            : '$error';
      });
    } finally {
      if (mounted) {
        setState(() {
          _loadingStoragePaths = false;
        });
      }
    }
  }

  /// Initializes Core-backed setup data before permission requirements are read.
  Future<void> _loadSetupData() async {
    try {
      final setupValues = await Future.wait<Object?>(<Future<Object?>>[
        widget.clients.preferencesModelConfigManager
            .getProviderCatalogEntries(),
        _refreshPermissionSnapshot().then<Object?>((_) => null),
      ]);
      final entries =
          (setupValues.first as List<core_proxy.ProviderCatalogEntry>)
              .where((entry) => entry.pluginPackageName == null)
              .toList(growable: false);
      if (!mounted) {
        return;
      }
      final defaultCatalog = _deepseekCatalog(entries);
      _applyCatalogDefaults(defaultCatalog);
      setState(() {
        _catalogEntries = entries;
        _selectedProviderTypeId = defaultCatalog.providerTypeId;
      });
    } catch (error) {
      if (!mounted) {
        return;
      }
      setState(() {
        _setupError = '$error';
      });
      rethrow;
    }
  }

  /// Starts observing native Operit1 import progress for an active import.
  void _subscribeOperit1ImportProgress() {
    if (_operit1ImportProgressSubscription != null) {
      return;
    }
    _operit1ImportProgressSubscription = widget
        .clients
        .servicesSnapshotImportManager
        .operit1SnapshotImportProgressFlow()
        .listen(
          (progress) {
            if (!mounted ||
                !_importingOperit1Snapshot ||
                progress.stage == 'idle') {
              return;
            }
            setState(() {
              _operit1ImportProgress = progress;
            });
          },
          onError: (Object error) {
            if (!mounted) {
              return;
            }
            setState(() {
              _setupError = '$error';
            });
          },
        );
  }

  /// Starts the agreement confirmation countdown when its page becomes visible.
  void _startAgreementCountdown() {
    if (_agreementWaitSeconds == 0 || _agreementCountdownTimer != null) {
      return;
    }
    _agreementCountdownTimer = Timer.periodic(const Duration(seconds: 1), (
      timer,
    ) {
      if (!mounted) {
        timer.cancel();
        return;
      }
      setState(() {
        _agreementWaitSeconds--;
      });
      if (_agreementWaitSeconds == 0) {
        timer.cancel();
        _agreementCountdownTimer = null;
      }
    });
  }

  /// Records the current agreement version before continuing onboarding.
  Future<void> _acceptAgreement() async {
    if (_agreementWaitSeconds != 0) {
      return;
    }
    try {
      if (_storageConfirmed) {
        await OnboardingStartupRouteStrategy._markCurrentAgreementAccepted();
      }
      if (!mounted) {
        return;
      }
      setState(() {
        _agreementAccepted = true;
        _setupError = null;
      });
      await _animateToPage(_agreementPageIndex + 1);
    } catch (error) {
      if (!mounted) {
        return;
      }
      setState(() {
        _setupError = '$error';
      });
    }
  }

  void _applyCatalogDefaults(core_proxy.ProviderCatalogEntry entry) {
    _endpointController.text = entry.defaultEndpoint;
  }

  void _selectProviderType(String? providerTypeId) {
    if (providerTypeId == null) {
      return;
    }
    for (final entry in _catalogEntries) {
      if (entry.providerTypeId == providerTypeId) {
        setState(() {
          _selectedProviderTypeId = providerTypeId;
          _providerConfirmed = false;
          _configuredProviderId = null;
          _selectedModelId = null;
          _availableModels = const <core_proxy.AvailableProviderModel>[];
          _applyCatalogDefaults(entry);
        });
        return;
      }
    }
  }

  Future<void> _goToPreviousPage() async {
    if (_chatRestoreBusy) return;
    if (_currentPage == 0) {
      return;
    }
    if (_isAgreementPage) {
      await _returnToIntro();
      return;
    }
    if (_currentPage == _storagePageIndex) {
      if (widget.agreementRequired) {
        await _animateToPage(_agreementPageIndex);
        return;
      }
      await _returnToIntro();
      return;
    }
    if (_currentPage == _modePageIndex) {
      final previousIndex = _modePageIndex - 1;
      if (previousIndex == _introPageIndex) {
        await _returnToIntro();
        return;
      }
      await _animateToPage(previousIndex);
      return;
    }
    await _pageController.previousPage(
      duration: const Duration(milliseconds: 420),
      curve: Curves.easeOutQuart,
    );
  }

  Future<void> _goToNextPage() async {
    if (_chatRestoreBusy) return;
    if (_isRestorePage) {
      if (_chatBackupRestored) await _animateToPage(_modelPageIndex);
      return;
    }
    if (_currentPage == _introPageIndex) {
      await _advanceFromIntro();
      return;
    }
    if (_isAgreementPage) {
      await _acceptAgreement();
      return;
    }
    if (_isPermissionPage) {
      await _animateToPage(_pages.indexOf(_AiSetupPage.backup));
      return;
    }
    if (_isStoragePage) {
      await _confirmStorageLocation();
      return;
    }
    if (_isBackupPage) {
      if (ChatBackupService.instance.directory == null ||
          ChatBackupService.instance.needsDirectory) {
        return;
      }
      await _advanceAfterBackup();
      return;
    }
    if (_isModePage) {
      if (_selectedStartMode != null) {
        await _openPermissionSetup();
      }
      return;
    }
    if (_isModelPage) {
      await _saveModelSetup();
      return;
    }
    if (_isImportPage) {
      await _saveOperit1Import();
      return;
    }
    if (_isDeviceSpacePage) {
      await _completeDeviceSpaceSetup();
      return;
    }
    _pageController.nextPage(
      duration: const Duration(milliseconds: 460),
      curve: Curves.easeOutQuart,
    );
  }

  /// Continues the chosen setup branch after selecting or deferring backups.
  Future<void> _advanceAfterBackup() =>
      _animateToPage(switch (_selectedStartMode!) {
        _AiSetupStartMode.quickStart => _modelPageIndex,
        _AiSetupStartMode.operit1Import => _importPageIndex,
        _AiSetupStartMode.deviceSpace => _deviceSpacePageIndex,
        _AiSetupStartMode.chatRestore => _pages.indexOf(_AiSetupPage.restore),
      });

  /// Selects a new runtime root directory.
  Future<void> _selectRuntimeRoot() => _selectStorageRoot(true);

  /// Selects a new workspace root directory.
  Future<void> _selectWorkspaceRoot() => _selectStorageRoot(false);

  /// Validates a picked root before updating the storage form.
  Future<void> _selectStorageRoot(bool selectingRuntime) => pickStorageRoot(
    context: context,
    runtime: _runtimeRootController,
    workspace: _workspaceRootController,
    selectingRuntime: selectingRuntime,
    showError: (error) => setState(() => _setupError = error),
  );

  /// Clears storage errors after either editable path changes.
  void _handleStoragePathChanged(String _) {
    setState(() {
      _setupError = null;
    });
  }

  /// Persists the selected storage location and enters runtime-backed setup.
  Future<void> _confirmStorageLocation() async {
    final l10n = AppLocalizations.of(context)!;
    final runtimeRoot = _runtimeRootController.text.trim();
    final workspaceRoot = _workspaceRootController.text.trim();
    if (runtimeRoot.isEmpty || workspaceRoot.isEmpty) {
      setState(() {
        _setupError = l10n.onboardingStorageRequired;
      });
      return;
    }
    setState(() {
      _savingStorage = true;
      _setupError = null;
    });
    try {
      await RuntimeBootstrapManager.instance.localRuntimeStoragePathsForRoots(
        runtimeRoot,
        workspaceRoot,
      );
      await RuntimeBootstrapManager.instance.confirmLocalRuntimeStorage(
        runtimeRoot,
        workspaceRoot,
      );
      if (_agreementAccepted) {
        await OnboardingStartupRouteStrategy._markCurrentAgreementAccepted();
      }
      final configured =
          await OnboardingStartupRouteStrategy._hasConfiguredChatModel();
      final guideSeen = await OnboardingStartupRouteStrategy._readGuideSeen();
      if (!mounted) {
        return;
      }
      setState(() {
        _storageConfirmed = true;
      });
      if (configured || guideSeen) {
        await widget.onComplete();
        return;
      }
      await _animateToPage(_modePageIndex);
    } catch (error) {
      if (!mounted) {
        return;
      }
      setState(() {
        _setupError = error is SameStorageDirectoryException
            ? l10n.storageDirectoriesMustDiffer
            : '$error';
      });
    } finally {
      if (mounted) {
        setState(() {
          _savingStorage = false;
        });
      }
    }
  }

  Future<void> _animateToPage(int pageIndex) {
    return _pageController.animateToPage(
      pageIndex,
      duration: const Duration(milliseconds: 460),
      curve: Curves.easeOutQuart,
    );
  }

  /// Loads local setup data before entering native permission configuration.
  Future<void> _openPermissionSetup() async {
    setState(() {
      _preparingLocalSetup = true;
      _setupError = null;
    });
    try {
      await _startCoreSetup();
      if (!mounted) {
        return;
      }
      await _animateToPage(_permissionPageIndex);
    } catch (error) {
      if (!mounted) {
        return;
      }
      setState(() {
        _setupError = '$error';
      });
    } finally {
      if (mounted) {
        setState(() {
          _preparingLocalSetup = false;
        });
      }
    }
  }

  Future<void> _advanceFromIntro() async {
    if (_introExitController.isAnimating) {
      return;
    }
    await _introExitController.forward();
    if (!mounted) {
      return;
    }
    await _pageController.nextPage(
      duration: const Duration(milliseconds: 520),
      curve: Curves.easeOutQuart,
    );
    if (!mounted) {
      return;
    }
    _introExitController.value = 1;
  }

  Future<void> _returnToIntro() async {
    if (_introExitController.isAnimating) {
      return;
    }
    await _pageController.previousPage(
      duration: const Duration(milliseconds: 260),
      curve: Curves.easeOutCubic,
    );
    if (!mounted) {
      return;
    }
    await _introExitController.reverse();
  }

  Future<void> _loadAvailableModels() async {
    final formState = _modelFormKey.currentState;
    if (formState == null) {
      throw StateError('model setup form state is not ready');
    }
    if (!formState.validate()) {
      return;
    }
    final catalog = _selectedCatalog;
    setState(() {
      _loadingModels = true;
      _setupError = null;
      _selectedModelId = null;
      _availableModels = const <core_proxy.AvailableProviderModel>[];
    });
    try {
      final modelManager = widget.clients.preferencesModelConfigManager;
      const providerId = _defaultProviderId;
      final provider = await modelManager.getProviderProfile(
        providerId: providerId,
      );
      await modelManager.updateProviderProfile(
        provider: core_proxy.ProviderProfile(
          id: provider.id,
          name: catalog.displayName.trim(),
          providerTypeId: catalog.providerTypeId,
          providerType: core_proxy.ApiProviderType.fromJson(
            catalog.providerTypeId,
          ),
          authMethodId: catalog.authMethods.isEmpty
              ? null
              : catalog.authMethods.first.id,
          endpoint: _endpointController.text.trim(),
          apiKey: _apiKeyController.text.trim(),
          useMultipleApiKeys: provider.useMultipleApiKeys,
          apiKeyPool: provider.apiKeyPool,
          currentKeyIndex: provider.currentKeyIndex,
          keyRotationMode: provider.keyRotationMode,
          customHeaders: provider.customHeaders,
          requestLimitPerMinute: provider.requestLimitPerMinute,
          maxConcurrentRequests: provider.maxConcurrentRequests,
          models: provider.models,
        ),
      );
      final models = await widget.clients.application
          .getAvailableProviderModels(providerId: providerId);
      if (!mounted) {
        return;
      }
      setState(() {
        _configuredProviderId = providerId;
        _availableModels = models;
      });
    } catch (error) {
      if (!mounted) {
        return;
      }
      setState(() {
        _setupError = '$error';
      });
    } finally {
      if (mounted) {
        setState(() {
          _loadingModels = false;
        });
      }
    }
  }

  Future<void> _saveModelSetup() async {
    final l10n = AppLocalizations.of(context)!;
    final formState = _modelFormKey.currentState;
    if (formState == null) {
      throw StateError('model setup form state is not ready');
    }
    if (!formState.validate()) {
      return;
    }
    final providerId = _configuredProviderId;
    final modelId = _selectedModelId;
    if (providerId == null || providerId.isEmpty) {
      setState(() {
        _setupError = l10n.onboardingFetchModelsFirst;
      });
      return;
    }
    if (modelId == null || modelId.isEmpty) {
      setState(() {
        _setupError = l10n.onboardingChooseDefaultModel;
      });
      return;
    }
    setState(() {
      _savingModel = true;
      _setupError = null;
    });
    try {
      final modelManager = widget.clients.preferencesModelConfigManager;
      final functionManager = widget.clients.preferencesFunctionalConfigManager;
      final provider = await modelManager.getProviderProfile(
        providerId: providerId,
      );
      var selectedModelExists = false;
      for (final model in provider.models) {
        if (model.id == modelId) {
          selectedModelExists = true;
          break;
        }
      }
      if (!selectedModelExists) {
        final selectedModel = _availableModels.firstWhere(
          (model) => model.modelId == modelId,
          orElse: () => throw StateError(
            'selected model $modelId is not among the fetched models',
          ),
        );
        await modelManager.addProviderModelFromAvailable(
          providerId: providerId,
          model: selectedModel,
        );
      }
      await functionManager.setModelForFunction(
        functionType: core_proxy.FunctionType.chat,
        providerId: providerId,
        modelId: modelId,
      );
      await widget.onComplete();
    } catch (error) {
      if (!mounted) {
        return;
      }
      setState(() {
        _setupError = '$error';
      });
    } finally {
      if (mounted) {
        setState(() {
          _savingModel = false;
        });
      }
    }
  }

  Future<void> _pickOperit1Snapshot() async {
    final l10n = AppLocalizations.of(context)!;
    final previousSession = _operit1SnapshotSession;
    SnapshotImportSession? stagedSession;
    ClientLogger.v(
      'snapshot selection started',
      tag: _operit1SnapshotImportLogTag,
      verboseLevel: VerboseLevel.level2,
    );
    setState(() {
      _readingOperit1Snapshot = true;
      _setupError = null;
      _operit1Snapshot = null;
      _operit1ImportProgress = core_proxy.Operit1SnapshotImportProgress(
        stage: 'select',
        title: l10n.onboardingPickSnapshot,
        detail: l10n.onboardingPickSnapshotHelp,
        progress: 0,
        active: true,
      );
      _operit1SnapshotSession = null;
      _operit1SnapshotFileName = null;
    });
    try {
      if (previousSession != null) {
        await previousSession.discard();
      }
      final file = await SelectedFileInput.pickSnapshot();
      if (file == null) {
        return;
      }
      ClientLogger.v(
        'snapshot selected name=${file.name} bytes=${file.byteLength}',
        tag: _operit1SnapshotImportLogTag,
        verboseLevel: VerboseLevel.level2,
      );
      if (!mounted) {
        await file.close();
        return;
      }
      setState(() {
        _operit1SnapshotFileName = file.name;
      });
      var lastUploadPercent = -1;
      final session = await SnapshotImportUploader(widget.clients).stage(
        file,
        onProgress: (uploadedBytes, totalBytes) {
          final uploadPercent = totalBytes <= 0
              ? 0
              : (uploadedBytes * 100 / totalBytes).floor().clamp(0, 100);
          if (!mounted || uploadPercent == lastUploadPercent) {
            return;
          }
          lastUploadPercent = uploadPercent;
          setState(() {
            _operit1ImportProgress = core_proxy.Operit1SnapshotImportProgress(
              stage: 'upload',
              title: l10n.onboardingUploadSnapshot,
              detail: l10n.onboardingUploadProgress(uploadPercent),
              progress: uploadPercent / 100,
              active: true,
            );
          });
        },
      );
      stagedSession = session;
      if (mounted) {
        setState(() {
          _operit1ImportProgress = core_proxy.Operit1SnapshotImportProgress(
            stage: 'inspect',
            title: l10n.onboardingInspectSnapshot,
            detail: l10n.onboardingInspectSnapshotHelp,
            progress: 0,
            active: true,
          );
        });
      }
      ClientLogger.v(
        'snapshot upload completed bytes=${session.byteLength}; inspection started',
        tag: _operit1SnapshotImportLogTag,
        verboseLevel: VerboseLevel.level3,
      );
      final snapshot = await session.completeOperit1();
      ClientLogger.i(
        'snapshot inspection completed format=${snapshot.formatVersion} configs=${snapshot.modelConfig.configs.length} chats=${snapshot.chatCount} messages=${snapshot.messageCount}',
        tag: _operit1SnapshotImportLogTag,
      );
      if (!mounted) {
        await session.discard();
        return;
      }
      setState(() {
        _operit1Snapshot = snapshot;
        _operit1SnapshotSession = session;
        _operit1SnapshotFileName = file.name;
      });
    } catch (error, stackTrace) {
      ClientLogger.e(
        'snapshot selection, upload, or inspection failed',
        tag: _operit1SnapshotImportLogTag,
        error: error,
        stackTrace: stackTrace,
      );
      final session = stagedSession;
      if (session != null) {
        await session.discard();
      }
      if (!mounted) {
        return;
      }
      setState(() {
        _setupError = '$error';
      });
    } finally {
      if (mounted) {
        setState(() {
          _readingOperit1Snapshot = false;
          _operit1ImportProgress = null;
        });
      }
    }
  }

  Future<void> _saveOperit1Import() async {
    final l10n = AppLocalizations.of(context)!;
    final session = _operit1SnapshotSession;
    if (session == null) {
      setState(() {
        _setupError = l10n.onboardingSnapshotRequired;
      });
      return;
    }

    setState(() {
      _importingOperit1Snapshot = true;
      _operit1ImportProgress = core_proxy.Operit1SnapshotImportProgress(
        stage: 'prepare',
        title: l10n.onboardingPrepareImport,
        detail: l10n.onboardingPrepareMigration,
        progress: 0,
        active: true,
      );
      _setupError = null;
    });
    try {
      ClientLogger.i(
        'snapshot import started bytes=${session.byteLength}',
        tag: _operit1SnapshotImportLogTag,
      );
      _subscribeOperit1ImportProgress();
      final result = await session.commitOperit1();
      await widget.clients.application.packageManager().loadAvailablePackages();
      ClientLogger.i(
        'snapshot import completed chats=${result.importedChats} messages=${result.importedMessages} memories=${result.importedMemories} files=${result.importedFiles + result.importedExternalFiles + result.importedWorkspaceFiles}',
        tag: _operit1SnapshotImportLogTag,
      );
      await session.discard();
      await widget.onComplete();
    } catch (error, stackTrace) {
      ClientLogger.e(
        'snapshot import failed',
        tag: _operit1SnapshotImportLogTag,
        error: error,
        stackTrace: stackTrace,
      );
      if (!mounted) {
        return;
      }
      setState(() {
        _setupError = '$error';
      });
    } finally {
      if (mounted) {
        setState(() {
          _importingOperit1Snapshot = false;
        });
      }
    }
  }

  /// Completes onboarding without joining another device space.
  Future<void> _completeDeviceSpaceSetup() async {
    await widget.onComplete();
  }

  /// Completes onboarding after the shared workflow synchronizes a device space.
  Future<void> _handleJoinedDeviceSpace(core_proxy.CoreSpace _) async {
    if (!mounted) {
      return;
    }
    await widget.onComplete();
  }

  /// Mirrors shared discovery activity into onboarding navigation state.
  void _handleDeviceSpaceDiscoveryBusyChanged(bool busy) {
    if (mounted) {
      setState(() => _deviceSpaceDiscoveryBusy = busy);
    }
  }

  Future<void> _refreshPermissionSnapshot() async {
    final requirements = await _OnboardingPermissionBridge.requirements(
      widget.clients,
    );
    if (!mounted) {
      return;
    }
    setState(() {
      _requirements = requirements;
    });
  }

  Future<void> _requestPermission(String requirementId) async {
    if (_requestingPermission) return;
    setState(() {
      _requestingPermission = true;
      _setupError = null;
    });
    try {
      await _OnboardingPermissionBridge.request(widget.clients, requirementId);
      await _refreshPermissionSnapshot();
    } catch (error) {
      if (!mounted) {
        return;
      }
      setState(() {
        _setupError = '$error';
      });
    } finally {
      if (mounted) {
        setState(() {
          _requestingPermission = false;
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final runtimeRootReady = _runtimeRootController.text.trim().isNotEmpty;
    final workspaceRootReady = _workspaceRootController.text.trim().isNotEmpty;
    final storageReady =
        !_isStoragePage ||
        (!_loadingStoragePaths &&
            !_savingStorage &&
            runtimeRootReady &&
            workspaceRootReady);
    final agreementReady = !_isAgreementPage || _agreementWaitSeconds == 0;
    final modeReady = !_isModePage || _selectedStartMode != null;
    final modelReady =
        !_isModelPage ||
        (_providerConfirmed &&
            _configuredProviderId != null &&
            _configuredProviderId!.isNotEmpty &&
            _selectedModelId != null &&
            _selectedModelId!.isNotEmpty);
    final importReady = !_isImportPage || _operit1Snapshot != null;
    final deviceSpaceReady = !_isDeviceSpacePage || !_deviceSpaceDiscoveryBusy;
    final canGoForward =
        !_chatRestoreBusy &&
        (!_isRestorePage || _chatBackupRestored) &&
        !_savingModel &&
        !_loadingModels &&
        !_readingOperit1Snapshot &&
        !_importingOperit1Snapshot &&
        !_requestingPermission &&
        !_savingStorage &&
        !_preparingLocalSetup &&
        !_deviceSpaceDiscoveryBusy &&
        agreementReady &&
        storageReady &&
        modeReady &&
        modelReady &&
        importReady &&
        (!_isBackupPage ||
            (ChatBackupService.instance.directory != null &&
                !ChatBackupService.instance.needsDirectory)) &&
        deviceSpaceReady;
    final introActive = _currentPage == _introPageIndex;
    final showChrome = !introActive;

    return Material(
      color: colorScheme.surface,
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 420),
        curve: Curves.easeOutQuart,
        decoration: _backgroundDecoration(colorScheme, showChrome),
        child: SafeArea(
          child: Padding(
            padding: const EdgeInsets.fromLTRB(20, 16, 20, 18),
            child: LayoutBuilder(
              builder: (context, constraints) {
                final chromeReserved = introActive
                    ? _introExitController.value
                    : 1.0;
                return Stack(
                  clipBehavior: Clip.none,
                  children: <Widget>[
                    Column(
                      children: <Widget>[
                        SizedBox(height: 46 * chromeReserved),
                        if (chromeReserved > 0) const SizedBox(height: 18),
                        Expanded(
                          child: PageView.builder(
                            controller: _pageController,
                            physics: const NeverScrollableScrollPhysics(),
                            onPageChanged: (index) {
                              setState(() {
                                _currentPage = index;
                              });
                              if (index == _agreementPageIndex) {
                                _startAgreementCountdown();
                              }
                            },
                            itemCount: _pageCount,
                            itemBuilder: (context, index) {
                              switch (_pages[index]) {
                                case _AiSetupPage.intro:
                                  return _AiSetupIntroPage(
                                    animation: _introAnimationController,
                                    exitAnimation: _introExitController,
                                  );
                                case _AiSetupPage.agreement:
                                  return _AiSetupAgreementPage(
                                    waitSeconds: _agreementWaitSeconds,
                                  );
                                case _AiSetupPage.permission:
                                  return _AiSetupPermissionPage(
                                    requirements: _requirements,
                                    requesting: _requestingPermission,
                                    onRefresh: _refreshPermissionSnapshot,
                                    onRequest: _requestPermission,
                                    errorText: _setupError,
                                  );
                                case _AiSetupPage.storage:
                                  return _AiSetupStoragePage(
                                    runtimeRootController:
                                        _runtimeRootController,
                                    workspaceRootController:
                                        _workspaceRootController,
                                    loading: _loadingStoragePaths,
                                    saving: _savingStorage,
                                    onChooseRuntimeRoot: _selectRuntimeRoot,
                                    onChooseWorkspaceRoot: _selectWorkspaceRoot,
                                    onPathChanged: _handleStoragePathChanged,
                                    errorText: _setupError,
                                  );
                                case _AiSetupPage.backup:
                                  return Center(
                                    child: SingleChildScrollView(
                                      padding: const EdgeInsets.all(16),
                                      child: ChatBackupDirectoryPanel(
                                        onDeferred: _advanceAfterBackup,
                                        onSelected: () {
                                          if (mounted) setState(() {});
                                        },
                                      ),
                                    ),
                                  );
                                case _AiSetupPage.mode:
                                  return _AiSetupModePage(
                                    selectedMode: _selectedStartMode,
                                    onModeChanged: (value) {
                                      setState(() {
                                        _selectedStartMode = value;
                                        _setupError = null;
                                      });
                                    },
                                  );
                                case _AiSetupPage.restore:
                                  return SingleChildScrollView(
                                    padding: const EdgeInsets.all(16),
                                    child: ChatBackupRestorePanel(
                                      onRestored: () {
                                        if (mounted) {
                                          setState(
                                            () => _chatBackupRestored = true,
                                          );
                                        }
                                      },
                                      onBusyChanged: (busy) {
                                        if (mounted) {
                                          setState(
                                            () => _chatRestoreBusy = busy,
                                          );
                                        }
                                      },
                                    ),
                                  );
                                case _AiSetupPage.model:
                                  return _AiSetupModelPage(
                                    formKey: _modelFormKey,
                                    catalogEntries: _catalogEntries,
                                    selectedProviderTypeId:
                                        _selectedProviderTypeId,
                                    providerConfirmed: _providerConfirmed,
                                    endpointController: _endpointController,
                                    apiKeyController: _apiKeyController,
                                    availableModels: _availableModels,
                                    selectedModelId: _selectedModelId,
                                    loadingModels: _loadingModels,
                                    onProviderChanged: _selectProviderType,
                                    onProviderConfirmed: () {
                                      setState(() {
                                        _providerConfirmed = true;
                                        _setupError = null;
                                      });
                                    },
                                    onLoadModels: _loadAvailableModels,
                                    onModelChanged: (value) {
                                      setState(() {
                                        _selectedModelId = value;
                                      });
                                    },
                                    errorText: _setupError,
                                  );
                                case _AiSetupPage.import:
                                  return OnboardingSnapshotImportPage(
                                    snapshot: _operit1Snapshot,
                                    fileName: _operit1SnapshotFileName,
                                    reading: _readingOperit1Snapshot,
                                    importing: _importingOperit1Snapshot,
                                    progress: _operit1ImportProgress,
                                    onPickSnapshot: _pickOperit1Snapshot,
                                    errorText: _setupError,
                                  );
                                case _AiSetupPage.deviceSpace:
                                  return _AiSetupDeviceSpacePage(
                                    clients: widget.clients,
                                    enabled: !_deviceSpaceDiscoveryBusy,
                                    onJoined: _handleJoinedDeviceSpace,
                                    onBusyChanged:
                                        _handleDeviceSpaceDiscoveryBusyChanged,
                                  );
                              }
                            },
                          ),
                        ),
                        SizedBox(height: 56 * chromeReserved),
                      ],
                    ),
                    _AiSetupSharedChrome(
                      introActive: introActive,
                      introAnimation: _introAnimationController,
                      exitAnimation: _introExitController,
                      constraints: constraints,
                      canGoForward: canGoForward,
                      currentPage: _currentPage,
                      pageCount: _pageCount,
                      progressLabel: _progressLabel,
                      primaryActionLabel: _primaryActionLabel,
                      canSkip:
                          !_chatRestoreBusy &&
                          _agreementAccepted &&
                          _storageConfirmed &&
                          ((ChatBackupService.instance.directory != null &&
                                  !ChatBackupService.instance.needsDirectory) ||
                              ChatBackupService.instance.promptDeferred),
                      isAgreementPage: _isAgreementPage,
                      isPermissionPage: _isPermissionPage,
                      onBack: _goToPreviousPage,
                      onPrimary: _primaryAction,
                      onSkip: () {
                        widget.onSkip();
                      },
                    ),
                  ],
                );
              },
            ),
          ),
        ),
      ),
    );
  }

  String get _primaryActionLabel {
    final l10n = AppLocalizations.of(context)!;
    if (_isAgreementPage) {
      if (_agreementWaitSeconds > 0) {
        return l10n.onboardingWait;
      }
      return l10n.onboardingAgree;
    }
    if (_isStoragePage) {
      if (_savingStorage) {
        return l10n.onboardingSaving;
      }
      return l10n.onboardingConfirm;
    }
    if (_isModePage) {
      if (_preparingLocalSetup) {
        return l10n.onboardingPreparing;
      }
      return l10n.onboardingContinue;
    }
    if (_isModelPage) {
      if (_loadingModels) {
        return l10n.onboardingFetching;
      }
      return _savingModel ? l10n.onboardingSaving : l10n.onboardingContinue;
    }
    if (_isImportPage) {
      if (_readingOperit1Snapshot) {
        return l10n.onboardingReading;
      }
      return _importingOperit1Snapshot
          ? l10n.onboardingImporting
          : l10n.onboardingContinue;
    }
    if (_isDeviceSpacePage) {
      return _deviceSpaceDiscoveryBusy
          ? l10n.onboardingWorking
          : l10n.onboardingDone;
    }
    if (_isPermissionPage) {
      return l10n.onboardingContinue;
    }
    return l10n.onboardingContinue;
  }

  String get _progressLabel {
    final l10n = AppLocalizations.of(context)!;
    if (_isRestorePage) return AppLocalizations.of(context)!.chatRestoreTitle;
    if (_isBackupPage) return AppLocalizations.of(context)!.chatBackupTitle;
    if (_isAgreementPage) {
      return l10n.onboardingAgreement;
    }
    if (_isStoragePage) {
      return l10n.onboardingStorage;
    }
    if (_isModePage) {
      return l10n.onboardingMode;
    }
    if (_isModelPage) {
      return l10n.onboardingModelSetup;
    }
    if (_isImportPage) {
      return l10n.onboardingImportSetup;
    }
    if (_isDeviceSpacePage) {
      return l10n.onboardingDeviceSpace;
    }
    if (_isPermissionPage) {
      return l10n.onboardingPermissions;
    }
    return l10n.onboardingWelcome;
  }

  VoidCallback get _primaryAction {
    return () {
      _goToNextPage();
    };
  }

  BoxDecoration _backgroundDecoration(
    ColorScheme colorScheme,
    bool showChrome,
  ) {
    if (showChrome) {
      return BoxDecoration(color: colorScheme.surface);
    }
    return BoxDecoration(
      gradient: LinearGradient(
        begin: Alignment.topCenter,
        end: Alignment.bottomCenter,
        colors: <Color>[
          Color.alphaBlend(
            colorScheme.primary.withValues(alpha: 0.08),
            colorScheme.surface,
          ),
          colorScheme.surface,
          Color.alphaBlend(
            colorScheme.tertiary.withValues(alpha: 0.06),
            colorScheme.surface,
          ),
        ],
        stops: const <double>[0, 0.52, 1],
      ),
    );
  }
}

class _AiSetupProgressPill extends StatelessWidget {
  const _AiSetupProgressPill({
    required this.currentPage,
    required this.pageCount,
    required this.color,
    required this.trackColor,
    required this.textColor,
    required this.label,
  });

  final int currentPage;
  final int pageCount;
  final Color color;
  final Color trackColor;
  final Color textColor;
  final String label;

  @override
  Widget build(BuildContext context) {
    final textTheme = Theme.of(context).textTheme;
    final progress = (currentPage + 1) / pageCount;
    return Container(
      height: 40,
      padding: const EdgeInsets.symmetric(horizontal: 12),
      decoration: BoxDecoration(
        color: trackColor.withValues(alpha: 0.72),
        borderRadius: BorderRadius.circular(99),
      ),
      child: Row(
        children: <Widget>[
          Expanded(
            child: Column(
              mainAxisAlignment: MainAxisAlignment.center,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: <Widget>[
                Text(
                  label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: textTheme.labelSmall?.copyWith(
                    color: textColor,
                    fontWeight: OperitFontWeight.bold,
                    letterSpacing: 0,
                    height: 1,
                  ),
                ),
                const SizedBox(height: 5),
                LinearProgressIndicator(
                  value: progress,
                  minHeight: 3,
                  color: color,
                  backgroundColor: textColor.withValues(alpha: 0.16),
                  borderRadius: BorderRadius.circular(99),
                ),
              ],
            ),
          ),
          const SizedBox(width: 10),
          Text(
            '${currentPage + 1}/$pageCount',
            maxLines: 1,
            style: textTheme.labelSmall?.copyWith(
              color: textColor,
              fontWeight: OperitFontWeight.bold,
              letterSpacing: 0,
            ),
          ),
        ],
      ),
    );
  }
}

class _AiSetupSharedChrome extends StatelessWidget {
  const _AiSetupSharedChrome({
    required this.introActive,
    required this.introAnimation,
    required this.exitAnimation,
    required this.constraints,
    required this.canGoForward,
    required this.currentPage,
    required this.pageCount,
    required this.progressLabel,
    required this.primaryActionLabel,
    required this.canSkip,
    required this.isAgreementPage,
    required this.isPermissionPage,
    required this.onBack,
    required this.onPrimary,
    required this.onSkip,
  });

  final bool introActive;
  final Animation<double> introAnimation;
  final Animation<double> exitAnimation;
  final BoxConstraints constraints;
  final bool canGoForward;
  final int currentPage;
  final int pageCount;
  final String progressLabel;
  final String primaryActionLabel;
  final bool canSkip;
  final bool isAgreementPage;
  final bool isPermissionPage;
  final VoidCallback onBack;
  final VoidCallback onPrimary;
  final VoidCallback onSkip;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final colorScheme = Theme.of(context).colorScheme;
    final textTheme = Theme.of(context).textTheme;
    return AnimatedBuilder(
      animation: Listenable.merge(<Listenable>[introAnimation, exitAnimation]),
      builder: (context, child) {
        final introProgress = CurvedAnimation(
          parent: introAnimation,
          curve: const Interval(0, 0.68, curve: Curves.easeOutCubic),
        ).value;
        final exitProgress = CurvedAnimation(
          parent: exitAnimation,
          curve: Curves.easeInOutCubic,
        ).value;
        final loadingProgress = CurvedAnimation(
          parent: introAnimation,
          curve: const Interval(0.20, 0.58, curve: Curves.easeOutCubic),
        ).value;
        final loadingOpacity = introActive
            ? (math.sin(loadingProgress * math.pi) * (1 - exitProgress))
                  .clamp(0.0, 1.0)
                  .toDouble()
            : 0.0;
        final introLift = CurvedAnimation(
          parent: introAnimation,
          curve: const Interval(0.78, 0.92, curve: Curves.easeInOutCubic),
        ).value;
        final bodyProgress = CurvedAnimation(
          parent: introAnimation,
          curve: const Interval(0.92, 1, curve: Curves.easeOutCubic),
        ).value;
        final chromeProgress = introActive ? exitProgress : 1.0;
        final compact = constraints.maxHeight < 560;
        const chromeBarHeight = 40.0;
        final introLogoSize = compact ? 82.0 : 96.0;
        final introTitleFontSize = textTheme.headlineMedium?.fontSize ?? 28;
        final introScale = lerpDouble(0.96, 1, introProgress)!;
        final scaledIntroLogoSize = introLogoSize * introScale;
        final scaledIntroTitleFontSize = introTitleFontSize * introScale;
        final chromeTitleFontSize = textTheme.titleMedium?.fontSize ?? 16;
        final introBrandHeight =
            scaledIntroLogoSize + 18 + scaledIntroTitleFontSize * 1.18;
        final introBrandTop =
            (constraints.maxHeight - introBrandHeight) * 0.5 - 76 * introLift;
        final logoSize = lerpDouble(scaledIntroLogoSize, 28, chromeProgress)!;
        final chromeLogoTop = (chromeBarHeight - 28) * 0.5;
        final logoTop = lerpDouble(
          introBrandTop,
          chromeLogoTop,
          chromeProgress,
        )!;
        final logoLeft = lerpDouble(
          (constraints.maxWidth - scaledIntroLogoSize) * 0.5,
          0,
          chromeProgress,
        )!;
        final logoTextOpacity = introActive
            ? introProgress
            : Curves.easeOutCubic.transform(chromeProgress);
        final titleFontSize = lerpDouble(
          scaledIntroTitleFontSize,
          chromeTitleFontSize,
          chromeProgress,
        )!;
        final chromeTitleLeft = logoLeft + logoSize + 10;
        final introTitleTop = introBrandTop + scaledIntroLogoSize + 18;
        final chromeTitleTop = (chromeBarHeight - titleFontSize) * 0.5 - 1;
        final titleTop = lerpDouble(
          introTitleTop,
          chromeTitleTop,
          chromeProgress,
        )!;
        final titleAlignmentX = lerpDouble(0, -1, chromeProgress)!;
        final buttonWidth = constraints.maxWidth < 360 ? 124.0 : 132.0;
        final buttonHeight = lerpDouble(44, 46, chromeProgress)!;
        final buttonLeft = lerpDouble(
          (constraints.maxWidth - buttonWidth) * 0.5,
          constraints.maxWidth - buttonWidth,
          chromeProgress,
        )!;
        final buttonTop = lerpDouble(
          constraints.maxHeight * 0.5 + (compact ? 146 : 170),
          constraints.maxHeight - buttonHeight,
          chromeProgress,
        )!;
        final progressOpacity = introActive
            ? Curves.easeOutCubic.transform(exitProgress)
            : 1.0;
        final skipOpacity = introActive
            ? Curves.easeOutCubic.transform(exitProgress)
            : 1.0;
        return Stack(
          clipBehavior: Clip.none,
          children: <Widget>[
            Positioned(
              left: logoLeft,
              top: logoTop,
              child: IgnorePointer(
                child: OperitLogoMark(
                  size: logoSize,
                  color: colorScheme.primary.withValues(
                    alpha: logoTextOpacity.clamp(0.0, 1.0).toDouble(),
                  ),
                ),
              ),
            ),
            Positioned(
              left: 0,
              top: titleTop,
              width: constraints.maxWidth,
              child: IgnorePointer(
                child: Transform.translate(
                  offset: Offset(
                    lerpDouble(0, chromeTitleLeft, chromeProgress)!,
                    0,
                  ),
                  child: Align(
                    alignment: Alignment(titleAlignmentX, 0),
                    child: RuntimeBootstrapBrandText(
                      opacity: logoTextOpacity,
                      fontSize: titleFontSize,
                      height: lerpDouble(1.18, 1.0, chromeProgress),
                    ),
                  ),
                ),
              ),
            ),
            Positioned(
              left: 0,
              top: introTitleTop + scaledIntroTitleFontSize * 1.18 + 26,
              width: constraints.maxWidth,
              child: IgnorePointer(
                child: Opacity(
                  opacity: loadingOpacity,
                  child: Transform.translate(
                    offset: Offset(0, 8 * (1 - loadingProgress)),
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      children: <Widget>[
                        RuntimeBootstrapLiquidProgress(
                          color: colorScheme.primary,
                          trackColor: colorScheme.surfaceContainerHighest,
                          progress: introAnimation.value,
                        ),
                        const SizedBox(height: 10),
                        Text(
                          l10n.onboardingPreparingRuntime,
                          style: textTheme.labelMedium?.copyWith(
                            color: colorScheme.onSurfaceVariant,
                            fontWeight: OperitFontWeight.bold,
                            letterSpacing: 0,
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
            Positioned(
              right: 0,
              top: 0,
              height: chromeBarHeight,
              child: IgnorePointer(
                ignoring: skipOpacity == 0,
                child: Opacity(
                  opacity: skipOpacity,
                  child: Center(
                    child: TextButton(
                      onPressed: canSkip ? onSkip : null,
                      style: TextButton.styleFrom(
                        minimumSize: const Size(0, 36),
                        padding: const EdgeInsets.symmetric(horizontal: 12),
                        tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                      ),
                      child: Text(l10n.onboardingSkip),
                    ),
                  ),
                ),
              ),
            ),
            Positioned(
              left: 0,
              bottom: 2,
              child: IgnorePointer(
                ignoring: chromeProgress == 0,
                child: Opacity(
                  opacity: progressOpacity,
                  child: IconButton(
                    onPressed: currentPage == 0 ? null : onBack,
                    icon: const Icon(Icons.arrow_back_rounded),
                    color: colorScheme.primary,
                    disabledColor: colorScheme.onSurface.withValues(alpha: 0.3),
                    tooltip: l10n.onboardingPreviousPage,
                  ),
                ),
              ),
            ),
            Positioned(
              left: 58,
              right: buttonWidth + 8,
              bottom: 5,
              child: IgnorePointer(
                ignoring: chromeProgress == 0,
                child: Opacity(
                  opacity: progressOpacity,
                  child: _AiSetupProgressPill(
                    currentPage: currentPage,
                    pageCount: pageCount,
                    color: colorScheme.primary,
                    trackColor: colorScheme.surfaceContainerHighest,
                    textColor: colorScheme.onSurfaceVariant,
                    label: progressLabel,
                  ),
                ),
              ),
            ),
            Positioned(
              left: buttonLeft,
              top: buttonTop,
              width: buttonWidth,
              height: buttonHeight,
              child: Opacity(
                opacity: bodyProgress,
                child: FilledButton(
                  onPressed: canGoForward ? onPrimary : null,
                  style: FilledButton.styleFrom(
                    padding: const EdgeInsets.symmetric(horizontal: 10),
                    shape: RoundedRectangleBorder(
                      borderRadius: BorderRadius.circular(18),
                    ),
                  ),
                  child: AnimatedSwitcher(
                    duration: const Duration(milliseconds: 180),
                    child: Row(
                      key: ValueKey<String>(
                        introActive && chromeProgress < 0.5
                            ? 'intro-action'
                            : primaryActionLabel,
                      ),
                      mainAxisSize: MainAxisSize.min,
                      mainAxisAlignment: MainAxisAlignment.center,
                      children: <Widget>[
                        Flexible(
                          child: Text(
                            introActive && chromeProgress < 0.5
                                ? l10n.onboardingStart
                                : primaryActionLabel,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                          ),
                        ),
                        const SizedBox(width: 6),
                        Icon(
                          isAgreementPage || isPermissionPage
                              ? Icons.check_rounded
                              : Icons.arrow_forward_rounded,
                          size: 18,
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ],
        );
      },
    );
  }
}

class _AiSetupIntroPage extends StatelessWidget {
  const _AiSetupIntroPage({
    required this.animation,
    required this.exitAnimation,
  });

  final Animation<double> animation;
  final Animation<double> exitAnimation;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final colorScheme = Theme.of(context).colorScheme;
    final textTheme = Theme.of(context).textTheme;
    final bodyColor = colorScheme.onSurfaceVariant;
    return ColoredBox(
      color: Colors.transparent,
      child: AnimatedBuilder(
        animation: Listenable.merge(<Listenable>[animation, exitAnimation]),
        builder: (context, child) {
          final bodyProgress = CurvedAnimation(
            parent: animation,
            curve: const Interval(0.92, 1, curve: Curves.easeOutCubic),
          ).value;
          final exitProgress = CurvedAnimation(
            parent: exitAnimation,
            curve: Curves.easeOutCubic,
          ).value;
          return LayoutBuilder(
            builder: (context, constraints) {
              final compact = constraints.maxHeight < 560;
              return Center(
                child: SingleChildScrollView(
                  padding: EdgeInsets.symmetric(vertical: compact ? 16 : 24),
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(maxWidth: 440),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.center,
                      children: <Widget>[
                        SizedBox(height: compact ? 126 : 154),
                        Opacity(
                          opacity: (bodyProgress * (1 - exitProgress))
                              .clamp(0.0, 1.0)
                              .toDouble(),
                          child: Transform.translate(
                            offset: Offset(
                              0,
                              18 * (1 - bodyProgress) - 22 * exitProgress,
                            ),
                            child: Padding(
                              padding: const EdgeInsets.symmetric(
                                horizontal: 12,
                              ),
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.center,
                                children: <Widget>[
                                  ConstrainedBox(
                                    constraints: const BoxConstraints(
                                      maxWidth: 420,
                                    ),
                                    child: Text(
                                      l10n.onboardingTagline,
                                      textAlign: TextAlign.center,
                                      maxLines: 1,
                                      style: textTheme.titleSmall?.copyWith(
                                        color: bodyColor,
                                        height: 1.2,
                                        fontWeight: OperitFontWeight.bold,
                                        letterSpacing: 0,
                                      ),
                                    ),
                                  ),
                                ],
                              ),
                            ),
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              );
            },
          );
        },
      ),
    );
  }
}

class _SetupSectionHeader extends StatelessWidget {
  const _SetupSectionHeader({
    required this.icon,
    required this.eyebrow,
    required this.title,
    required this.description,
  });

  final IconData icon;
  final String eyebrow;
  final String title;
  final String description;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final textTheme = Theme.of(context).textTheme;
    return Padding(
      padding: const EdgeInsets.fromLTRB(2, 2, 2, 0),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          Row(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              Container(
                width: 32,
                height: 32,
                decoration: BoxDecoration(
                  color: colorScheme.primary.withValues(alpha: 0.10),
                  borderRadius: BorderRadius.circular(12),
                ),
                child: Icon(icon, color: colorScheme.primary, size: 18),
              ),
              const SizedBox(width: 10),
              Text(
                eyebrow,
                style: textTheme.labelLarge?.copyWith(
                  color: colorScheme.primary,
                  fontWeight: OperitFontWeight.bold,
                  letterSpacing: 0,
                ),
              ),
            ],
          ),
          const SizedBox(height: 14),
          Text(
            title,
            style: textTheme.headlineSmall?.copyWith(
              color: colorScheme.onSurface,
              fontWeight: OperitFontWeight.bold,
              height: 1.08,
              letterSpacing: 0,
            ),
          ),
          const SizedBox(height: 8),
          ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 480),
            child: Text(
              description,
              style: textTheme.bodyMedium?.copyWith(
                color: colorScheme.onSurfaceVariant,
                height: 1.36,
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _AiSetupModePage extends StatelessWidget {
  const _AiSetupModePage({
    required this.selectedMode,
    required this.onModeChanged,
  });

  final _AiSetupStartMode? selectedMode;
  final ValueChanged<_AiSetupStartMode> onModeChanged;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return Align(
      alignment: Alignment.topCenter,
      child: SingleChildScrollView(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 8),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 560),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: <Widget>[
              _SetupSectionHeader(
                icon: Icons.route_rounded,
                eyebrow: l10n.onboardingMode,
                title: l10n.onboardingChooseMode,
                description: l10n.onboardingChooseModeHelp,
              ),
              const SizedBox(height: 22),
              _SetupModeTile(
                icon: Icons.flash_on_rounded,
                title: l10n.onboardingQuickStart,
                subtitle: l10n.onboardingQuickStartHelp,
                selected: selectedMode == _AiSetupStartMode.quickStart,
                onTap: () => onModeChanged(_AiSetupStartMode.quickStart),
              ),
              const SizedBox(height: 10),
              _SetupModeTile(
                icon: Icons.move_to_inbox_rounded,
                title: l10n.settingsDataImportOperit1Snapshot,
                subtitle: l10n.onboardingImportLegacyHelp,
                selected: selectedMode == _AiSetupStartMode.operit1Import,
                onTap: () => onModeChanged(_AiSetupStartMode.operit1Import),
              ),
              const SizedBox(height: 10),
              _SetupModeTile(
                icon: Icons.cloud_sync_rounded,
                title: l10n.onboardingJoinExisting,
                subtitle: l10n.onboardingJoinExistingHelp,
                selected: selectedMode == _AiSetupStartMode.deviceSpace,
                onTap: () => onModeChanged(_AiSetupStartMode.deviceSpace),
              ),
              const SizedBox(height: 10),
              _SetupModeTile(
                icon: Icons.restore_rounded,
                title: AppLocalizations.of(context)!.chatRestoreOnboardingTitle,
                subtitle: AppLocalizations.of(
                  context,
                )!.chatRestoreOnboardingDescription,
                selected: selectedMode == _AiSetupStartMode.chatRestore,
                onTap: () => onModeChanged(_AiSetupStartMode.chatRestore),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _AiSetupDeviceSpacePage extends StatelessWidget {
  const _AiSetupDeviceSpacePage({
    required this.clients,
    required this.enabled,
    required this.onJoined,
    required this.onBusyChanged,
  });

  final GeneratedCoreProxyClients clients;
  final bool enabled;
  final Future<void> Function(core_proxy.CoreSpace deviceSpace) onJoined;
  final ValueChanged<bool> onBusyChanged;

  /// Builds nearby device-space discovery inside the onboarding flow.
  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return Align(
      alignment: Alignment.topCenter,
      child: SingleChildScrollView(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 8),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 560),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: <Widget>[
              _SetupSectionHeader(
                icon: Icons.cloud_sync_rounded,
                eyebrow: l10n.onboardingDeviceSpace,
                title: l10n.onboardingJoinSpace,
                description: l10n.onboardingJoinSpaceHelp,
              ),
              const SizedBox(height: 22),
              DeviceSpaceDiscoveryPanel(
                clients: clients,
                enabled: enabled,
                onJoined: onJoined,
                onBusyChanged: onBusyChanged,
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _AiSetupAgreementPage extends StatelessWidget {
  const _AiSetupAgreementPage({required this.waitSeconds});

  final int waitSeconds;

  /// Builds the user agreement and privacy policy reading view.
  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final textTheme = Theme.of(context).textTheme;
    final bodyStyle = textTheme.bodyMedium?.copyWith(
      color: colorScheme.onSurfaceVariant,
      height: 1.5,
    );
    final headingStyle = textTheme.titleMedium?.copyWith(
      color: colorScheme.onSurface,
      fontWeight: OperitFontWeight.bold,
      letterSpacing: 0,
    );
    final boldBodyStyle = bodyStyle?.copyWith(
      fontWeight: OperitFontWeight.bold,
    );

    final l10n = AppLocalizations.of(context)!;
    final isEnglish = l10n.localeName.startsWith('en');

    return Align(
      alignment: Alignment.topCenter,
      child: SingleChildScrollView(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 8),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 680),
          child: SelectionArea(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: <Widget>[
                _SetupSectionHeader(
                  icon: Icons.description_outlined,
                  eyebrow: l10n.onboardingAgreement,
                  title: l10n.onboardingAgreementTitle,
                  description: l10n.onboardingAgreementHelp,
                ),
                const SizedBox(height: 12),
                Text(
                  l10n.onboardingAgreementVersion(
                    OnboardingStartupRouteStrategy._currentAgreementVersion,
                  ),
                  style: textTheme.labelMedium?.copyWith(
                    color: colorScheme.onSurfaceVariant,
                    letterSpacing: 0,
                  ),
                ),
                if (waitSeconds > 0) ...<Widget>[
                  const SizedBox(height: 8),
                  Text(
                    l10n.onboardingAgreementWait(waitSeconds),
                    style: textTheme.labelMedium?.copyWith(
                      color: colorScheme.primary,
                      letterSpacing: 0,
                    ),
                  ),
                ],
                const SizedBox(height: 20),
                Container(
                  padding: const EdgeInsets.all(20),
                  decoration: BoxDecoration(
                    color: colorScheme.surfaceContainerLow,
                    border: Border.all(
                      color: colorScheme.outlineVariant.withValues(alpha: 0.6),
                    ),
                    borderRadius: BorderRadius.circular(8),
                  ),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: isEnglish
                        ? _buildEnglishAgreementBody(
                            bodyStyle,
                            headingStyle,
                            boldBodyStyle,
                          )
                        : _buildChineseAgreementBody(
                            bodyStyle,
                            headingStyle,
                            boldBodyStyle,
                          ),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  List<Widget> _buildChineseAgreementBody(
    TextStyle? bodyStyle,
    TextStyle? headingStyle,
    TextStyle? boldBodyStyle,
  ) {
    return <Widget>[
      Text('人话版协议（非法律版本）', style: headingStyle),
      const SizedBox(height: 10),
      Text(
        '和你一样，我们看到一长串用户协议的时候也会感觉头大，所以我们把中文严谨版协议压缩成这份相对来说更便于理解的版本。',
        style: bodyStyle,
      ),
      const SizedBox(height: 12),
      Text('若这份"人话版协议"与中文严谨版不一致，以中文严谨版为准。', style: boldBodyStyle),
      const SizedBox(height: 12),
      Text(
        'Operit 2 是在您的设备上运行的开源客户端。我们不运营模型推理服务、不托管聊天记录，也不向您提供共享 API Key。您配置云模型、语音、搜索、绘图、MCP 或其他网络功能时，数据会直接发送给相应服务商，并受其条款和隐私政策约束；本地模型在设备内推理。',
        style: bodyStyle,
      ),
      const SizedBox(height: 12),
      Text(
        '应用可能使用文件、终端、自动化、系统授权、Root、ADB 和扩展等能力。请在执行前核对内容、备份重要数据并谨慎授予权限。因您的操作、配置、第三方服务或第三方扩展造成的设备、数据、账号或其他损失，应由实际操作人依适用法律处理。',
        style: bodyStyle,
      ),
      const SizedBox(height: 12),
      Text(
        '市场中的插件、脚本、Skill、工具包和其他第三方内容，其著作权及责任归作者或权利人所有。展示或安装不代表 Operit 2 对其作出保证、背书或取得权利。',
        style: bodyStyle,
      ),
      const Padding(
        padding: EdgeInsets.symmetric(vertical: 22),
        child: Divider(),
      ),
      Text('严谨版法律协议', style: headingStyle),
      const SizedBox(height: 12),
      Text(
        '1. 适用范围与协议版本\n本协议适用于 Operit 2 官方发布的客户端及其可选在线功能。使用本应用即表示您已阅读并同意当前版本。应用会记录您确认的版本；协议发生实质更新时，将要求重新确认。开源代码许可由仓库根目录 LICENSE 所载 GNU AGPL-3.0 规定，本协议不排除或缩减适用法律及开源许可证赋予您的权利。',
        style: bodyStyle,
      ),
      const SizedBox(height: 14),
      Text(
        '2. 产品定位与第三方服务\nOperit 2 不提供大语言模型推理、共享 API Key、聊天请求中转或聊天记录云端托管。您自行选择、配置和启用第三方服务，并自行判断服务商、模型、端点和扩展的安全性、合法性与适用性，妥善保管凭据。',
        style: bodyStyle,
      ),
      const SizedBox(height: 14),
      Text(
        '3. 数据处理与隐私\n聊天记录、角色卡、记忆、模型配置和 API Key 通常保存在设备的应用数据中。您主动导出、备份、上传文件、使用第三方网络功能或向外部 HTTP 服务提交请求时，相关数据将依您的操作被复制、传输或披露。市场、公告、更新检查、GitHub 登录和发布等功能会访问 Operit 2、GitHub 或相关第三方资源。',
        style: bodyStyle,
      ),
      const SizedBox(height: 14),
      Text(
        '4. 对外部署与运营责任\n外部 HTTP 服务、机器人、自动回复及类似能力由您选择启用。您将其开放给他人或公众使用时，应作为实际部署或运营者负责访问控制、用户授权、内容安全、数据保护、未成年人保护、必要提示和其他适用义务。',
        style: bodyStyle,
      ),
      const SizedBox(height: 14),
      Text(
        '5. 合法使用与内容责任\n您应遵守适用法律法规、第三方服务规则及平台规则，不得利用本应用、扩展或配置实施违法活动、侵害他人权益、未经授权访问系统或数据，或传播违法有害内容。AI 输出可能包含错误、遗漏或偏差，不构成医疗、法律、金融或其他专业建议。',
        style: bodyStyle,
      ),
      const SizedBox(height: 14),
      Text(
        '6. 软件按现状提供\n在适用法律允许的范围内，本软件按“现状”和“可用”状态提供。贡献者不对软件或第三方服务的持续可用性、准确性、安全性、适销性、特定用途适用性或不侵权作出明示或默示保证。',
        style: bodyStyle,
      ),
      const SizedBox(height: 14),
      Text(
        '7. 协议更新与联系\n我们可能因功能、法律或安全要求更新本协议，并在应用内提供当前版本。对用户权益有实质影响的更新，将通过提高协议版本并要求重新确认的方式生效。您可通过项目仓库、应用内反馈入口或公开联系渠道提出问题和意见。',
        style: bodyStyle,
      ),
    ];
  }

  List<Widget> _buildEnglishAgreementBody(
    TextStyle? bodyStyle,
    TextStyle? headingStyle,
    TextStyle? boldBodyStyle,
  ) {
    return <Widget>[
      Text('Plain-Language Version (Non-Legal)', style: headingStyle),
      const SizedBox(height: 10),
      Text(
        'Just like you, we also feel overwhelmed when we see a long user agreement. So we\'ve condensed the official Chinese agreement into this easier-to-understand version.',
        style: bodyStyle,
      ),
      const SizedBox(height: 12),
      Text(
        'If there is any inconsistency between this "plain-language version" and the official Chinese version, the official Chinese version shall prevail.',
        style: boldBodyStyle,
      ),
      const SizedBox(height: 12),
      Text(
        'Operit 2 is an open-source client that runs on your device. We do not operate model inference services, host chat records, or provide shared API keys. When you configure cloud models, voice, search, drawing, MCP, or other network features, your data is sent directly to the respective service providers and is governed by their terms and privacy policies; local models run inference on your device.',
        style: bodyStyle,
      ),
      const SizedBox(height: 12),
      Text(
        'The app may use file, terminal, automation, system authorization, Root, ADB, and extension capabilities. Please verify content before execution, back up important data, and grant permissions cautiously. Any damage to devices, data, accounts, or other losses caused by your actions, configurations, third-party services, or third-party extensions shall be handled by the actual operator in accordance with applicable law.',
        style: bodyStyle,
      ),
      const SizedBox(height: 12),
      Text(
        'Plugins, scripts, Skills, tool packages, and other third-party content in the marketplace have their copyrights and responsibilities held by their respective authors or rights holders. Displaying or installing them does not imply that Operit 2 warrants, endorses, or acquires rights to them.',
        style: bodyStyle,
      ),
      const Padding(
        padding: EdgeInsets.symmetric(vertical: 22),
        child: Divider(),
      ),
      Text('Official Legal Agreement', style: headingStyle),
      const SizedBox(height: 12),
      Text(
        '1. Scope and Agreement Version\nThis agreement applies to the officially released Operit 2 client and its optional online features. Using this application constitutes your acknowledgment and agreement to the current version. The application records the version you confirmed; substantive updates to the agreement will require re-confirmation. The open-source license is governed by the GNU AGPL-3.0 as set forth in the LICENSE file at the repository root. This agreement does not exclude or diminish rights granted to you by applicable law and the open-source license.',
        style: bodyStyle,
      ),
      const SizedBox(height: 14),
      Text(
        '2. Product Positioning and Third-Party Services\nOperit 2 does not provide large language model inference, shared API keys, chat request relay, or cloud hosting of chat records. You choose, configure, and enable third-party services at your own discretion, and you are responsible for assessing the security, legality, and suitability of service providers, models, endpoints, and extensions, and for safeguarding your credentials.',
        style: bodyStyle,
      ),
      const SizedBox(height: 14),
      Text(
        '3. Data Processing and Privacy\nChat records, character cards, memory, model configurations, and API keys are typically stored in the application\'s data on your device. When you actively export, back up, upload files, use third-party network features, or submit requests to external HTTP services, relevant data may be copied, transmitted, or disclosed as a result of your actions. Marketplace, announcements, update checks, GitHub login, and release features may access Operit 2, GitHub, or related third-party resources.',
        style: bodyStyle,
      ),
      const SizedBox(height: 14),
      Text(
        '4. External Deployment and Operational Responsibility\nExternal HTTP services, bots, auto-replies, and similar capabilities are enabled at your discretion. When you make them available to others or the public, you act as the actual deployer or operator and are responsible for access control, user authorization, content safety, data protection, minor protection, necessary notices, and other applicable obligations.',
        style: bodyStyle,
      ),
      const SizedBox(height: 14),
      Text(
        '5. Lawful Use and Content Responsibility\nYou shall comply with applicable laws, regulations, third-party service rules, and platform rules. You must not use this application, extensions, or configurations to conduct illegal activities, infringe on others\' rights, gain unauthorized access to systems or data, or disseminate illegal or harmful content. AI output may contain errors, omissions, or biases and does not constitute medical, legal, financial, or other professional advice.',
        style: bodyStyle,
      ),
      const SizedBox(height: 14),
      Text(
        '6. Software Provided As-Is\nTo the extent permitted by applicable law, this software is provided on an "as is" and "as available" basis. Contributors make no express or implied warranties regarding the continued availability, accuracy, security, merchantability, fitness for a particular purpose, or non-infringement of the software or third-party services.',
        style: bodyStyle,
      ),
      const SizedBox(height: 14),
      Text(
        '7. Agreement Updates and Contact\nWe may update this agreement for functional, legal, or security reasons and provide the current version within the application. Updates with substantive impact on user rights will take effect by incrementing the agreement version and requiring re-confirmation. You may raise questions or feedback through the project repository, in-app feedback channels, or public contact channels.',
        style: bodyStyle,
      ),
    ];
  }
}

class _AiSetupStoragePage extends StatelessWidget {
  const _AiSetupStoragePage({
    required this.runtimeRootController,
    required this.workspaceRootController,
    required this.loading,
    required this.saving,
    required this.onChooseRuntimeRoot,
    required this.onChooseWorkspaceRoot,
    required this.onPathChanged,
    required this.errorText,
  });

  final TextEditingController runtimeRootController;
  final TextEditingController workspaceRootController;
  final bool loading;
  final bool saving;
  final VoidCallback onChooseRuntimeRoot;
  final VoidCallback onChooseWorkspaceRoot;
  final ValueChanged<String> onPathChanged;
  final String? errorText;

  /// Builds the storage-location confirmation page.
  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final colorScheme = Theme.of(context).colorScheme;
    final textTheme = Theme.of(context).textTheme;
    return Align(
      alignment: Alignment.topCenter,
      child: SingleChildScrollView(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 8),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 560),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: <Widget>[
              _SetupSectionHeader(
                icon: Icons.folder_copy_rounded,
                eyebrow: l10n.onboardingStorage,
                title: l10n.onboardingConfirmStorage,
                description: l10n.onboardingConfirmStorageHelp,
              ),
              const SizedBox(height: 22),
              _StoragePathField(
                controller: runtimeRootController,
                label: l10n.onboardingRuntimeDirectory,
                icon: Icons.memory_rounded,
                enabled: !loading && !saving,
                onChanged: onPathChanged,
                onBrowse: onChooseRuntimeRoot,
              ),
              const SizedBox(height: 14),
              _StoragePathField(
                controller: workspaceRootController,
                label: l10n.onboardingWorkspaceDirectory,
                icon: Icons.workspaces_outline,
                enabled: !loading && !saving,
                onChanged: onPathChanged,
                onBrowse: onChooseWorkspaceRoot,
              ),
              if (loading) ...<Widget>[
                const SizedBox(height: 18),
                Row(
                  children: <Widget>[
                    const SizedBox.square(
                      dimension: 18,
                      child: CircularProgressIndicator(strokeWidth: 2),
                    ),
                    const SizedBox(width: 12),
                    Text(
                      l10n.onboardingReadingPaths,
                      style: textTheme.bodyMedium?.copyWith(
                        color: colorScheme.onSurfaceVariant,
                      ),
                    ),
                  ],
                ),
              ],
              if (!loading) ...<Widget>[
                const SizedBox(height: 18),
                Text(
                  l10n.onboardingStorageMountHelp,
                  style: textTheme.bodySmall?.copyWith(
                    color: colorScheme.onSurfaceVariant,
                    height: 1.4,
                  ),
                ),
              ],
              if (errorText != null) ...<Widget>[
                const SizedBox(height: 12),
                Semantics(
                  liveRegion: true,
                  child: Text(
                    errorText!,
                    style: textTheme.bodySmall?.copyWith(
                      color: colorScheme.error,
                    ),
                  ),
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }
}

class _StoragePathField extends StatelessWidget {
  const _StoragePathField({
    required this.controller,
    required this.label,
    required this.icon,
    required this.enabled,
    required this.onChanged,
    required this.onBrowse,
  });

  final TextEditingController controller;
  final String label;
  final IconData icon;
  final bool enabled;
  final ValueChanged<String> onChanged;
  final VoidCallback onBrowse;

  /// Builds one editable storage path field with a directory picker.
  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return TextField(
      controller: controller,
      enabled: enabled,
      onChanged: onChanged,
      decoration: InputDecoration(
        labelText: label,
        prefixIcon: Icon(icon),
        suffixIcon: IconButton(
          onPressed: enabled ? onBrowse : null,
          tooltip: l10n.onboardingChooseDirectory(label),
          icon: const Icon(Icons.folder_open_rounded),
        ),
        border: const OutlineInputBorder(),
      ),
      autocorrect: false,
      enableSuggestions: false,
      keyboardType: TextInputType.text,
      textInputAction: TextInputAction.done,
      style: TextStyle(
        fontFamily: operitCodeFontFamilyOf(context),
        fontFamilyFallback: operitCodeFontFamilyFallbackOf(context),
        fontSize: 13,
        letterSpacing: 0,
      ),
    );
  }
}

/// Displays snapshot staging and migration progress in the onboarding flow.
class OnboardingSnapshotImportPage extends StatelessWidget {
  const OnboardingSnapshotImportPage({
    super.key,
    required this.snapshot,
    required this.fileName,
    required this.reading,
    required this.importing,
    required this.progress,
    required this.onPickSnapshot,
    required this.errorText,
  });

  final core_proxy.Operit1SnapshotPreview? snapshot;
  final String? fileName;
  final bool reading;
  final bool importing;
  final core_proxy.Operit1SnapshotImportProgress? progress;
  final VoidCallback onPickSnapshot;
  final String? errorText;

  @override
  /// Builds the current-format snapshot preview and import error details.
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final colorScheme = Theme.of(context).colorScheme;
    final textTheme = Theme.of(context).textTheme;
    final preview = snapshot;
    final importProgress = reading || importing
        ? progress ??
              core_proxy.Operit1SnapshotImportProgress(
                stage: 'prepare',
                title: l10n.onboardingPrepareImport,
                detail: l10n.onboardingPrepareSnapshotHelp,
                progress: 0,
                active: true,
              )
        : null;
    return Align(
      alignment: Alignment.topCenter,
      child: SingleChildScrollView(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 8),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 560),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: <Widget>[
              _SetupSectionHeader(
                icon: Icons.move_to_inbox_rounded,
                eyebrow: l10n.onboardingImportSetup,
                title: l10n.settingsDataImportOperit1Snapshot,
                description: l10n.onboardingImportSnapshotHelp,
              ),
              const SizedBox(height: 22),
              Align(
                alignment: Alignment.centerLeft,
                child: FilledButton.tonalIcon(
                  onPressed: reading || importing ? null : onPickSnapshot,
                  icon: reading
                      ? const SizedBox.square(
                          dimension: 18,
                          child: CircularProgressIndicator(strokeWidth: 2),
                        )
                      : const Icon(Icons.folder_open_rounded, size: 18),
                  label: Text(
                    reading
                        ? l10n.onboardingReadingSnapshot
                        : l10n.onboardingPickSnapshotFile,
                  ),
                ),
              ),
              if (fileName != null) ...<Widget>[
                const SizedBox(height: 12),
                Text(
                  fileName!,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: textTheme.bodyMedium?.copyWith(
                    color: colorScheme.onSurfaceVariant,
                  ),
                ),
              ],
              if (importProgress != null) ...<Widget>[
                const SizedBox(height: 18),
                Semantics(
                  liveRegion: true,
                  child: _Operit1ImportProgressPanel(progress: importProgress),
                ),
              ],
              if (preview != null) ...<Widget>[
                const SizedBox(height: 18),
                Text(
                  l10n.onboardingMigrationContents,
                  style: textTheme.titleSmall?.copyWith(
                    color: colorScheme.onSurface,
                    fontWeight: OperitFontWeight.bold,
                    letterSpacing: 0,
                  ),
                ),
                const SizedBox(height: 10),
                Wrap(
                  spacing: 10,
                  runSpacing: 10,
                  children: <Widget>[
                    _SnapshotMetricChip(
                      label: l10n.onboardingModelSetup,
                      value: '${preview.modelConfig.configs.length}',
                    ),
                    _SnapshotMetricChip(
                      label: l10n.onboardingChats,
                      value: '${preview.chatCount}',
                    ),
                    _SnapshotMetricChip(
                      label: l10n.onboardingMessages,
                      value: '${preview.messageCount}',
                    ),
                    _SnapshotMetricChip(
                      label: l10n.onboardingPreferenceFiles,
                      value: '${preview.datastoreFiles.length}',
                    ),
                    _SnapshotMetricChip(
                      label: l10n.onboardingResourceFiles,
                      value: '${preview.importedFileCount}',
                    ),
                    _SnapshotMetricChip(
                      label: l10n.onboardingExternalResources,
                      value: '${preview.importedExternalFileCount}',
                    ),
                  ],
                ),
                if (preview.detectedDomains.isNotEmpty) ...<Widget>[
                  const SizedBox(height: 14),
                  Text(
                    preview.detectedDomains.join(' / '),
                    maxLines: 3,
                    overflow: TextOverflow.ellipsis,
                    style: textTheme.bodySmall?.copyWith(
                      color: colorScheme.onSurfaceVariant,
                      height: 1.36,
                    ),
                  ),
                ],
                if (preview.modelConfig.chatModelId != null) ...<Widget>[
                  const SizedBox(height: 12),
                  Text(
                    l10n.onboardingDefaultChatModel(
                      preview.modelConfig.chatModelId!,
                    ),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: textTheme.bodySmall?.copyWith(
                      color: colorScheme.onSurfaceVariant,
                    ),
                  ),
                ],
                const SizedBox(height: 14),
                Text(
                  importing
                      ? l10n.onboardingImportInProgress
                      : l10n.onboardingImportContinueHelp,
                  style: textTheme.bodyMedium?.copyWith(
                    color: colorScheme.onSurfaceVariant,
                    height: 1.36,
                  ),
                ),
              ],
              if (errorText != null) ...<Widget>[
                const SizedBox(height: 12),
                Semantics(
                  liveRegion: true,
                  child: DecoratedBox(
                    decoration: BoxDecoration(
                      color: colorScheme.errorContainer,
                      borderRadius: BorderRadius.circular(18),
                    ),
                    child: Padding(
                      padding: const EdgeInsets.all(14),
                      child: Text(
                        l10n.onboardingImportFailed(errorText!),
                        style: textTheme.bodyMedium?.copyWith(
                          color: colorScheme.onErrorContainer,
                        ),
                      ),
                    ),
                  ),
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }
}

class _Operit1ImportProgressPanel extends StatelessWidget {
  const _Operit1ImportProgressPanel({required this.progress});

  final core_proxy.Operit1SnapshotImportProgress progress;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final textTheme = Theme.of(context).textTheme;
    final value = progress.progress.clamp(0.0, 1.0).toDouble();
    final indeterminate = const <String>{
      'select',
      'prepare',
      'inspect',
    }.contains(progress.stage);

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        Row(
          children: <Widget>[
            Expanded(
              child: AnimatedSwitcher(
                duration: const Duration(milliseconds: 180),
                child: Text(
                  progress.title,
                  key: ValueKey<String>(progress.stage),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: textTheme.labelLarge?.copyWith(
                    color: colorScheme.onSurface,
                    fontWeight: OperitFontWeight.bold,
                    letterSpacing: 0,
                  ),
                ),
              ),
            ),
            if (!indeterminate) ...<Widget>[
              const SizedBox(width: 12),
              Text(
                '${(value * 100).round()}%',
                style: textTheme.labelMedium?.copyWith(
                  color: colorScheme.primary,
                  fontWeight: OperitFontWeight.bold,
                  letterSpacing: 0,
                ),
              ),
            ],
          ],
        ),
        const SizedBox(height: 8),
        ClipRRect(
          borderRadius: BorderRadius.circular(999),
          child: LinearProgressIndicator(
            value: indeterminate ? null : value,
            minHeight: 6,
            backgroundColor: colorScheme.surfaceContainerHighest.withValues(
              alpha: 0.72,
            ),
          ),
        ),
        const SizedBox(height: 8),
        AnimatedSwitcher(
          duration: const Duration(milliseconds: 180),
          child: Text(
            progress.detail,
            key: ValueKey<String>('${progress.stage}:${progress.detail}'),
            maxLines: 2,
            overflow: TextOverflow.ellipsis,
            style: textTheme.bodySmall?.copyWith(
              color: colorScheme.onSurfaceVariant,
              height: 1.35,
            ),
          ),
        ),
      ],
    );
  }
}

class _SnapshotMetricChip extends StatelessWidget {
  const _SnapshotMetricChip({required this.label, required this.value});

  final String label;
  final String value;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final textTheme = Theme.of(context).textTheme;
    return DecoratedBox(
      decoration: BoxDecoration(
        color: colorScheme.surfaceContainerHighest.withValues(alpha: 0.48),
        borderRadius: BorderRadius.circular(14),
      ),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 9),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            Text(
              value,
              style: textTheme.labelLarge?.copyWith(
                color: colorScheme.primary,
                fontWeight: OperitFontWeight.bold,
                letterSpacing: 0,
              ),
            ),
            const SizedBox(width: 6),
            Text(
              label,
              style: textTheme.labelMedium?.copyWith(
                color: colorScheme.onSurfaceVariant,
                letterSpacing: 0,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _SetupModeTile extends StatelessWidget {
  const _SetupModeTile({
    required this.icon,
    required this.title,
    required this.subtitle,
    required this.selected,
    required this.onTap,
  });

  final IconData icon;
  final String title;
  final String subtitle;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final textTheme = Theme.of(context).textTheme;
    return Material(
      color: selected
          ? colorScheme.primaryContainer.withValues(alpha: 0.46)
          : colorScheme.surfaceContainerHighest.withValues(alpha: 0.42),
      borderRadius: BorderRadius.circular(22),
      child: InkWell(
        borderRadius: BorderRadius.circular(22),
        onTap: onTap,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 14),
          child: Row(
            children: <Widget>[
              Icon(
                icon,
                size: 24,
                color: selected
                    ? colorScheme.primary
                    : colorScheme.onSurfaceVariant,
              ),
              const SizedBox(width: 14),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: <Widget>[
                    Text(
                      title,
                      style: textTheme.titleMedium?.copyWith(
                        color: colorScheme.onSurface,
                        fontWeight: OperitFontWeight.bold,
                        letterSpacing: 0,
                      ),
                    ),
                    const SizedBox(height: 3),
                    Text(
                      subtitle,
                      style: textTheme.bodySmall?.copyWith(
                        color: colorScheme.onSurfaceVariant,
                        height: 1.32,
                      ),
                    ),
                  ],
                ),
              ),
              const SizedBox(width: 12),
              Icon(
                selected
                    ? Icons.check_circle_rounded
                    : Icons.radio_button_unchecked_rounded,
                color: selected
                    ? colorScheme.primary
                    : colorScheme.onSurfaceVariant,
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _AiSetupModelPage extends StatelessWidget {
  const _AiSetupModelPage({
    required this.formKey,
    required this.catalogEntries,
    required this.selectedProviderTypeId,
    required this.providerConfirmed,
    required this.endpointController,
    required this.apiKeyController,
    required this.availableModels,
    required this.selectedModelId,
    required this.loadingModels,
    required this.onProviderChanged,
    required this.onProviderConfirmed,
    required this.onLoadModels,
    required this.onModelChanged,
    required this.errorText,
  });

  final GlobalKey<FormState> formKey;
  final List<core_proxy.ProviderCatalogEntry> catalogEntries;
  final String? selectedProviderTypeId;
  final bool providerConfirmed;
  final TextEditingController endpointController;
  final TextEditingController apiKeyController;
  final List<core_proxy.AvailableProviderModel> availableModels;
  final String? selectedModelId;
  final bool loadingModels;
  final ValueChanged<String?> onProviderChanged;
  final VoidCallback onProviderConfirmed;
  final VoidCallback onLoadModels;
  final ValueChanged<String?> onModelChanged;
  final String? errorText;

  /// Returns endpoint options for the selected provider type.
  List<core_proxy.ProviderEndpointOption> _endpointOptionsForSelection() {
    for (final entry in catalogEntries) {
      if (entry.providerTypeId == selectedProviderTypeId) {
        return entry.endpointOptions;
      }
    }
    return const <core_proxy.ProviderEndpointOption>[];
  }

  /// Opens endpoint options and applies the chosen endpoint text.
  Future<void> _showEndpointOptionsDialog(
    BuildContext context,
    List<core_proxy.ProviderEndpointOption> options,
  ) async {
    if (options.isEmpty) {
      return;
    }
    final selectedEndpoint = endpointController.text.trim();
    final l10n = AppLocalizations.of(context)!;
    await showDialog<void>(
      context: context,
      builder: (dialogContext) {
        return AlertDialog(
          title: Text(l10n.onboardingEndpoint),
          content: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 520),
            child: ListView.separated(
              shrinkWrap: true,
              itemCount: options.length,
              separatorBuilder: (context, index) => const Divider(height: 1),
              itemBuilder: (context, index) {
                final option = options[index];
                final selected = option.endpoint == selectedEndpoint;
                return ListTile(
                  selected: selected,
                  leading: selected
                      ? const Icon(Icons.check_rounded)
                      : const SizedBox(width: 24),
                  title: Text(option.endpoint),
                  subtitle: option.label == option.endpoint
                      ? null
                      : Text(option.label),
                  onTap: () {
                    endpointController.text = option.endpoint;
                    Navigator.of(dialogContext).pop();
                  },
                );
              },
            ),
          ),
          actions: <Widget>[
            TextButton(
              onPressed: () => Navigator.of(dialogContext).pop(),
              child: Text(l10n.cancel),
            ),
          ],
        );
      },
    );
  }

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final endpointOptions = _endpointOptionsForSelection();
    return Align(
      alignment: Alignment.topCenter,
      child: SingleChildScrollView(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 8),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 560),
          child: Form(
            key: formKey,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: <Widget>[
                _SetupSectionHeader(
                  icon: Icons.auto_awesome_rounded,
                  eyebrow: l10n.onboardingModelSetup,
                  title: l10n.onboardingCompleteModel,
                  description: l10n.onboardingCompleteModelHelp,
                ),
                const SizedBox(height: 22),
                OperitFormStyles.dropdownButtonFormField<String>(
                  context,
                  initialValue: selectedProviderTypeId,
                  isExpanded: true,
                  decoration: InputDecoration(
                    labelText: l10n.onboardingModelProvider,
                  ),
                  items: catalogEntries
                      .map(
                        (entry) => DropdownMenuItem<String>(
                          value: entry.providerTypeId,
                          child: Text(entry.displayName),
                        ),
                      )
                      .toList(growable: false),
                  onChanged: onProviderChanged,
                  validator: (value) {
                    if (value == null || value.isEmpty) {
                      return l10n.onboardingModelProviderRequired;
                    }
                    return null;
                  },
                ),
                const SizedBox(height: 14),
                AnimatedSwitcher(
                  duration: const Duration(milliseconds: 260),
                  switchInCurve: Curves.easeOutCubic,
                  switchOutCurve: Curves.easeInCubic,
                  child: providerConfirmed
                      ? const SizedBox.shrink(key: ValueKey<String>('ready'))
                      : Align(
                          key: const ValueKey<String>('confirm-provider'),
                          alignment: Alignment.centerLeft,
                          child: FilledButton.tonalIcon(
                            onPressed: selectedProviderTypeId == null
                                ? null
                                : onProviderConfirmed,
                            icon: const Icon(
                              Icons.arrow_forward_rounded,
                              size: 18,
                            ),
                            label: Text(l10n.onboardingContinueModel),
                          ),
                        ),
                ),
                AnimatedSize(
                  duration: const Duration(milliseconds: 320),
                  curve: Curves.easeOutCubic,
                  alignment: Alignment.topCenter,
                  child: providerConfirmed
                      ? Column(
                          key: const ValueKey<String>('model-credentials'),
                          crossAxisAlignment: CrossAxisAlignment.stretch,
                          children: <Widget>[
                            const SizedBox(height: 12),
                            TextFormField(
                              controller: endpointController,
                              decoration: InputDecoration(
                                labelText: l10n.onboardingEndpoint,
                                suffixIcon: endpointOptions.isEmpty
                                    ? null
                                    : IconButton(
                                        tooltip: l10n.onboardingEndpoint,
                                        icon: const Icon(
                                          Icons.arrow_drop_down_rounded,
                                        ),
                                        onPressed: () =>
                                            _showEndpointOptionsDialog(
                                              context,
                                              endpointOptions,
                                            ),
                                      ),
                              ),
                              keyboardType: TextInputType.url,
                              inputFormatters: <TextInputFormatter>[
                                FilteringTextInputFormatter.deny(RegExp(r'\s')),
                              ],
                              validator: (value) => _requiredField(value, l10n),
                            ),
                            const SizedBox(height: 12),
                            TextFormField(
                              controller: apiKeyController,
                              decoration: const InputDecoration(
                                labelText: 'API Key',
                              ),
                              validator: (value) => _requiredField(value, l10n),
                            ),
                            const SizedBox(height: 16),
                            Align(
                              alignment: Alignment.centerLeft,
                              child: FilledButton.tonalIcon(
                                onPressed: loadingModels ? null : onLoadModels,
                                icon: loadingModels
                                    ? const SizedBox.square(
                                        dimension: 18,
                                        child: CircularProgressIndicator(
                                          strokeWidth: 2,
                                        ),
                                      )
                                    : const Icon(Icons.sync_rounded, size: 18),
                                label: Text(
                                  loadingModels
                                      ? l10n.onboardingFetchingModels
                                      : l10n.onboardingFetchModels,
                                ),
                              ),
                            ),
                          ],
                        )
                      : const SizedBox.shrink(
                          key: ValueKey<String>('model-credentials-empty'),
                        ),
                ),
                if (availableModels.isNotEmpty) ...<Widget>[
                  const SizedBox(height: 16),
                  _OnboardingAvailableModelPicker(
                    availableModels: availableModels,
                    selectedModelId: selectedModelId,
                    onModelChanged: onModelChanged,
                  ),
                ],
                if (errorText != null) ...<Widget>[
                  const SizedBox(height: 12),
                  CommonNetworkErrorView(errorText: errorText!),
                ],
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class _OnboardingAvailableModelPicker extends StatefulWidget {
  const _OnboardingAvailableModelPicker({
    required this.availableModels,
    required this.selectedModelId,
    required this.onModelChanged,
  });

  final List<core_proxy.AvailableProviderModel> availableModels;
  final String? selectedModelId;
  final ValueChanged<String?> onModelChanged;

  /// Creates the state that owns the fetched-or-history toggle.
  @override
  State<_OnboardingAvailableModelPicker> createState() =>
      _OnboardingAvailableModelPickerState();
}

class _OnboardingAvailableModelPickerState
    extends State<_OnboardingAvailableModelPicker> {
  bool _includeHistory = false;

  /// Returns models in the current fetched-or-history scope.
  List<core_proxy.AvailableProviderModel> _visibleModels() {
    if (_includeHistory) {
      return widget.availableModels;
    }
    return widget.availableModels
        .where(
          (model) =>
              model.source != core_proxy.AvailableProviderModelSource.catalog,
        )
        .toList(growable: false);
  }

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final visibleModels = _visibleModels();
    final selectedIsVisible = visibleModels.any(
      (model) => model.modelId == widget.selectedModelId,
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        SegmentedButton<bool>(
          showSelectedIcon: false,
          segments: <ButtonSegment<bool>>[
            ButtonSegment<bool>(
              value: false,
              label: Text(l10n.settingsModelAvailableFetchedOnly),
            ),
            ButtonSegment<bool>(
              value: true,
              label: Text(l10n.settingsModelAvailableIncludeHistory),
            ),
          ],
          selected: <bool>{_includeHistory},
          onSelectionChanged: (selection) {
            setState(() {
              _includeHistory = selection.single;
            });
          },
        ),
        if (visibleModels.isEmpty) ...<Widget>[
          const SizedBox(height: 12),
          Text(l10n.settingsModelAvailableEmptyFetched),
        ] else ...<Widget>[
          const SizedBox(height: 12),
          KeyedSubtree(
            key: ValueKey<String>('onboarding-model-scope-$_includeHistory'),
            child: OperitFormStyles.dropdownButtonFormField<String>(
              context,
              initialValue: selectedIsVisible ? widget.selectedModelId : null,
              isExpanded: true,
              decoration: InputDecoration(
                labelText: l10n.onboardingDefaultModel,
              ),
              items: visibleModels
                  .map(
                    (model) => DropdownMenuItem<String>(
                      value: model.modelId,
                      child: Text(
                        _includeHistory &&
                                model.source ==
                                    core_proxy
                                        .AvailableProviderModelSource
                                        .catalog
                            ? '${modelDisplayName(model.modelId, listedName: model.listed?.name)} (${l10n.settingsModelAvailableSourceHistory})'
                            : modelDisplayName(
                                model.modelId,
                                listedName: model.listed?.name,
                              ),
                      ),
                    ),
                  )
                  .toList(growable: false),
              onChanged: widget.onModelChanged,
            ),
          ),
        ],
      ],
    );
  }
}

class _AiSetupPermissionPage extends StatelessWidget {
  const _AiSetupPermissionPage({
    required this.requirements,
    required this.requesting,
    required this.onRefresh,
    required this.onRequest,
    required this.errorText,
  });

  final List<_OnboardingRequirement> requirements;
  final bool requesting;
  final VoidCallback onRefresh;
  final ValueChanged<String> onRequest;
  final String? errorText;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final colorScheme = Theme.of(context).colorScheme;
    final textTheme = Theme.of(context).textTheme;
    return Align(
      alignment: Alignment.topCenter,
      child: SingleChildScrollView(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 8),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 560),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: <Widget>[
              _SetupSectionHeader(
                icon: Icons.admin_panel_settings_rounded,
                eyebrow: l10n.onboardingPermissions,
                title: l10n.onboardingGrantPermissions,
                description: l10n.onboardingGrantPermissionsHelp,
              ),
              const SizedBox(height: 22),
              if (requirements.isEmpty)
                Card(
                  elevation: 0,
                  color: colorScheme.surfaceContainerHighest,
                  child: ListTile(
                    leading: const Icon(Icons.check_circle_rounded),
                    title: Text(l10n.onboardingNoPermissions),
                    subtitle: Text(l10n.onboardingNoPermissionsHelp),
                  ),
                ),
              for (final requirement in requirements)
                _PermissionTile(
                  requirement: requirement,
                  requesting: requesting,
                  onTap: () => onRequest(requirement.id),
                ),
              TextButton.icon(
                onPressed: requesting ? null : onRefresh,
                icon: const Icon(Icons.refresh_rounded),
                label: Text(l10n.onboardingRefreshPermissions),
              ),
              if (errorText != null)
                Text(
                  errorText!,
                  style: textTheme.bodySmall?.copyWith(
                    color: colorScheme.error,
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

class _PermissionTile extends StatelessWidget {
  const _PermissionTile({
    required this.requirement,
    required this.requesting,
    required this.onTap,
  });

  final _OnboardingRequirement requirement;
  final bool requesting;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final colorScheme = Theme.of(context).colorScheme;
    final granted = requirement.status == 'Satisfied';
    final canRequest =
        requirement.status != 'Unavailable' &&
        (requirement.action == 'RuntimePermission' ||
            requirement.action == 'OpenSystemSettings' ||
            requirement.action == 'HostManaged');
    return Card(
      elevation: 0,
      color: granted
          ? colorScheme.primaryContainer
          : colorScheme.surfaceContainerHighest,
      margin: const EdgeInsets.only(bottom: 10),
      child: ListTile(
        leading: Icon(
          granted ? Icons.check_circle_rounded : Icons.radio_button_unchecked,
          color: granted ? colorScheme.primary : colorScheme.onSurfaceVariant,
        ),
        title: Row(
          children: <Widget>[
            Expanded(child: Text(requirement.title)),
            if (!requirement.isRequired) ...<Widget>[
              const SizedBox(width: 8),
              Text(
                l10n.onboardingOptional,
                style: Theme.of(context).textTheme.labelMedium?.copyWith(
                  color: colorScheme.onSurfaceVariant,
                ),
              ),
            ],
          ],
        ),
        subtitle: Text(requirement.description),
        trailing: TextButton(
          onPressed:
              requesting ||
                  !canRequest ||
                  (granted && requirement.action != 'OpenSystemSettings')
              ? null
              : onTap,
          child: Text(_requirementButtonLabel(requirement, l10n)),
        ),
      ),
    );
  }
}

String? _requiredField(String? value, AppLocalizations l10n) {
  if (value == null || value.trim().isEmpty) {
    return l10n.onboardingRequired;
  }
  return null;
}

enum _AiSetupStartMode { quickStart, operit1Import, deviceSpace, chatRestore }

class _OnboardingRequirement {
  const _OnboardingRequirement({
    required this.id,
    required this.title,
    required this.description,
    required this.isRequired,
    required this.status,
    required this.action,
  });

  /// Creates an onboarding requirement from the generated runtime host descriptor.
  factory _OnboardingRequirement.fromHostRequirement(
    core_proxy.HostOnboardingRequirement requirement,
  ) {
    return _OnboardingRequirement(
      id: requirement.id,
      title: requirement.title,
      description: requirement.description,
      isRequired: requirement.isRequired,
      status: requirement.status.value,
      action: requirement.action.value,
    );
  }

  final String id;
  final String title;
  final String description;
  final bool isRequired;
  final String status;
  final String action;

  _OnboardingRequirement withStatus(String status) {
    return _OnboardingRequirement(
      id: id,
      title: title,
      description: description,
      isRequired: isRequired,
      status: status,
      action: action,
    );
  }
}

class _OnboardingPermissionBridge {
  static const MethodChannel _channel = MethodChannel('operit/runtime');

  static Future<List<_OnboardingRequirement>> requirements(
    GeneratedCoreProxyClients clients,
  ) async {
    final host = await clients.servicesRuntimeHostInfoService
        .runtimeHostDescriptor();
    if (host.onboardingRequirements.isEmpty) {
      return const <_OnboardingRequirement>[];
    }
    final statusById = await _requirementStatus(host.id);
    return host.onboardingRequirements
        .map((item) {
          final requirement = _OnboardingRequirement.fromHostRequirement(item);
          final status = statusById[requirement.id] as String;
          return requirement.withStatus(status);
        })
        .toList(growable: false);
  }

  static Future<Map<String, String>> _requirementStatus(String hostId) async {
    final result = await _channel.invokeMapMethod<Object?, Object?>(
      'hostOnboardingPermissionSnapshot',
      <String, Object?>{'hostId': hostId},
    );
    if (result == null) {
      throw StateError('host onboarding permission snapshot is empty');
    }
    return result.map((key, value) {
      final item = Map<Object?, Object?>.from(value as Map);
      return MapEntry(key as String, item['status'] as String);
    });
  }

  static Future<void> request(
    GeneratedCoreProxyClients clients,
    String requirementId,
  ) async {
    final host = await clients.servicesRuntimeHostInfoService
        .runtimeHostDescriptor();
    return _channel.invokeMethod<void>(
      'hostOnboardingRequestPermission',
      <String, Object?>{'hostId': host.id, 'requirementId': requirementId},
    );
  }
}

/// Shows authorization status without disabling access to permission settings.
String _requirementButtonLabel(
  _OnboardingRequirement requirement,
  AppLocalizations l10n,
) {
  if (requirement.status == 'Satisfied') {
    return l10n.onboardingPermissionGranted;
  }
  if (requirement.action == 'OpenSystemSettings') {
    return l10n.settingsToolsOpenSettings;
  }
  if (requirement.action == 'HostManaged') {
    return l10n.onboardingGrantPermission;
  }
  if (requirement.action == 'None') {
    return l10n.onboardingNoAction;
  }
  return l10n.onboardingGrantPermission;
}
