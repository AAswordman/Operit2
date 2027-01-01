import common from '@ohos.app.ability.common';
import commonEventManager from '@ohos.commonEventManager';
import Want from '@ohos.app.ability.Want';
import wantAgent from '@ohos.app.ability.wantAgent';
import abilityAccessCtrl, { Permissions } from '@ohos.abilityAccessCtrl';
import wantConstant from '@ohos.ability.wantConstant';
import bundle from '@ohos.bundle';
import settings from '@ohos.settings';
import bluetoothManager from '@ohos.bluetoothManager';
import bluetoothAccess from '@ohos.bluetooth.access';
import batteryInfo from '@ohos.batteryInfo';
import deviceInfo from '@ohos.deviceInfo';
import hidebug from '@ohos.hidebug';
import statvfs from '@ohos.file.statvfs';
import display from '@ohos.display';
import fs from '@ohos.file.fs';
import fileUri from '@ohos.file.fileuri';
import geoLocationManager from '@ohos.geoLocationManager';
import i18n from '@ohos.i18n';
import image from '@ohos.multimedia.image';
import audio from '@ohos.multimedia.audio';
import media from '@ohos.multimedia.media';
import notificationManager from '@ohos.notificationManager';
import pasteboard from '@ohos.pasteboard';
import connection from '@ohos.net.connection';
import uniformTypeDescriptor from '@ohos.data.uniformTypeDescriptor';
import systemShare from '@hms.collaboration.systemShare';
import { BusinessError } from '@kit.BasicServicesKit';
import promptAction from '@ohos.promptAction';
import util from '@ohos.util';
import window from '@ohos.window';
import MethodCall from '@ohos/flutter_ohos/src/main/ets/plugin/common/MethodCall';
import MethodChannel, {
  MethodResult
} from '@ohos/flutter_ohos/src/main/ets/plugin/common/MethodChannel';
import runtimeNative from 'liboperit_runtime_ohos.so';
import resourceManager from '@ohos.resourceManager';
import { requestClipboardPaste } from './OperitClipboardPasteDialog';
import { hostInteractionMode } from './OperitHostInteraction';

const CHANNEL = 'operit/runtime';
const OHOS_VROOT_RAWFILE_DIRECTORY = 'ohos-linux';
const OHOS_VROOT_ROOTFS_ARCHIVE = 'rootfs.tar.gz';
const OHOS_VROOT_ROOTFS_SHA256 = 'rootfs.tar.gz.sha256';
const CLIPBOARD_IMAGE_MIME_TYPES: Array<string> = [
  'image/png', 'image/jpeg', 'image/jpg', 'image/webp', 'image/gif', 'image/bmp',
  'image/heic', 'image/heif', 'image/tiff', 'image/svg+xml', 'image/x-icon'
];

interface RescueLaunchMode {
  rescue: boolean;
}

interface RescueLaunchResponse {
  ok: boolean;
  value: RescueLaunchMode;
}

interface FileOperationResponse {
  success: boolean;
  error: string | null;
}

interface AudioPlayResponse {
  path: string;
  started: boolean;
  details: string;
}

interface MusicPlaybackResponse {
  state: string;
  source: string | null;
  sourceType: string | null;
  title: string | null;
  artist: string | null;
  durationMs: number | null;
  positionMs: number;
  bufferedPositionMs: number;
  volume: number;
  loopPlayback: boolean;
  message: string;
}

interface TtsPlaybackResponse {
  path: string;
  active: boolean;
  paused: boolean;
  details: string;
}

interface SystemOperationResponse {
  resultJson: string;
}

interface SystemCaptureScreenshotResponse {
  path: string;
}

interface ClipboardImagePayload {
  mimeType: string;
  bytes: ArrayBuffer;
}

interface JsonPayload {
  message?: string;
  title?: string;
  namespace?: string;
  setting?: string;
  value?: string;
  path?: string;
  packageName?: string | null;
  includeSystemApps?: boolean;
  limit?: number;
  includeOngoing?: boolean;
  sinceHours?: number;
  timeout?: number;
  highAccuracy?: boolean;
  includeAddress?: boolean;
  durationMs?: number;
  includeBle?: boolean;
  address?: string | null;
  uuid?: string;
  name?: string | null;
  listenerSessionId?: string;
  sessionId?: string;
  maxBytes?: number;
  serviceUuid?: string;
  characteristicUuid?: string;
  enable?: boolean;
  text?: string | null;
  dataBase64?: string;
  writeServiceUuid?: string;
  writeCharacteristicUuid?: string;
  readServiceUuid?: string;
  readCharacteristicUuid?: string;
  success?: boolean;
  operationType?: string;
  installState?: string;
  details?: string;
  includesSystemApps?: boolean;
  packages?: Array<string>;
  notifications?: Array<JsonPayload | BleNotificationEntry>;
  timestamp?: number;
  startTime?: number;
  endTime?: number;
  requestedPackageName?: string | null;
  totalEntries?: number;
  entries?: Array<JsonPayload>;
  appName?: string;
  totalForegroundTimeMs?: number;
  lastTimeUsed?: number;
  isSystemApp?: boolean;
  latitude?: number;
  longitude?: number;
  accuracy?: number;
  provider?: string;
  rawData?: string;
  city?: string;
  province?: string;
  country?: string;
  deviceId?: string;
  model?: string;
  manufacturer?: string;
  androidVersion?: string;
  sdkVersion?: number;
  screenResolution?: string;
  screenDensity?: number;
  totalMemory?: string;
  availableMemory?: string;
  totalStorage?: string;
  availableStorage?: string;
  batteryLevel?: number;
  batteryCharging?: boolean;
  cpuInfo?: string;
  networkType?: string;
  additionalInfo?: DeviceAdditionalInfo;
  supported?: boolean;
  enabled?: boolean;
  state?: string;
  devices?: Array<JsonPayload>;
  type?: string;
  chatId?: string;
  activation?: JsonPayload;
  bondState?: string;
  source?: string | null;
  rssi?: number | null;
  includesBle?: boolean;
  mode?: string;
  bytesWritten?: number;
  bytesRead?: number;
  services?: Array<BleServicePayload>;
  characteristics?: Array<BleCharacteristicPayload>;
  properties?: Array<string>;
}

interface JsonStringPayload {
  runtimeRoot?: string;
  workspaceRoot?: string;
  languageCode?: string;
  resultJson?: string;
}

interface OnboardingSnapshot {
  'ohos.location': OnboardingRequirementStatus;
  'ohos.bluetooth': OnboardingRequirementStatus;
}

interface StoragePaths {
  runtimeRoot: string;
  workspaceRoot: string;
}

interface RuntimeBootstrapIdentity {
  id: string;
  name: string;
  createdAt: number;
}

interface RuntimeBootstrapConfig {
  confirmed: boolean;
  runtimeRoot: string;
  workspaceRoot: string;
  identities: Array<RuntimeBootstrapIdentity>;
  activeIdentityId: string;
  updatedAt: number;
  chatBackupDirectory?: string | null;
  startupThemeMode?: string | null;
}

interface RuntimeBootstrapResponse {
  ok: boolean;
  value?: string | null;
}

interface OnboardingRequirementStatus {
  id: string;
  status: string;
}

interface ClassicBluetoothSession {
  address: string;
  mode: string;
  clientSocket: number | null;
  serverSocket: number | null;
  readQueue: Array<ArrayBuffer>;
  readCallback: ((data: ArrayBuffer) => void) | null;
}

interface BleNotificationEntry {
  characteristicUuid: string;
  bytesRead: number;
  text: string | null;
  dataBase64: string;
  timestamp: number;
}

interface BleBluetoothSession {
  address: string;
  client: bluetoothManager.GattClientDevice;
  notifications: Array<BleNotificationEntry>;
  notifyCallback: ((characteristic: bluetoothManager.BLECharacteristic) => void) | null;
}

interface OhosApplicationInfo {
  name: string;
  systemApp: boolean;
}

interface DeviceAdditionalInfo {
  deviceType: string;
  brand: string;
  marketName: string;
  displayVersion: string;
  buildType: string;
  displayName: string;
}

interface BleServicePayload {
  uuid: string;
  characteristics: Array<BleCharacteristicPayload>;
}

interface BleCharacteristicPayload {
  uuid: string;
  properties: Array<string>;
}

interface RuntimeNativeModule {
  /** Executes the independent offline storage-maintenance ABI. */
  dataRescue(defaultRuntimeRoot: string, request: string): Promise<string>;
  /** Rasterizes PDF pages on a native worker with a retained runtime handle. */
  renderPdf(handle: bigint, request: string): Promise<string>;
  /** Creates Core on a worker using owner-supplied startup identity. */
  create(runtimeRoot: string, workspaceRoot: string, systemLanguageCode: string, deviceModel: string,
    bundleName: string, filesDir: string, resources: resourceManager.ResourceManager): Promise<bigint>;
  /** Reads the client bootstrap record before the native Runtime is created. */
  runtimeBootstrapRead(defaultRuntimeRoot: string): string;
  /** Writes the client bootstrap record before the native Runtime is created. */
  runtimeBootstrapWrite(defaultRuntimeRoot: string, content: string): string;
  /** Creates a retained direct Dart connection to the host runtime. */
  connectCoreFfi(handle: bigint): string;
  /** Replaces the embedded Core on a native worker while retaining the current handle. */
  switchRuntimeIdentity(handle: bigint, runtimeRoot: string, workspaceRoot: string): Promise<string>;
  destroy(handle: bigint): void;
  emitRuntimeEvent(handle: bigint, eventJson: string): string;
}

interface RuntimeEventDeliveryResponse {
  ok: boolean;
  error?: string;
}

const nativeBridge = runtimeNative as RuntimeNativeModule;

export class OperitRuntimeChannel {
  private static activeRuntimeChannel: OperitRuntimeChannel | null = null;
  private static nativeRuntimeRoots: StoragePaths | null = null;
  private static creatingNativeRoots: Array<StoragePaths> = [];
  private static pendingNotificationActivations: Array<JsonPayload> = [];
  private static notificationActivationReceiverReady: boolean = false;
  private channel: MethodChannel;
  private clipboardRead: Promise<Array<ClipboardImagePayload>> | null = null;
  private cancelClipboardPaste: (() => void) | null = null;
  private context: common.UIAbilityContext;
  private runtimeHandle: bigint = BigInt(0);
  private runtimeCreation: Promise<bigint> | null = null;
  private runtimeSwitch: Promise<void> = Promise.resolve();
  private persistedRuntimeRoots: StoragePaths | null = null;
  private desktopRegistry: string | null = null;
  private readonly desktopWindows: boolean = hostInteractionMode() === 'desktop';
  private waitingRuntime: Promise<bigint> | null = null;
  private resolveRootsWaiter: (() => void) | null = null;
  private rejectRootsWaiter: ((error: Error) => void) | null = null;
  private destroyed: boolean = false;
  private runtimeRoot: string = '';
  private workspaceRoot: string = '';
  private windowStage: window.WindowStage | null = null;
  private folderGrantsReady: Promise<void>;
  private musicPlayer: media.AVPlayer | null = null;
  private musicState: string = 'stopped';
  private musicSource: string | null = null;
  private musicSourceType: string | null = null;
  private musicTitle: string | null = null;
  private musicArtist: string | null = null;
  private musicVolume: number = 1.0;
  private musicLoopPlayback: boolean = false;
  private ttsPlayer: media.AVPlayer | null = null;
  private ttsState: string = 'stopped';
  private ttsPath: string = '';
  private audioSources: Map<media.AVPlayer, fs.File | null> = new Map();
  private bluetoothSessionSeq: number = 1;
  private classicBluetoothSessions: Map<string, ClassicBluetoothSession> = new Map();
  private bleBluetoothSessions: Map<string, BleBluetoothSession> = new Map();
  private hostEventMonitoringInstalled: boolean = false;
  private bluetoothMonitoringInstalled: boolean = false;
  private bluetoothEventReleases: Array<() => void> = [];
  private hostEventGeneration: number = 0;
  private hostNetworkRevision: number = 0;
  private hostEventReleases: Array<() => void> = [];
  private readonly audioRoutingManager: audio.AudioRoutingManager = audio.getAudioManager().getRoutingManager();
  private readonly bluetoothStateCallback = (state: bluetoothAccess.BluetoothState): void => {
    this.emitHostEvent('bluetooth.adapter.powered_changed', {
      'powered': state === bluetoothAccess.BluetoothState.STATE_ON ||
        state === bluetoothAccess.BluetoothState.STATE_BLE_ON,
      'connected': null
    });
  };
  private readonly bluetoothDeviceFindCallback = (deviceIds: Array<string>): void => {
    if (!this.bluetoothMonitoringInstalled) return;
    deviceIds.forEach((deviceId: string): void => {
      this.emitHostEvent('bluetooth.device.found', {
        'deviceAddress': deviceId,
        'deviceName': bluetoothManager.getRemoteDeviceName(deviceId),
        'connected': null,
        'bonded': null,
        'rssi': null
      });
    });
  };
  private readonly bluetoothBondStateCallback = (state: bluetoothManager.BondStateParam): void => {
    if (!this.bluetoothMonitoringInstalled) return;
    this.emitHostEvent('bluetooth.device.bond_state_changed', {
      'deviceAddress': state.deviceId,
      'deviceName': bluetoothManager.getRemoteDeviceName(state.deviceId),
      'connected': null,
      'bonded': state.state === bluetoothManager.BondState.BOND_STATE_BONDED,
      'rssi': null
    });
  };
  private readonly audioDeviceChangeCallback = (action: audio.DeviceChangeAction): void => {
    action.deviceDescriptors.forEach((device: audio.AudioDeviceDescriptor): void => {
      if (!this.isOhosHeadsetDevice(device.deviceType)) {
        return;
      }
      this.emitHostEvent('system.headset.plug', {
        'connected': action.type === audio.DeviceChangeType.CONNECT,
        'deviceName': device.name,
        'hasMicrophone': this.ohosHeadsetHasMicrophone(device.deviceType)
      });
    });
  };

  /// Creates the OpenHarmony runtime channel.
  constructor(channel: MethodChannel, context: common.UIAbilityContext, windowStage: window.WindowStage | null,
    folderGrantsReady: Promise<void>) {
    this.channel = channel;
    this.context = context;
    this.windowStage = windowStage;
    this.folderGrantsReady = folderGrantsReady;
  }

  /// Registers the OpenHarmony runtime MethodChannel handler.
  static register(
    channel: MethodChannel,
    context: common.UIAbilityContext,
    windowStage: window.WindowStage | null,
    folderGrantsReady: Promise<void>
  ): OperitRuntimeChannel {
    const runtimeChannel = new OperitRuntimeChannel(channel, context, windowStage, folderGrantsReady);
    OperitRuntimeChannel.activeRuntimeChannel = runtimeChannel;
    channel.setMethodCallHandler({
      onMethodCall: (call: MethodCall, result: MethodResult): void => {
        runtimeChannel.onMethodCall(call, result);
      }
    });
    return runtimeChannel;
  }

  /// Records one notification activation received by EntryAbility.
  static receiveNotificationActivation(activation: JsonPayload): void {
    OperitRuntimeChannel.pendingNotificationActivations.push(activation);
    OperitRuntimeChannel.activeRuntimeChannel?.dispatchPendingNotificationActivations();
  }

  /// Updates the active WindowStage used by window-bound owner operations.
  setWindowStage(windowStage: window.WindowStage | null): void {
    if (this.windowStage !== windowStage) this.cancelClipboardPaste?.();
    this.windowStage = windowStage;
  }

  /// Handles one Dart runtime MethodChannel call.
  onMethodCall(call: MethodCall, result: MethodResult): void {
    try {
      switch (call.method) {
        case 'hostInteractionMode':
          result.success(hostInteractionMode());
          return;
        case 'notificationActivationInitial':
          result.success(OperitRuntimeChannel.takePendingNotificationActivation());
          return;
        case 'notificationActivationReady':
          OperitRuntimeChannel.notificationActivationReceiverReady = true;
          this.dispatchPendingNotificationActivations();
          result.success(null);
          return;
        case 'localRuntimeStorageDefaults':
          result.success(this.defaultStoragePaths());
          return;
        case 'dataRescue': {
          const encoded = this.requiredStringArg(call, 'dataRescue');
          const command = JSON.parse(encoded) as Record<string, string>;
          if (command['operation'] === 'launchMode') {
            const launch: RescueLaunchResponse = {
              ok: true, value: { rescue: AppStorage.get<boolean>('operitDataRescueRequested') === true }
            };
            result.success(JSON.stringify(launch));
          } else {
            nativeBridge.dataRescue(this.defaultStoragePaths().runtimeRoot, encoded)
              .then((response: string): void => { result.success(response); })
              .catch((error: Object): void => { result.error('DATA_RESCUE_ERROR', `${error}`, null); });
          }
          return;
        }
        case 'runtimeBootstrapRead': {
          const response = nativeBridge.runtimeBootstrapRead(this.defaultStoragePaths().runtimeRoot);
          this.recordPersistedRuntimeRoots(response);
          result.success(response);
          return;
        }
        case 'runtimeBootstrapWrite': {
          const content = this.requiredStringArg(call, 'runtimeBootstrapWrite');
          const response = nativeBridge.runtimeBootstrapWrite(this.defaultStoragePaths().runtimeRoot, content);
          this.recordPersistedRuntimeRoots(response, content);
          result.success(response);
          return;
        }
        case 'localRuntimeStoragePaths':
          result.success(this.storagePaths(call));
          return;
        case 'setLocalRuntimeStorage':
          this.setStorageRoots(call);
          result.success(null);
          return;
        case 'startLocalCoreService':
          this.ensureRuntimeHandle()
            .then((): void => {
              this.requireOpenRuntime();
              result.success(null);
            })
            .catch((error: Object): void => { result.error('RUNTIME_BRIDGE_ERROR', `${error}`, null); });
          return;
        case 'switchRuntimeIdentity':
          this.switchRuntimeIdentity(this.storagePaths(call))
            .then((response: string): void => { result.success(response); })
            .catch((error: Object): void => { result.error('RUNTIME_BRIDGE_ERROR', `${error}`, null); });
          return;
        case 'restartApplication':
          this.restartApplication()
            .then((): void => {
              result.success(null);
            })
            .catch((error: Object): void => {
              result.error('APPLICATION_RESTART_ERROR', `${error}`, null);
            });
          return;
        case 'connectCoreFfi':
          this.ensureRuntimeHandle()
            .then((handle: bigint): void => {
              this.requireOpenRuntime();
              result.success(nativeBridge.connectCoreFfi(handle));
            })
            .catch((error: Object): void => { result.error('RUNTIME_BRIDGE_ERROR', `${error}`, null); });
          return;
        case 'ownerSystemLanguageCode':
          result.success(this.ownerSystemLanguageCode());
          return;
        case 'readClipboardImages':
          this.readClipboardImages()
            .then((response: Array<ClipboardImagePayload>) => {
              result.success(response);
            })
            .catch((error: Object) => {
              result.error('CLIPBOARD_IMAGE_READ_ERROR', `${error}`, null);
            });
          return;
        case 'ownerSystemCaptureScreenshot':
          this.ownerSystemCaptureScreenshot()
            .then((response: SystemCaptureScreenshotResponse) => {
              result.success(response);
            })
            .catch((error: Object) => {
              result.error('OWNER_SYSTEM_CAPTURE_SCREENSHOT_ERROR', `${error}`, null);
            });
          return;
        case 'ownerSystemOperation':
          this.ownerSystemOperation(call)
            .then((response: SystemOperationResponse) => {
              result.success(response);
            })
            .catch((error: Object) => {
              result.error('OWNER_SYSTEM_OPERATION_ERROR', `${error}`, null);
            });
          return;
        case 'ownerAudioPlay':
          this.ownerAudioPlay(call)
            .then((response: AudioPlayResponse) => {
              result.success(response);
            })
            .catch((error: Object) => {
              result.error('OWNER_AUDIO_PLAY_ERROR', `${error}`, null);
            });
          return;
        case 'ownerMusicPlayback':
          this.ownerMusicPlayback(call)
            .then((response: MusicPlaybackResponse) => {
              result.success(response);
            })
            .catch((error: Object) => {
              result.error('OWNER_MUSIC_PLAYBACK_ERROR', `${error}`, null);
            });
          return;
        case 'ownerBluetooth':
          this.ownerBluetooth(call)
            .then((response: JsonStringPayload) => {
              result.success(response);
            })
            .catch((error: Object) => {
              result.error('OWNER_BLUETOOTH_ERROR', `${error}`, null);
            });
          return;
        case 'ownerTtsPlayback':
          this.ownerTtsPlayback(call)
            .then((response: TtsPlaybackResponse) => {
              result.success(response);
            })
            .catch((error: Object) => {
              result.error('OWNER_TTS_PLAYBACK_ERROR', `${error}`, null);
            });
          return;
        case 'ownerFileOpen':
          this.ownerFileOpen(call)
            .then((response: FileOperationResponse) => {
              result.success(response);
            })
            .catch((error: Object) => {
              result.success(this.fileOperationError(error));
            });
          return;
        case 'ownerFileShare':
          this.ownerFileShare(call)
            .then((response: FileOperationResponse) => {
              result.success(response);
            })
            .catch((error: Object) => {
              result.success(this.fileOperationError(error));
            });
          return;
        case 'hostOnboardingPermissionSnapshot':
          result.success(this.hostOnboardingPermissionSnapshot(call));
          return;
        case 'hostOnboardingRequestPermission':
          this.hostOnboardingRequestPermission(call)
            .then(() => {
              result.success(null);
            })
            .catch((error: Object) => {
              result.error('OHOS_ONBOARDING_PERMISSION_ERROR', `${error}`, null);
            });
          return;
        default:
          result.notImplemented();
          return;
      }
    } catch (error) {
      console.error(`[OperitRuntime] method=${call.method} failed: ${error}`);
      result.error('RUNTIME_BRIDGE_ERROR', `${error}`, null);
    }
  }

  /// Returns and consumes the oldest activation received before Dart startup.
  private static takePendingNotificationActivation(): JsonPayload | null {
    if (OperitRuntimeChannel.pendingNotificationActivations.length === 0) {
      return null;
    }
    return OperitRuntimeChannel.pendingNotificationActivations.shift() ?? null;
  }

  /// Emits queued activations after the Dart Runtime-channel receiver is installed.
  private dispatchPendingNotificationActivations(): void {
    if (!OperitRuntimeChannel.notificationActivationReceiverReady) {
      return;
    }
    let activation = OperitRuntimeChannel.takePendingNotificationActivation();
    while (activation !== null) {
      this.channel.invokeMethod('notificationActivation', activation);
      activation = OperitRuntimeChannel.takePendingNotificationActivation();
    }
  }

  /// Releases the native runtime bridge handle.
  destroy(): void {
    if (this.destroyed) return;
    this.destroyed = true;
    this.rejectRootsWaiter?.(new Error('Runtime channel has been destroyed'));
    this.resolveRootsWaiter = null;
    this.rejectRootsWaiter = null;
    this.cancelClipboardPaste?.();
    this.releaseHostEventMonitoring();
    for (const player of this.audioSources.keys()) {
      this.releaseAudioPlayer(player).catch((error: Error): void => { console.error(error.message); });
    }
    if (this.runtimeHandle !== BigInt(0)) {
      nativeBridge.destroy(this.runtimeHandle);
      this.runtimeHandle = BigInt(0);
    }
  }

  /// Restarts the process with the current UI ability while preserving failure handling.
  private async restartApplication(): Promise<void> {
    this.context.getApplicationContext().restartApp({
      bundleName: this.context.abilityInfo.bundleName,
      abilityName: this.context.abilityInfo.name
    });
  }

  /// Returns default OpenHarmony runtime and workspace storage paths.
  private defaultStoragePaths(): StoragePaths {
    return {
      runtimeRoot: `${this.context.filesDir}/runtime`,
      workspaceRoot: `${this.context.filesDir}/workspaces`
    };
  }

  /// Returns normalized requested OpenHarmony runtime storage paths.
  private storagePaths(call: MethodCall): StoragePaths {
    return {
      runtimeRoot: this.requiredRoot(call.argument('runtimeRoot') as string | null, 'runtimeRoot'),
      workspaceRoot: this.requiredRoot(call.argument('workspaceRoot') as string | null, 'workspaceRoot')
    };
  }

  /// Stores OpenHarmony runtime storage roots.
  private setStorageRoots(call: MethodCall): void {
    this.requireOpenRuntime();
    const roots = this.storagePaths(call);
    if (this.runtimeCreation !== null &&
      (this.runtimeRoot !== roots.runtimeRoot || this.workspaceRoot !== roots.workspaceRoot)) {
      throw new Error('Runtime and workspace roots cannot change after runtime creation starts; restart the application to select different roots');
    }
    this.assertNativeStorageRoots(roots);
    if (this.desktopRegistry) {
      this.persistedRuntimeRoots = this.persistedRoots(this.desktopRegistry, roots);
    }
    this.runtimeRoot = roots.runtimeRoot;
    this.workspaceRoot = roots.workspaceRoot;
    this.releaseWaitingRuntime();
  }

  /// Remembers only a successfully persisted, valid identity-specific configuration.
  private recordPersistedRuntimeRoots(response: string, content?: string): void {
    try {
      const result = JSON.parse(response) as RuntimeBootstrapResponse;
      if (result.ok !== true) return;
      const value = content === undefined ? result.value : content;
      const registry = value === undefined ? null : value;
      if (this.desktopWindows) this.desktopRegistry = registry;
      this.persistedRuntimeRoots = registry === null ? null : this.persistedRoots(registry,
        this.desktopWindows && this.runtimeRoot.length > 0 ?
          { runtimeRoot: this.runtimeRoot, workspaceRoot: this.workspaceRoot } : undefined);
    } catch (_) {
      this.desktopRegistry = null;
      this.persistedRuntimeRoots = null;
    }
    this.releaseWaitingRuntime();
  }

  /// Resolves the same identity paths that the Flutter bootstrap passes to the Host.
  private persistedRoots(content: string, selected?: StoragePaths): StoragePaths | null {
    const config = JSON.parse(content) as RuntimeBootstrapConfig;
    if (config.confirmed !== true || typeof config.runtimeRoot !== 'string' ||
      typeof config.workspaceRoot !== 'string' || typeof config.activeIdentityId !== 'string' ||
      !Array.isArray(config.identities) || !Number.isInteger(config.updatedAt)) return null;
    if (config.chatBackupDirectory !== undefined && config.chatBackupDirectory !== null &&
      typeof config.chatBackupDirectory !== 'string') return null;
    if (config.startupThemeMode !== undefined && config.startupThemeMode !== null &&
      config.startupThemeMode !== 'system' && config.startupThemeMode !== 'light' &&
      config.startupThemeMode !== 'dark') return null;
    const runtimeRoot = config.runtimeRoot;
    const workspaceRoot = config.workspaceRoot;
    const identity = config.activeIdentityId;
    if (runtimeRoot.trim().length === 0 || workspaceRoot.trim().length === 0 ||
      !/^identity-[a-z0-9-]+$/.test(identity)) return null;
    const ids = new Set<string>();
    for (const item of config.identities) {
      if (item === null || typeof item.id !== 'string' || !/^identity-[a-z0-9-]+$/.test(item.id) ||
        typeof item.name !== 'string' || item.name.trim().length > 80 ||
        !Number.isInteger(item.createdAt) || item.createdAt <= 0 || ids.has(item.id)) return null;
      ids.add(item.id);
    }
    if (!ids.has(identity)) return null;
    // A desktop instance may select any registered identity under both stored roots.
    const selectedId = selected === undefined ? identity : selected.runtimeRoot.slice(selected.runtimeRoot.lastIndexOf('/') + 1);
    if (!ids.has(selectedId)) return null;
    const suffix = `identities/${selectedId}`;
    const resolvedRuntime = `${runtimeRoot}${runtimeRoot.endsWith('/') ? '' : '/'}${suffix}`.trim();
    const resolvedWorkspace = `${workspaceRoot}${workspaceRoot.endsWith('/') ? '' : '/'}${suffix}`.trim();
    if (!resolvedRuntime.startsWith('/') || !resolvedWorkspace.startsWith('/')) return null;
    return { runtimeRoot: resolvedRuntime, workspaceRoot: resolvedWorkspace };
  }

  /// Checks whether the selected roots match the successfully stored identity.
  private storageRootsReady(): boolean {
    const roots = this.persistedRuntimeRoots;
    return roots !== null && roots.runtimeRoot === this.runtimeRoot && roots.workspaceRoot === this.workspaceRoot;
  }

  /// Wakes pending runtime calls after the selected roots match the persisted identity.
  private releaseWaitingRuntime(): void {
    if (!this.destroyed && this.storageRootsReady()) {
      this.resolveRootsWaiter?.();
      this.resolveRootsWaiter = null;
      this.rejectRootsWaiter = null;
    }
  }

  /// Keeps all channels in this process on the roots used for native creation.
  private assertNativeStorageRoots(roots: StoragePaths): void {
    const existing = OperitRuntimeChannel.nativeRuntimeRoots;
    if ((existing !== null &&
      (existing.runtimeRoot !== roots.runtimeRoot || existing.workspaceRoot !== roots.workspaceRoot)) ||
      OperitRuntimeChannel.creatingNativeRoots.some((creating: StoragePaths): boolean =>
        creating.runtimeRoot !== roots.runtimeRoot || creating.workspaceRoot !== roots.workspaceRoot)) {
      throw new Error('Runtime and workspace roots cannot change after native creation starts; restart the application to select different roots');
    }
  }

  /// Rejects a resumed operation before it can use a released native handle.
  private requireOpenRuntime(): void {
    if (this.destroyed) throw new Error('Runtime channel has been destroyed');
  }

  /// Dispatches document work through the current runtime without blocking ArkUI.
  async renderPdf(request: string): Promise<string> {
    const handle = await this.ensureRuntimeHandle();
    this.requireOpenRuntime();
    const response = await nativeBridge.renderPdf(handle, request);
    this.requireOpenRuntime();
    return response;
  }

  /// Shares one asynchronous creation task across runtime consumers.
  private ensureRuntimeHandle(): Promise<bigint> {
    if (this.destroyed) {
      return Promise.reject(new Error('Runtime channel has been destroyed'));
    }
    if (this.runtimeCreation !== null) return this.runtimeCreation;
    if (!this.storageRootsReady()) {
      if (this.waitingRuntime === null) {
        this.waitingRuntime = new Promise<void>((resolve, reject): void => {
          this.resolveRootsWaiter = resolve;
          this.rejectRootsWaiter = reject;
        }).then((): Promise<bigint> => {
          this.waitingRuntime = null;
          return this.ensureRuntimeHandle();
        }, (error: Error): bigint => {
          this.waitingRuntime = null;
          throw error;
        });
      }
      return this.waitingRuntime;
    }
    this.runtimeCreation = this.createRuntimeHandle().catch((error: Error): bigint => {
      this.runtimeCreation = null;
      throw error;
    });
    return this.runtimeCreation;
  }

  /// Stages and admits identity switches in request order.
  private switchRuntimeIdentity(roots: StoragePaths): Promise<string> {
    const operation = this.runtimeSwitch.then(async (): Promise<string> => {
      const handle = await this.ensureRuntimeHandle();
      this.requireOpenRuntime();
      await this.stageOhosVrootAssets(roots.runtimeRoot);
      this.requireOpenRuntime();
      const response = await nativeBridge.switchRuntimeIdentity(handle, roots.runtimeRoot, roots.workspaceRoot);
      this.requireOpenRuntime();
      if ((JSON.parse(response) as RuntimeBootstrapResponse).ok) {
        OperitRuntimeChannel.nativeRuntimeRoots = roots;
        this.runtimeRoot = roots.runtimeRoot;
        this.workspaceRoot = roots.workspaceRoot;
        this.refreshOhosNetwork(this.hostEventGeneration);
      }
      return response;
    });
    this.runtimeSwitch = operation.then((): void => {}, (): void => {});
    return operation;
  }

  /// Creates Core from explicit owner roots without blocking ArkUI.
  private async createRuntimeHandle(): Promise<bigint> {
    if (this.runtimeRoot.length === 0 || this.workspaceRoot.length === 0) {
      throw new Error('Runtime and workspace roots must be set before runtime creation');
    }
    await this.folderGrantsReady;
    this.requireOpenRuntime();
    await this.stageOhosVrootAssets(this.runtimeRoot);
    if (this.destroyed) throw new Error('Runtime channel was destroyed during asset staging');
    const roots: StoragePaths = { runtimeRoot: this.runtimeRoot, workspaceRoot: this.workspaceRoot };
    this.assertNativeStorageRoots(roots);
    OperitRuntimeChannel.creatingNativeRoots.push(roots);
    try {
      await this.installHostEventMonitoring();
      this.requireOpenRuntime();
      const handle = await nativeBridge.create(
        this.runtimeRoot,
        this.workspaceRoot,
        i18n.System.getSystemLocale(),
        deviceInfo.productModel,
        this.context.abilityInfo.bundleName,
        this.context.filesDir,
        this.context.resourceManager
      );
      if (this.destroyed) {
        nativeBridge.destroy(handle);
        throw new Error('Runtime channel was destroyed during creation');
      }
      this.runtimeHandle = handle;
      OperitRuntimeChannel.nativeRuntimeRoots = roots;
      this.refreshOhosNetwork(this.hostEventGeneration);
      return handle;
    } catch (error) {
      this.releaseHostEventMonitoring();
      if (error instanceof Error) throw error;
      throw new Error(`${error}`);
    } finally {
      const creating = OperitRuntimeChannel.creatingNativeRoots;
      creating.splice(creating.indexOf(roots), 1);
    }
  }

  /// Stages runtime assets only when the packaged checksum changes.
  private async stageOhosVrootAssets(runtimeRoot: string): Promise<void> {
    const directory = `${runtimeRoot}/${OHOS_VROOT_RAWFILE_DIRECTORY}`;
    if (!await fs.access(directory)) {
      await fs.mkdir(directory, true);
    }
    const checksumPath = `${directory}/${OHOS_VROOT_ROOTFS_SHA256}`;
    const rawChecksum = `${OHOS_VROOT_RAWFILE_DIRECTORY}/${OHOS_VROOT_ROOTFS_SHA256}`;
    const checksum = new util.TextDecoder('utf-8').decode(
      this.context.resourceManager.getRawFileContentSync(rawChecksum)
    );
    const archivePath = `${directory}/${OHOS_VROOT_ROOTFS_ARCHIVE}`;
    if (await fs.access(checksumPath) && await fs.access(archivePath) &&
        await fs.readText(checksumPath) === checksum) {
      return;
    }
    await this.copyOhosVrootRawFile(
      `${OHOS_VROOT_RAWFILE_DIRECTORY}/${OHOS_VROOT_ROOTFS_ARCHIVE}`, archivePath
    );
    await this.copyOhosVrootRawFile(rawChecksum, checksumPath);
  }

  /// Copies a raw asset with bounded memory and publishes it atomically after fsync.
  private async copyOhosVrootRawFile(rawFilePath: string, destinationPath: string): Promise<void> {
    const resources = this.context.resourceManager;
    const source = await resources.getRawFd(rawFilePath);
    const temporary = `${destinationPath}.copying`;
    try {
      const file = await fs.open(temporary, fs.OpenMode.CREATE | fs.OpenMode.TRUNC | fs.OpenMode.WRITE_ONLY);
      try {
        const buffer = new ArrayBuffer(65536);
        let offset = 0;
        while (offset < source.length) {
          const count = await fs.read(source.fd, buffer, {
            offset: source.offset + offset,
            length: Math.min(buffer.byteLength, source.length - offset)
          });
          if (count <= 0) throw new Error(`Truncated runtime asset: ${rawFilePath}`);
          let written = 0;
          while (written < count) {
            const bytes = buffer.slice(written, count);
            const size = await fs.write(file.fd, bytes);
            if (size <= 0) throw new Error(`Incomplete runtime asset: ${rawFilePath}`);
            written += size;
          }
          offset += count;
        }
        await fs.fsync(file.fd);
      } finally {
        await fs.close(file);
      }
      await fs.rename(temporary, destinationPath);
    } finally {
      await resources.closeRawFd(rawFilePath);
      if (await fs.access(temporary)) await fs.unlink(temporary);
    }
  }

  /// Installs OpenHarmony common-event, network, battery, and Bluetooth producers once.
  private async installHostEventMonitoring(): Promise<void> {
    if (this.hostEventMonitoringInstalled) {
      return;
    }
    this.hostEventMonitoringInstalled = true;
    this.hostEventGeneration++;
    const generation = this.hostEventGeneration;
    if (canIUse('SystemCapability.Communication.Bluetooth.Core')) {
      bluetoothAccess.on('stateChange', this.bluetoothStateCallback);
      this.hostEventReleases.push((): void => bluetoothAccess.off('stateChange', this.bluetoothStateCallback));
      const permissions = this.bluetoothPermissions();
      const atManager = abilityAccessCtrl.createAtManager();
      const onPermissionChange = (): void => {
        if (!this.hostEventMonitoringInstalled) return;
        try { this.syncBluetoothMonitoring(); } catch (error) {
          console.error(`OpenHarmony Bluetooth permission change failed: ${error}`);
        }
      };
      atManager.on('selfPermissionStateChange', permissions, onPermissionChange);
      this.hostEventReleases.push((): void => atManager.off('selfPermissionStateChange', permissions, onPermissionChange));
      this.hostEventReleases.push((): void => this.releaseBluetoothMonitoring());
      this.installBluetoothMonitoring();
    }
    this.audioRoutingManager.on(
      'deviceChange',
      audio.DeviceFlag.OUTPUT_DEVICES_FLAG,
      this.audioDeviceChangeCallback
    );
    this.hostEventReleases.push((): void => this.audioRoutingManager.off('deviceChange', this.audioDeviceChangeCallback));
    const cancelled = new Promise<void>((_resolve, reject): void => {
      this.hostEventReleases.push((): void => reject(new Error('Runtime event registration was cancelled')));
    });
    await Promise.race([Promise.all([this.installCommonEventSubscriber(), this.installNetworkMonitoring()]), cancelled]);
    if (generation !== this.hostEventGeneration) throw new Error('Runtime event registration was cancelled');
  }

  /// Registers Bluetooth producers only after the user grants their required permission.
  private installBluetoothMonitoring(): void {
    if (!canIUse('SystemCapability.Communication.Bluetooth.Core') ||
      !this.hostEventMonitoringInstalled || this.bluetoothMonitoringInstalled ||
      !this.hasAllPermissions(this.bluetoothPermissions())) return;
    this.releaseBluetoothMonitoring();
    if (this.bluetoothEventReleases.length !== 0) throw new Error('Unable to release previous Bluetooth listeners');
    try {
      bluetoothManager.on('bluetoothDeviceFind', this.bluetoothDeviceFindCallback);
      this.bluetoothEventReleases.push((): void => bluetoothManager.off('bluetoothDeviceFind', this.bluetoothDeviceFindCallback));
      bluetoothManager.on('bondStateChange', this.bluetoothBondStateCallback);
      this.bluetoothEventReleases.push((): void => bluetoothManager.off('bondStateChange', this.bluetoothBondStateCallback));
      this.bluetoothMonitoringInstalled = true;
    } catch (error) {
      this.releaseBluetoothMonitoring();
      if (error instanceof Error) throw error;
      throw new Error(`${error}`);
    }
  }

  /// Reconciles live Bluetooth listeners after a user changes permission in system settings.
  private syncBluetoothMonitoring(): void {
    if (!this.hostEventMonitoringInstalled) return;
    if (this.hasAllPermissions(this.bluetoothPermissions())) {
      this.installBluetoothMonitoring();
    } else if (this.bluetoothMonitoringInstalled) {
      this.releaseBluetoothMonitoring();
    }
  }

  /// Releases listeners and retains failed removals until their permission is restored.
  private releaseBluetoothMonitoring(): void {
    this.bluetoothMonitoringInstalled = false;
    const releases = this.bluetoothEventReleases;
    this.bluetoothEventReleases = [];
    for (const release of releases) {
      try { release(); } catch (error) {
        this.bluetoothEventReleases.push(release);
        console.error(`OpenHarmony Bluetooth listener release failed: ${error}`);
      }
    }
  }

  /// Releases every OpenHarmony host event subscription owned by this runtime.
  private releaseHostEventMonitoring(): void {
    if (!this.hostEventMonitoringInstalled) {
      return;
    }
    this.hostEventMonitoringInstalled = false;
    this.hostEventGeneration++;
    while (this.hostEventReleases.length > 0) {
      const release = this.hostEventReleases.pop();
      try {
        release?.();
      } catch (error) {
        console.error(`OpenHarmony event monitor release failed: ${error}`);
      }
    }
  }

  /// Subscribes to documented OpenHarmony system common events.
  private async installCommonEventSubscriber(): Promise<void> {
    const generation = this.hostEventGeneration;
    const events: Array<string> = [
      commonEventManager.Support.COMMON_EVENT_BOOT_COMPLETED,
      commonEventManager.Support.COMMON_EVENT_POWER_CONNECTED,
      commonEventManager.Support.COMMON_EVENT_POWER_DISCONNECTED,
      commonEventManager.Support.COMMON_EVENT_BATTERY_LOW,
      commonEventManager.Support.COMMON_EVENT_BATTERY_OKAY,
      commonEventManager.Support.COMMON_EVENT_SCREEN_ON,
      commonEventManager.Support.COMMON_EVENT_SCREEN_OFF,
      commonEventManager.Support.COMMON_EVENT_USER_PRESENT,
      commonEventManager.Support.COMMON_EVENT_TIME_TICK,
      commonEventManager.Support.COMMON_EVENT_TIME_CHANGED,
      commonEventManager.Support.COMMON_EVENT_DATE_CHANGED,
      commonEventManager.Support.COMMON_EVENT_TIMEZONE_CHANGED,
      commonEventManager.Support.COMMON_EVENT_ENTER_FORCE_SLEEP,
      commonEventManager.Support.COMMON_EVENT_EXIT_FORCE_SLEEP,
      commonEventManager.Support.COMMON_EVENT_ENTER_HIBERNATE,
      commonEventManager.Support.COMMON_EVENT_EXIT_HIBERNATE,
      commonEventManager.Support.COMMON_EVENT_SCREEN_LOCKED,
      commonEventManager.Support.COMMON_EVENT_SCREEN_UNLOCKED,
      commonEventManager.Support.COMMON_EVENT_AIRPLANE_MODE_CHANGED,
      commonEventManager.Support.COMMON_EVENT_BLUETOOTH_REMOTEDEVICE_ACL_CONNECTED,
      commonEventManager.Support.COMMON_EVENT_BLUETOOTH_REMOTEDEVICE_ACL_DISCONNECTED
    ];
    const subscriber = await commonEventManager.createSubscriber({ 'events': events });
    if (generation !== this.hostEventGeneration) return;
    commonEventManager.subscribe(subscriber, (error, data): void => {
      if (error) {
        console.error(`OpenHarmony common event subscription failed: ${error}`);
        return;
      }
      if (generation === this.hostEventGeneration) this.handleCommonEvent(data);
    });
    this.hostEventReleases.push((): void => {
      commonEventManager.unsubscribe(subscriber, (error: Object): void => {
        if (error) console.error(`OpenHarmony common event unsubscribe failed: ${error}`);
      });
    });
  }

  /// Maps one documented OpenHarmony common event to its canonical topic data.
  private handleCommonEvent(data: commonEventManager.CommonEventData): void {
    switch (data.event) {
      case commonEventManager.Support.COMMON_EVENT_BOOT_COMPLETED:
        this.emitHostEvent('system.boot.completed', { 'bootCompleted': true });
        return;
      case commonEventManager.Support.COMMON_EVENT_POWER_CONNECTED:
        this.emitHostEvent('system.power.connected', this.ohosPowerData(true));
        return;
      case commonEventManager.Support.COMMON_EVENT_POWER_DISCONNECTED:
        this.emitHostEvent('system.power.disconnected', this.ohosPowerData(false));
        return;
      case commonEventManager.Support.COMMON_EVENT_BATTERY_LOW:
        this.emitHostEvent('system.battery.low', this.ohosBatteryData(true));
        return;
      case commonEventManager.Support.COMMON_EVENT_BATTERY_OKAY:
        this.emitHostEvent('system.battery.okay', this.ohosBatteryData(false));
        return;
      case commonEventManager.Support.COMMON_EVENT_SCREEN_ON:
        this.emitHostEvent('system.screen.on', { 'screenOn': true });
        return;
      case commonEventManager.Support.COMMON_EVENT_SCREEN_OFF:
        this.emitHostEvent('system.screen.off', { 'screenOn': false });
        return;
      case commonEventManager.Support.COMMON_EVENT_USER_PRESENT:
        this.emitHostEvent('system.user.present', { 'present': true });
        return;
      case commonEventManager.Support.COMMON_EVENT_TIME_TICK:
      case commonEventManager.Support.COMMON_EVENT_TIME_CHANGED:
        this.emitHostEvent('system.time.tick', this.ohosTimeData());
        return;
      case commonEventManager.Support.COMMON_EVENT_DATE_CHANGED:
        this.emitHostEvent('system.date.changed', this.ohosTimeData());
        return;
      case commonEventManager.Support.COMMON_EVENT_TIMEZONE_CHANGED:
        this.emitHostEvent('system.timezone.changed', this.ohosTimeData());
        return;
      case commonEventManager.Support.COMMON_EVENT_ENTER_FORCE_SLEEP:
      case commonEventManager.Support.COMMON_EVENT_ENTER_HIBERNATE:
        this.emitHostEvent('system.power.sleep', { 'sleeping': true });
        return;
      case commonEventManager.Support.COMMON_EVENT_EXIT_FORCE_SLEEP:
      case commonEventManager.Support.COMMON_EVENT_EXIT_HIBERNATE:
        this.emitHostEvent('system.power.wake', { 'sleeping': false });
        return;
      case commonEventManager.Support.COMMON_EVENT_SCREEN_LOCKED:
        this.emitHostEvent('system.session.lock', { 'locked': true });
        return;
      case commonEventManager.Support.COMMON_EVENT_SCREEN_UNLOCKED:
        this.emitHostEvent('system.session.unlock', { 'locked': false });
        this.emitHostEvent('system.user.present', { 'present': true });
        return;
      case commonEventManager.Support.COMMON_EVENT_AIRPLANE_MODE_CHANGED:
        this.emitOhosAirplaneMode();
        return;
      case commonEventManager.Support.COMMON_EVENT_BLUETOOTH_REMOTEDEVICE_ACL_CONNECTED:
        this.emitOhosBluetoothConnection(true);
        return;
      case commonEventManager.Support.COMMON_EVENT_BLUETOOTH_REMOTEDEVICE_ACL_DISCONNECTED:
        this.emitOhosBluetoothConnection(false);
        return;
    }
  }

  /// Reads and emits the canonical OpenHarmony airplane-mode state.
  private async emitOhosAirplaneMode(): Promise<void> {
    const value = await settings.getValue(this.context, settings.general.AIRPLANE_MODE_STATUS);
    if (value !== '0' && value !== '1') {
      throw new Error(`OpenHarmony returned an invalid airplane-mode value: ${value}`);
    }
    this.emitHostEvent('system.airplane_mode.changed', { 'enabled': value === '1' });
  }

  /// Emits one canonical OpenHarmony Bluetooth ACL connection transition.
  private emitOhosBluetoothConnection(connected: boolean): void {
    this.emitHostEvent(
      connected ? 'bluetooth.device.connected' : 'bluetooth.device.disconnected',
      {
        'deviceAddress': null,
        'deviceName': null,
        'connected': connected,
        'bonded': null,
        'rssi': null
      }
    );
  }

  /// Reports whether one OpenHarmony audio device is a headset route.
  private isOhosHeadsetDevice(deviceType: audio.DeviceType): boolean {
    switch (deviceType) {
      case audio.DeviceType.WIRED_HEADSET:
      case audio.DeviceType.WIRED_HEADPHONES:
      case audio.DeviceType.BLUETOOTH_SCO:
      case audio.DeviceType.BLUETOOTH_A2DP:
      case audio.DeviceType.USB_HEADSET:
        return true;
      default:
        return false;
    }
  }

  /// Reports microphone capability for one OpenHarmony headset route.
  private ohosHeadsetHasMicrophone(deviceType: audio.DeviceType): boolean {
    switch (deviceType) {
      case audio.DeviceType.WIRED_HEADSET:
      case audio.DeviceType.BLUETOOTH_SCO:
      case audio.DeviceType.USB_HEADSET:
        return true;
      case audio.DeviceType.WIRED_HEADPHONES:
      case audio.DeviceType.BLUETOOTH_A2DP:
        return false;
      default:
        throw new Error(`OpenHarmony audio device is not a headset route: ${deviceType}`);
    }
  }

  /// Builds the shared OpenHarmony external-power structure from batteryInfo.
  private ohosPowerData(connected: boolean): Record<string, Object | null> {
    const source = connected ? this.ohosPowerSource() : 'battery';
    return {
      'connected': connected,
      'source': source,
      'batteryLevel': batteryInfo.batterySOC
    };
  }

  /// Builds the shared OpenHarmony battery threshold structure from batteryInfo.
  private ohosBatteryData(low: boolean): Record<string, Object | null> {
    const charging = batteryInfo.chargingStatus === batteryInfo.BatteryChargeState.ENABLE ||
      batteryInfo.chargingStatus === batteryInfo.BatteryChargeState.FULL;
    return {
      'low': low,
      'level': batteryInfo.batterySOC,
      'charging': charging
    };
  }

  /// Maps OpenHarmony's charger enum to the shared power source vocabulary.
  private ohosPowerSource(): string {
    switch (batteryInfo.pluggedType) {
      case batteryInfo.BatteryPluggedType.AC:
        return 'ac';
      case batteryInfo.BatteryPluggedType.USB:
        return 'usb';
      case batteryInfo.BatteryPluggedType.WIRELESS:
        return 'wireless';
      case batteryInfo.BatteryPluggedType.NONE:
        return 'battery';
      default:
        throw new Error(`OpenHarmony battery plugged type is unsupported: ${batteryInfo.pluggedType}`);
    }
  }

  /// Builds the shared OpenHarmony clock and timezone structure.
  private ohosTimeData(): Record<string, Object | null> {
    return {
      'timestampMillis': Date.now(),
      'timezone': i18n.getTimeZone().getID()
    };
  }

  /// Installs OpenHarmony's default-network capability observer.
  private async installNetworkMonitoring(): Promise<void> {
    const generation = this.hostEventGeneration;
    const monitor = connection.createNetConnection();
    monitor.on('netCapabilitiesChange', (event): void => {
      if (generation === this.hostEventGeneration) {
        this.emitOhosNetwork(event.netHandle, event.netCap, generation, ++this.hostNetworkRevision);
      }
    });
    monitor.on('netLost', (): void => {
      if (generation !== this.hostEventGeneration) return;
      this.hostNetworkRevision++;
      this.emitHostEvent('system.network.changed', {
        'connected': false,
        'networkType': 'none',
        'metered': null,
        'interfaceName': null
      });
    });
    monitor.on('netUnavailable', (): void => {
      if (generation !== this.hostEventGeneration) return;
      this.hostNetworkRevision++;
      this.emitHostEvent('system.network.changed', {
        'connected': false,
        'networkType': 'none',
        'metered': null,
        'interfaceName': null
      });
    });
    monitor.on('netConnectionPropertiesChange', (event: connection.NetConnectionPropertyInfo): void => {
      if (generation === this.hostEventGeneration) this.writeGuestResolver(event.connectionProperties);
    });
    return new Promise<void>((resolve, reject): void => {
      let cancelled = false;
      let failed = false;
      this.hostEventReleases.push((): void => {
        cancelled = true;
        if (!failed) this.unregisterHostNetwork(monitor);
      });
      monitor.register((error: Object): void => {
        if (error) {
          failed = true;
          reject(error);
        } else {
          if (cancelled || generation !== this.hostEventGeneration) this.unregisterHostNetwork(monitor);
          resolve();
        }
      });
    });
  }

  /// Refreshes network state after Core exists without overwriting newer events.
  private async refreshOhosNetwork(generation: number): Promise<void> {
    const revision = this.hostNetworkRevision;
    try {
      const handle = await connection.getDefaultNet();
      if (generation !== this.hostEventGeneration || revision !== this.hostNetworkRevision) return;
      if (handle.netId === 0) {
        this.emitHostEvent('system.network.changed', {
          'connected': false, 'networkType': 'none', 'metered': null, 'interfaceName': null
        });
        return;
      }
      const capabilities = await connection.getNetCapabilities(handle);
      if (generation === this.hostEventGeneration && revision === this.hostNetworkRevision) {
        this.emitOhosNetwork(handle, capabilities, generation, revision);
      }
    } catch (error) {
      console.error(`OpenHarmony network state query failed: ${error}`);
    }
  }

  /// Releases a registered network monitor even when registration finishes after teardown.
  private unregisterHostNetwork(monitor: connection.NetConnection): void {
    try {
      monitor.unregister((error: Object): void => {
        if (error) console.error(`OpenHarmony network monitor unregister failed: ${error}`);
      });
    } catch (error) {
      console.error(`OpenHarmony network monitor unregister failed: ${error}`);
    }
  }

  /// Publishes the active network DNS servers for Linux guest tools.
  private writeGuestResolver(properties: connection.ConnectionProperties): void {
    const content = properties.dnses.map((address: connection.NetAddress): string => {
      return `nameserver ${address.address}\n`;
    }).join('');
    const path = `${this.runtimeRoot}/${OHOS_VROOT_RAWFILE_DIRECTORY}/resolv.conf`;
    const file = fs.openSync(`${path}.writing`, fs.OpenMode.CREATE | fs.OpenMode.TRUNC | fs.OpenMode.WRITE_ONLY);
    try { fs.writeSync(file.fd, content); } finally { fs.closeSync(file); }
    fs.renameSync(`${path}.writing`, path);
  }

  /// Resolves OpenHarmony network metadata and emits the canonical network structure.
  private emitOhosNetwork(
    netHandle: connection.NetHandle,
    capabilities: connection.NetCapabilities,
    generation: number,
    revision: number
  ): void {
    connection.getConnectionProperties(netHandle).then((properties: connection.ConnectionProperties): void => {
      if (generation !== this.hostEventGeneration || revision !== this.hostNetworkRevision) return;
      this.writeGuestResolver(properties);
      const caps = capabilities.networkCap ?? [];
      const connected = caps.includes(connection.NetCap.NET_CAPABILITY_INTERNET);
      const metered = !caps.includes(connection.NetCap.NET_CAPABILITY_NOT_METERED);
      this.emitHostEvent('system.network.changed', {
        'connected': connected,
        'networkType': connected ? this.ohosNetworkType(capabilities.bearerTypes) : 'none',
        'metered': metered,
        'interfaceName': properties.interfaceName
      });
    }).catch((error: Object): void => {
      console.error(`OpenHarmony network metadata query failed: ${error}`);
    });
  }

  /// Maps OpenHarmony bearer types to the shared network vocabulary.
  private ohosNetworkType(bearerTypes: Array<connection.NetBearType>): string {
    if (bearerTypes.includes(connection.NetBearType.BEARER_WIFI)) {
      return 'wifi';
    }
    if (bearerTypes.includes(connection.NetBearType.BEARER_CELLULAR)) {
      return 'cellular';
    }
    if (bearerTypes.includes(connection.NetBearType.BEARER_ETHERNET)) {
      return 'ethernet';
    }
    return 'other';
  }

  /// Waits for Core and forwards each host event with its original timestamp.
  private emitHostEvent(topic: string, data: Record<string, Object | null>): void {
    const event = JSON.stringify({
      'domain': 'host',
      'source': 'ohos.system',
      'topic': topic,
      'platform': 'ohos',
      'payload': data,
      'occurredAtMillis': Date.now()
    });
    this.ensureRuntimeHandle().then((handle: bigint): void => {
      this.requireOpenRuntime();
      const response = JSON.parse(nativeBridge.emitRuntimeEvent(handle, event)) as RuntimeEventDeliveryResponse;
      if (!response.ok) {
        throw new Error(response.error ?? 'OpenHarmony host event delivery failed');
      }
    }).catch((error: Object): void => {
      console.error(`OpenHarmony host event ${topic} delivery failed: ${error}`);
    });
  }


  /// Returns the current OpenHarmony system language code.
  private ownerSystemLanguageCode(): JsonStringPayload {
    return {
      languageCode: i18n.System.getSystemLocale()
    };
  }

  /// Shares one complete image read and encoding across concurrent paste requests.
  private async readClipboardImages(): Promise<Array<ClipboardImagePayload>> {
    if (this.clipboardRead === null) this.clipboardRead = this.loadClipboardImages();
    const request = this.clipboardRead;
    try { return await request; }
    finally { if (this.clipboardRead === request) this.clipboardRead = null; }
  }

  /// Reads encoded images and PixelMaps from the pasteboard.
  private async loadClipboardImages(): Promise<Array<ClipboardImagePayload>> {
    const images = new Array<ClipboardImagePayload>();
    const clipboard = pasteboard.getSystemPasteboard();
    const formats = [...CLIPBOARD_IMAGE_MIME_TYPES, pasteboard.MIMETYPE_PIXELMAP];
    const availableTypes = await clipboard.getMimeTypes();
    if (!formats.some((type: string): boolean => availableTypes.includes(type))) return images;
    const stage = this.windowStage;
    if (this.destroyed || stage === null) throw new Error('Clipboard image paste window is unavailable');
    let cancel: (() => void) | null = null;
    try {
      const mainWindow = await new Promise<window.Window>((resolve, reject): void => {
        cancel = (): void => reject(new Error('Clipboard image paste was cancelled'));
        this.cancelClipboardPaste = cancel;
        stage.getMainWindow().then(resolve, reject);
      });
      if (this.destroyed || this.windowStage !== stage) throw new Error('Clipboard image paste window was destroyed');
      await new Promise<void>((resolve, reject): void => {
        cancel = requestClipboardPaste(mainWindow.getUIContext(), resolve, reject);
        this.cancelClipboardPaste = cancel;
      });
    } finally {
      if (this.cancelClipboardPaste === cancel) this.cancelClipboardPaste = null;
    }
    if (this.destroyed || this.windowStage !== stage) throw new Error('Clipboard image paste window was destroyed');
    const data = await clipboard.getData();
    const recordCount = data.getRecordCount();
    for (let index = 0; index < recordCount; index += 1) {
      if (this.destroyed || this.windowStage !== stage) throw new Error('Clipboard image paste window was destroyed');
      const record = data.getRecord(index);
      const available = record.getValidTypes(formats);
      const format = formats.find((type: string): boolean => available.includes(type));
      if (format === undefined) continue;
      const value = await record.getData(format);
      if (format === pasteboard.MIMETYPE_PIXELMAP) {
        images.push({ mimeType: 'image/png', bytes: await this.packPasteboardPixelMap(value as image.PixelMap) });
      } else {
        if (!(value instanceof ArrayBuffer)) throw new Error(`Invalid ${format} pasteboard record`);
        images.push({ mimeType: format, bytes: value });
      }
    }
    if (this.destroyed || this.windowStage !== stage) throw new Error('Clipboard image paste window was destroyed');
    return images;
  }

  /// Packs one OpenHarmony pasteboard PixelMap record into PNG bytes.
  private async packPasteboardPixelMap(pixelMap: image.PixelMap): Promise<ArrayBuffer> {
    try {
      const packer = image.createImagePacker();
      try {
        return await packer.packing(pixelMap, {
          format: 'image/png',
          quality: 100,
          bufferSize: 20 * 1024 * 1024
        });
      } finally { await packer.release(); }
    } finally { await pixelMap.release(); }
  }

  /// Captures the active OpenHarmony window into a PNG file.
  private async ownerSystemCaptureScreenshot(): Promise<SystemCaptureScreenshotResponse> {
    if (this.windowStage === null) {
      throw new Error('OpenHarmony WindowStage is not available for screenshot capture');
    }
    const mainWindow = await this.windowStage.getMainWindow();
    const pixelMap = await mainWindow.snapshot();
    const packer = image.createImagePacker();
    try {
      const png = await packer.packing(pixelMap, {
        format: 'image/png',
        quality: 100,
        bufferSize: 20 * 1024 * 1024
      });
      const path = `${this.context.filesDir}/screenshot_${Date.now()}.png`;
      const file = await fs.open(path, fs.OpenMode.CREATE | fs.OpenMode.TRUNC | fs.OpenMode.WRITE_ONLY);
      try {
        let offset = 0;
        while (offset < png.byteLength) {
          const written = await fs.write(file.fd, png.slice(offset));
          if (written <= 0) throw new Error('Incomplete screenshot write');
          offset += written;
        }
      } finally { await fs.close(file); }
      return { path: path };
    } finally {
      try { await packer.release(); } finally { await pixelMap.release(); }
    }
  }

  /// Handles one generic OpenHarmony system operation command.
  private async ownerSystemOperation(call: MethodCall): Promise<SystemOperationResponse> {
    const operation = this.mapString(call, 'operation');
    const paramsJson = this.mapString(call, 'paramsJson');
    const params = JSON.parse(paramsJson) as JsonPayload;
    let value: Object;
    switch (operation) {
      case 'toast':
        value = this.systemToast(params);
        break;
      case 'send_notification':
        value = await this.systemSendNotification(params);
        break;
      case 'modify_system_setting':
        value = this.systemModifySetting(params);
        break;
      case 'get_system_setting':
        value = this.systemGetSetting(params);
        break;
      case 'install_app':
        value = await this.systemInstallApp(params);
        break;
      case 'uninstall_app':
        value = await this.systemUninstallApp(params);
        break;
      case 'list_installed_apps':
        value = await this.systemListInstalledApps(params);
        break;
      case 'start_app':
        value = await this.systemStartApp(params);
        break;
      case 'stop_app':
        value = this.systemStopApp(params);
        break;
      case 'get_notifications':
        value = await this.systemGetNotifications(params);
        break;
      case 'get_app_usage_time':
        value = await this.systemGetAppUsageTime(params);
        break;
      case 'get_device_location':
        value = await this.systemGetDeviceLocation(params);
        break;
      case 'device_info':
        value = this.systemDeviceInfo();
        break;
      default:
        throw new Error(`unsupported OpenHarmony system operation: ${operation}`);
    }
    return {
      resultJson: JSON.stringify(value)
    };
  }

  /// Shows one OpenHarmony toast.
  private systemToast(params: JsonPayload): JsonPayload {
    const message = this.objectString(params, 'message');
    promptAction.showToast({ message: message });
    return {
      success: true
    };
  }

  /// Publishes one OpenHarmony notification.
  private async systemSendNotification(params: JsonPayload): Promise<JsonPayload> {
    const title = this.objectString(params, 'title');
    const message = this.objectString(params, 'message');
    const activation = this.notificationActivation(params);
    const notificationWantAgent = await wantAgent.getWantAgent({
      wants: [{
        bundleName: this.context.abilityInfo.bundleName,
        abilityName: this.context.abilityInfo.name,
        parameters: {
          operitNotificationActivation: JSON.stringify(activation)
        }
      }],
      operationType: wantAgent.OperationType.START_ABILITY,
      requestCode: Date.now() % 2147483647,
      wantAgentFlags: [wantAgent.WantAgentFlags.UPDATE_PRESENT_FLAG]
    });
    await notificationManager.requestEnableNotification();
    await notificationManager.publish({
      id: Date.now() % 2147483647,
      slotType: notificationManager.SlotType.OTHER_TYPES,
      content: {
        contentType: notificationManager.ContentType.NOTIFICATION_CONTENT_BASIC_TEXT,
        normal: {
          title: title,
          text: message
        }
      },
      wantAgent: notificationWantAgent
    } as notificationManager.NotificationRequest);
    return {
      success: true
    };
  }

  /// Validates the application destination embedded in one system notification request.
  private notificationActivation(params: JsonPayload): JsonPayload {
    const activation = params.activation;
    if (activation === undefined || activation.type === undefined) {
      throw new Error('OpenHarmony notification activation is required');
    }
    if (activation.type === 'open_application') {
      return {
        type: activation.type
      };
    }
    if (activation.type === 'open_chat' &&
      typeof activation.chatId === 'string' && activation.chatId.length > 0) {
      return {
        type: activation.type,
        chatId: activation.chatId
      };
    }
    throw new Error(`Unsupported OpenHarmony notification activation: ${activation.type}`);
  }

  /// Writes one OpenHarmony settings value.
  private systemModifySetting(params: JsonPayload): JsonPayload {
    const namespace = this.objectString(params, 'namespace');
    const setting = this.objectString(params, 'setting');
    const value = this.objectString(params, 'value');
    const success = settings.setValueSync(this.context, setting, value);
    if (!success) {
      throw new Error(`OpenHarmony setting write failed: ${setting}`);
    }
    return {
      namespace: namespace,
      setting: setting,
      value: value
    };
  }

  /// Reads one OpenHarmony settings value.
  private systemGetSetting(params: JsonPayload): JsonPayload {
    const namespace = this.objectString(params, 'namespace');
    const setting = this.objectString(params, 'setting');
    const value = settings.getValueSync(this.context, setting, '');
    return {
      namespace: namespace,
      setting: setting,
      value: value
    };
  }

  /// Requests package installation through the OpenHarmony ability resolver.
  private async systemInstallApp(params: JsonPayload): Promise<JsonPayload> {
    const path = this.objectString(params, 'path');
    this.requireAccessibleFile(path);
    if (!path.toLowerCase().endsWith('.hap')) {
      throw new Error('OpenHarmony installation requires a .hap package');
    }
    await this.context.startAbility({
      action: 'ohos.want.action.viewData',
      uri: fileUri.getUriFromPath(path),
      type: 'application/vnd.ohos.hap',
      flags: wantConstant.Flags.FLAG_AUTH_READ_URI_PERMISSION
    } as Want);
    return {
      operationType: 'install_app',
      packageName: path,
      success: true,
      details: 'System HAP installer opened; complete system confirmation. Installation is not yet verified.',
      installState: 'installer_opened'
    };
  }

  /// Opens the OpenHarmony application details screen for uninstall management.
  private async systemUninstallApp(params: JsonPayload): Promise<JsonPayload> {
    const packageName = this.objectString(params, 'packageName');
    await this.context.startAbility({
      action: 'ohos.settings.application.details',
      parameters: {
        bundleName: packageName
      }
    } as Want);
    return {
      operationType: 'uninstall_app',
      packageName: packageName,
      success: true,
      details: 'Application settings opened. The user must choose uninstall and confirm; application removal is not yet verified.'
    };
  }

  /// Lists OpenHarmony installed applications.
  private async systemListInstalledApps(params: JsonPayload): Promise<JsonPayload> {
    const includeSystemApps = this.objectBool(params, 'includeSystemApps');
    const applications = await bundle.getAllApplicationInfo(0) as Array<OhosApplicationInfo>;
    const packages: Array<string> = [];
    applications.forEach((entry: OhosApplicationInfo) => {
      if (includeSystemApps || !entry.systemApp) {
        packages.push(entry.name);
      }
    });
    return {
      includesSystemApps: includeSystemApps,
      packages: packages.sort()
    };
  }

  /// Starts one OpenHarmony application by bundle name.
  private async systemStartApp(params: JsonPayload): Promise<JsonPayload> {
    const packageName = this.objectString(params, 'packageName');
    await this.context.startAbility({
      bundleName: packageName,
      action: 'ohos.want.action.home',
      entities: ['entity.system.home']
    } as Want);
    return {
      operationType: 'start_app',
      packageName: packageName,
      success: true,
      details: 'ohos launch want started'
    };
  }

  /// Reports unavailable arbitrary application stop control.
  private systemStopApp(params: JsonPayload): JsonPayload {
    const packageName = this.objectString(params, 'packageName');
    throw new Error(`OpenHarmony public appManager API does not expose stop for arbitrary bundle: ${packageName}`);
  }

  /// Reads active OpenHarmony notifications visible to this application.
  private async systemGetNotifications(params: JsonPayload): Promise<JsonPayload> {
    const limit = this.objectNumber(params, 'limit');
    const includeOngoing = this.objectBool(params, 'includeOngoing');
    const notifications = await notificationManager.getActiveNotifications();
    const entries: Array<JsonPayload> = [];
    notifications.forEach((entry: notificationManager.NotificationRequest) => {
      if (!includeOngoing && entry.isOngoing === true) {
        return;
      }
      if (entries.length >= limit) {
        return;
      }
      const content = entry.content.normal;
      entries.push({
        packageName: entry.creatorBundleName ?? this.context.abilityInfo.bundleName,
        text: content === undefined ? '' : `${content.title}: ${content.text}`,
        timestamp: entry.deliveryTime ?? Date.now()
      });
    });
    return {
      notifications: entries,
      timestamp: Date.now()
    };
  }

  /// Reads usage data exposed by the current OpenHarmony bundle-state API.
  private async systemGetAppUsageTime(params: JsonPayload): Promise<JsonPayload> {
    const packageName = this.objectString(params, 'packageName');
    const sinceHours = this.objectNumber(params, 'sinceHours');
    const limit = this.objectNumber(params, 'limit');
    const includeSystemApps = this.objectBool(params, 'includeSystemApps');
    if (sinceHours <= 0 || limit <= 0) {
      throw new Error('since_hours and limit must be greater than 0');
    }
    throw new Error('OpenHarmony SDK does not expose an application usage statistics API to this application');
  }

  /// Reads the current OpenHarmony device location.
  private async systemGetDeviceLocation(params: JsonPayload): Promise<JsonPayload> {
    const timeout = this.objectNumber(params, 'timeout');
    if (timeout <= 0) throw new Error('Location timeout must be greater than zero seconds');
    const highAccuracy = this.objectBool(params, 'highAccuracy');
    const includeAddress = this.objectBool(params, 'includeAddress');
    const location = await geoLocationManager.getCurrentLocation({
      priority: highAccuracy ? geoLocationManager.LocationRequestPriority.ACCURACY : geoLocationManager.LocationRequestPriority.LOW_POWER,
      scenario: highAccuracy ? geoLocationManager.LocationRequestScenario.NAVIGATION : geoLocationManager.LocationRequestScenario.DAILY_LIFE_SERVICE,
      timeoutMs: timeout * 1000
    });
    let address = '';
    let city = '';
    let province = '';
    let country = '';
    if (includeAddress) {
      const addresses = await geoLocationManager.getAddressesFromLocation({
        latitude: location.latitude,
        longitude: location.longitude,
        maxItems: 1
      });
      if (addresses.length > 0) {
        const first = addresses[0];
        address = `${first.countryName ?? ''}${first.administrativeArea ?? ''}${first.locality ?? ''}${first.roadName ?? ''}`;
        city = first.locality ?? '';
        province = first.administrativeArea ?? '';
        country = first.countryName ?? '';
      }
    }
    return {
      latitude: location.latitude,
      longitude: location.longitude,
      accuracy: location.accuracy,
      provider: 'ohos.geoLocationManager',
      timestamp: location.timeStamp,
      rawData: JSON.stringify(location),
      address: address,
      city: city,
      province: province,
      country: country
    };
  }

  /// Reads OpenHarmony device information.
  private systemDeviceInfo(): JsonPayload {
    const currentDisplay = display.getDefaultDisplaySync();
    const memory = hidebug.getSystemMemInfo();
    const network = connection.getDefaultNetSync();
    const charging = batteryInfo.chargingStatus === batteryInfo.BatteryChargeState.ENABLE ||
      batteryInfo.chargingStatus === batteryInfo.BatteryChargeState.FULL;
    return {
      deviceId: deviceInfo.ODID,
      model: deviceInfo.productModel,
      manufacturer: deviceInfo.manufacture,
      androidVersion: deviceInfo.osFullName,
      sdkVersion: deviceInfo.sdkApiVersion,
      screenResolution: `${currentDisplay.width}x${currentDisplay.height}`,
      screenDensity: currentDisplay.densityPixels,
      totalMemory: (memory.totalMem * BigInt(1024)).toString(),
      availableMemory: (memory.availableMem * BigInt(1024)).toString(),
      totalStorage: statvfs.getTotalSizeSync(this.context.filesDir).toString(),
      availableStorage: statvfs.getFreeSizeSync(this.context.filesDir).toString(),
      batteryLevel: batteryInfo.batterySOC,
      batteryCharging: charging,
      cpuInfo: deviceInfo.abiList,
      networkType: network.netId === 0 ? 'none' : this.ohosNetworkType(connection.getNetCapabilitiesSync(network).bearerTypes),
      additionalInfo: {
        deviceType: deviceInfo.deviceType,
        brand: deviceInfo.brand,
        marketName: deviceInfo.marketName,
        displayVersion: deviceInfo.displayVersion,
        buildType: deviceInfo.buildType,
        displayName: currentDisplay.name
      }
    };
  }

  /// Prepares a local file descriptor or a network URL and retains the file until release.
  private prepareAudioPlayer(
    player: media.AVPlayer,
    source: string,
    local: boolean,
    onState: (state: media.AVPlayerState) => void
  ): Promise<void> {
    this.audioSources.set(player, null);
    return new Promise<void>((resolve, reject): void => {
      let preparing = true;
      const fail = (error: Error): void => {
        if (!preparing) return;
        preparing = false;
        clearTimeout(timer);
        reject(error);
      };
      const timer = setTimeout((): void => fail(new Error('Audio preparation timed out')), 30000);
      player.on('stateChange', (state: media.AVPlayerState): void => {
        onState(state);
        if (state === 'initialized') {
          player.prepare().catch((error: Error): void => fail(error));
        } else if (state === 'prepared' && preparing) {
          preparing = false;
          clearTimeout(timer);
          resolve();
        } else if (state === 'released') {
          fail(new Error('Audio player released during preparation'));
        }
      });
      player.on('error', (error: Error): void => fail(error));
      try {
        if (local) {
          const file = fs.openSync(source, fs.OpenMode.READ_ONLY);
          this.audioSources.set(player, file);
          player.fdSrc = { fd: file.fd, offset: 0, length: fs.statSync(file.fd).size };
        } else {
          player.url = source;
        }
      } catch (error) { fail(new Error(`${error}`)); }
    });
  }

  /// Releases each owned player once, closing its descriptor after native playback ends.
  private async releaseAudioPlayer(player: media.AVPlayer): Promise<void> {
    if (!this.audioSources.has(player)) return;
    const file = this.audioSources.get(player);
    this.audioSources.delete(player);
    try {
      await player.release();
    } finally {
      if (file) fs.closeSync(file);
    }
  }

  /// Plays one local audio file with OpenHarmony AVPlayer.
  private async ownerAudioPlay(call: MethodCall): Promise<AudioPlayResponse> {
    const path = this.mapString(call, 'path');
    this.requireAccessibleFile(path);
    const player = await media.createAVPlayer();
    try {
      await this.prepareAudioPlayer(player, path, true, (state: media.AVPlayerState): void => {
        if (state === 'completed' || state === 'stopped' || state === 'error') {
          this.releaseAudioPlayer(player).catch((error: Error): void => { console.error(error.message); });
        }
      });
      await player.play();
    } catch (error) {
      await this.releaseAudioPlayer(player);
      throw new Error(`${error}`);
    }
    return {
      path: path,
      started: true,
      details: 'ohos_av_player_started'
    };
  }

  /// Handles one OpenHarmony TTS playback command.
  private async ownerTtsPlayback(call: MethodCall): Promise<TtsPlaybackResponse> {
    const command = this.mapString(call, 'command');
    switch (command) {
      case 'play':
        return this.ttsPlay(call);
      case 'pause':
        return this.ttsPause();
      case 'resume':
        return this.ttsResume();
      case 'stop':
        return this.ttsStop();
      case 'state':
        return this.ttsStatus('ohos tts player status');
      default:
        throw new Error(`unsupported TTS playback command: ${command}`);
    }
  }

  /// Starts one synthesized WAV with OpenHarmony AVPlayer.
  private async ttsPlay(call: MethodCall): Promise<TtsPlaybackResponse> {
    const path = this.mapString(call, 'audioPath');
    this.requireAccessibleFile(path);
    await this.releaseTtsPlayer();
    const player = await media.createAVPlayer();
    this.ttsPlayer = player;
    this.ttsPath = path;
    this.ttsState = 'preparing';
    try {
      await this.prepareAudioPlayer(player, path, true, (state: media.AVPlayerState): void => {
        if (this.ttsPlayer !== player) return;
        this.ttsState = state;
        if (state === 'completed' || state === 'stopped' || state === 'error') {
          this.ttsPlayer = null;
          this.releaseAudioPlayer(player).catch((error: Error): void => { console.error(error.message); });
        }
      });
      await player.play();
      this.ttsState = 'playing';
      return this.ttsStatus('ohos tts playback started');
    } catch (error) {
      if (this.ttsPlayer === player) {
        this.ttsPlayer = null;
        await this.releaseAudioPlayer(player);
      }
      this.ttsState = 'error';
      throw new Error(`${error}`);
    }
  }

  /// Pauses the active OpenHarmony TTS player.
  private async ttsPause(): Promise<TtsPlaybackResponse> {
    const player = this.ttsPlayer;
    if (player === null || this.ttsState === 'completed' || this.ttsState === 'stopped') {
      return this.ttsStatus('ohos tts playback is not active');
    }
    if (this.ttsState === 'paused') {
      return this.ttsStatus('ohos tts playback is already paused');
    }
    await player.pause();
    this.ttsState = 'paused';
    return this.ttsStatus('ohos tts playback paused');
  }

  /// Resumes the paused OpenHarmony TTS player.
  private async ttsResume(): Promise<TtsPlaybackResponse> {
    const player = this.ttsPlayer;
    if (player === null || this.ttsState !== 'paused') {
      return this.ttsStatus('ohos tts playback is not paused');
    }
    await player.play();
    this.ttsState = 'playing';
    return this.ttsStatus('ohos tts playback resumed');
  }

  /// Stops and releases the active OpenHarmony TTS player.
  private async ttsStop(): Promise<TtsPlaybackResponse> {
    await this.releaseTtsPlayer();
    this.ttsState = 'stopped';
    return this.ttsStatus('ohos tts playback stopped');
  }

  /// Builds the authoritative OpenHarmony TTS playback status.
  private ttsStatus(details: string): TtsPlaybackResponse {
    const active = this.ttsPlayer !== null &&
      (this.ttsState === 'playing' || this.ttsState === 'paused' || this.ttsState === 'preparing');
    return {
      path: this.ttsPath,
      active: active,
      paused: active && this.ttsState === 'paused',
      details: details
    };
  }

  /// Releases the owned OpenHarmony TTS player.
  private async releaseTtsPlayer(): Promise<void> {
    const player = this.ttsPlayer;
    this.ttsPlayer = null;
    if (player !== null) {
      await this.releaseAudioPlayer(player);
    }
  }

  /// Handles one OpenHarmony music playback command.
  private async ownerMusicPlayback(call: MethodCall): Promise<MusicPlaybackResponse> {
    const command = this.mapString(call, 'command');
    switch (command) {
      case 'play':
        return this.musicPlay(call);
      case 'pause':
        return this.musicPause();
      case 'resume':
        return this.musicResume();
      case 'stop':
        return this.musicStop();
      case 'seek':
        return this.musicSeek(this.mapNumber(call, 'positionMs'));
      case 'set_volume':
        return this.musicSetVolume(this.mapNumber(call, 'volume'));
      case 'status':
        return this.musicStatus('ohos music player status');
      default:
        throw new Error(`unsupported music command: ${command}`);
    }
  }

  /// Starts OpenHarmony music playback with AVPlayer.
  private async musicPlay(call: MethodCall): Promise<MusicPlaybackResponse> {
    const source = this.mapString(call, 'source');
    const sourceType = this.mapString(call, 'sourceType');
    const volume = this.normalizedVolume(this.mapNumber(call, 'volume'));
    const loopPlayback = this.mapBool(call, 'loopPlayback');
    let local: boolean;
    switch (sourceType) {
      case 'path':
        this.requireAccessibleFile(source);
        local = true;
        break;
      case 'uri': case 'url': local = source.startsWith('file://'); break;
      default:
        throw new Error(`unsupported music sourceType: ${sourceType}`);
    }
    const player = await media.createAVPlayer();
    try {
      await this.prepareAudioPlayer(player, source, local, (state: media.AVPlayerState): void => {
        if (this.musicPlayer === player) this.musicState = state;
      });
      player.loop = loopPlayback;
      player.setVolume(volume);
      const startPositionMs = this.mapNumber(call, 'positionMs');
      if (startPositionMs > 0) {
        player.seek(startPositionMs);
      }
      await this.releaseMusicPlayer();
      this.musicPlayer = player;
      this.musicState = 'playing';
      this.musicSource = source;
      this.musicSourceType = sourceType;
      this.musicTitle = this.mapOptionalString(call, 'title');
      this.musicArtist = this.mapOptionalString(call, 'artist');
      this.musicVolume = volume;
      this.musicLoopPlayback = loopPlayback;
      await player.play();
    } catch (error) {
      if (this.musicPlayer === player) {
        this.musicPlayer = null;
        this.musicState = 'error';
      }
      await this.releaseAudioPlayer(player);
      throw new Error(`${error}`);
    }
    return this.musicStatus('ohos music playback started');
  }

  /// Pauses OpenHarmony music playback.
  private async musicPause(): Promise<MusicPlaybackResponse> {
    const player = this.requireMusicPlayer();
    await player.pause();
    this.musicState = 'paused';
    return this.musicStatus('ohos music playback paused');
  }

  /// Resumes OpenHarmony music playback.
  private async musicResume(): Promise<MusicPlaybackResponse> {
    const player = this.requireMusicPlayer();
    await player.play();
    this.musicState = 'playing';
    return this.musicStatus('ohos music playback resumed');
  }

  /// Stops OpenHarmony music playback.
  private async musicStop(): Promise<MusicPlaybackResponse> {
    await this.releaseMusicPlayer();
    this.musicState = 'stopped';
    return this.musicStatus('ohos music playback stopped');
  }

  /// Seeks OpenHarmony music playback.
  private async musicSeek(positionMs: number): Promise<MusicPlaybackResponse> {
    const player = this.requireMusicPlayer();
    player.seek(Math.max(0, positionMs));
    return this.musicStatus('ohos music playback seeked');
  }

  /// Updates OpenHarmony music playback volume.
  private async musicSetVolume(volume: number): Promise<MusicPlaybackResponse> {
    const player = this.requireMusicPlayer();
    this.musicVolume = this.normalizedVolume(volume);
    player.setVolume(this.musicVolume);
    return this.musicStatus('ohos music playback volume changed');
  }

  /// Builds the current OpenHarmony music playback status.
  private musicStatus(message: string): MusicPlaybackResponse {
    const player = this.musicPlayer;
    const state = player === null ? this.musicState : player.state;
    return {
      state: state,
      source: this.musicSource,
      sourceType: this.musicSourceType,
      title: this.musicTitle,
      artist: this.musicArtist,
      durationMs: player === null || player.duration < 0 ? null : player.duration,
      positionMs: player === null ? 0 : player.currentTime,
      bufferedPositionMs: player === null ? 0 : player.currentTime,
      volume: this.musicVolume,
      loopPlayback: this.musicLoopPlayback,
      message: message
    };
  }

  /// Returns the active OpenHarmony music player.
  private requireMusicPlayer(): media.AVPlayer {
    if (this.musicPlayer === null) {
      throw new Error('OpenHarmony music player is not initialized');
    }
    return this.musicPlayer;
  }

  /// Releases the active OpenHarmony music player.
  private async releaseMusicPlayer(): Promise<void> {
    const player = this.musicPlayer;
    this.musicPlayer = null;
    if (player !== null) {
      await this.releaseAudioPlayer(player);
    }
  }

  /// Normalizes one audio volume value.
  private normalizedVolume(volume: number): number {
    return Math.min(1.0, Math.max(0.0, volume));
  }

  /// Returns the current OpenHarmony onboarding permission statuses.
  private hostOnboardingPermissionSnapshot(call: MethodCall): OnboardingSnapshot {
    this.requireOhosOnboardingHost(call);
    this.syncBluetoothMonitoring();
    return {
      'ohos.location': this.onboardingRequirement('ohos.location', this.hasAllPermissions(this.locationPermissions())),
      'ohos.bluetooth': canIUse('SystemCapability.Communication.Bluetooth.Core')
        ? this.onboardingRequirement('ohos.bluetooth', this.hasAllPermissions(this.bluetoothPermissions()))
        : { id: 'ohos.bluetooth', status: 'Unavailable' }
    };
  }

  /// Requests the OpenHarmony permissions attached to one onboarding requirement.
  private async hostOnboardingRequestPermission(call: MethodCall): Promise<void> {
    this.requireOhosOnboardingHost(call);
    const requirementId = this.mapString(call, 'requirementId');
    const permissions = this.onboardingRequirementPermissions(requirementId);
    const atManager = abilityAccessCtrl.createAtManager();
    await atManager.requestPermissionsFromUser(this.context, permissions);
    this.installBluetoothMonitoring();
  }

  /// Validates that the onboarding call targets the OpenHarmony host.
  private requireOhosOnboardingHost(call: MethodCall): void {
    const hostId = this.mapString(call, 'hostId');
    if (hostId !== 'ohos') {
      throw new Error('Invalid onboarding host');
    }
  }

  /// Maps one OpenHarmony onboarding requirement to its runtime permissions.
  private onboardingRequirementPermissions(requirementId: string): Array<Permissions> {
    switch (requirementId) {
      case 'ohos.location':
        return this.locationPermissions();
      case 'ohos.bluetooth':
        return this.bluetoothPermissions();
      default:
        throw new Error(`Invalid OpenHarmony onboarding requirement: ${requirementId}`);
    }
  }

  /// Builds one onboarding requirement status payload for Dart.
  private onboardingRequirement(id: string, satisfied: boolean): OnboardingRequirementStatus {
    return {
      id: id,
      status: satisfied ? 'Satisfied' : 'Missing'
    };
  }

  /// Checks that every listed OpenHarmony permission is granted.
  private hasAllPermissions(permissions: Array<Permissions>): boolean {
    const atManager = abilityAccessCtrl.createAtManager();
    const tokenId = this.context.applicationInfo.accessTokenId;
    return permissions.every((permission: Permissions): boolean => {
      return atManager.verifyAccessTokenSync(tokenId, permission) === abilityAccessCtrl.GrantStatus.PERMISSION_GRANTED;
    });
  }

  /// Returns OpenHarmony permissions required for location operations.
  private locationPermissions(): Array<Permissions> {
    return [
      'ohos.permission.LOCATION',
      'ohos.permission.APPROXIMATELY_LOCATION'
    ];
  }

  /// Returns the user-granted permission required by API 18 Bluetooth operations.
  private bluetoothPermissions(): Array<Permissions> {
    return ['ohos.permission.ACCESS_BLUETOOTH'];
  }

  /// Handles one OpenHarmony Bluetooth command.
  private async ownerBluetooth(call: MethodCall): Promise<JsonStringPayload> {
    const command = this.mapString(call, 'command');
    const paramsJson = this.mapString(call, 'paramsJson');
    const params = JSON.parse(paramsJson) as JsonPayload;
    let value: Object;
    switch (command) {
      case 'request_permission':
        if (!canIUse('SystemCapability.Communication.Bluetooth.Core')) throw new Error('Bluetooth is unavailable on this device');
        await abilityAccessCtrl.createAtManager().requestPermissionsFromUser(this.context, this.bluetoothPermissions());
        if (!this.hasAllPermissions(this.bluetoothPermissions())) throw new Error('Bluetooth access was not authorized');
        this.installBluetoothMonitoring();
        value = 'ohos_bluetooth_permission_granted';
        break;
      case 'state':
        value = this.bluetoothState();
        break;
      case 'request_enable':
        bluetoothManager.enableBluetooth();
        value = 'ohos_bluetooth_enable_requested';
        break;
      case 'bonded_devices':
        value = this.bluetoothBondedDevices();
        break;
      case 'scan':
        value = await this.bluetoothScan(params);
        break;
      case 'classic_connect':
        value = await this.bluetoothClassicConnect(params);
        break;
      case 'classic_listen':
        value = await this.bluetoothClassicListen(params);
        break;
      case 'classic_accept':
        value = await this.bluetoothClassicAccept(params);
        break;
      case 'classic_send':
        value = this.bluetoothClassicSend(params);
        break;
      case 'classic_read':
        value = await this.bluetoothClassicRead(params);
        break;
      case 'classic_send_and_read':
        value = await this.bluetoothClassicSendAndRead(params);
        break;
      case 'close':
        value = this.bluetoothClose(params);
        break;
      case 'ble_connect':
        value = await this.bluetoothBleConnect(params);
        break;
      case 'ble_discover_services':
        value = await this.bluetoothBleDiscoverServices(params);
        break;
      case 'ble_read_characteristic':
        value = await this.bluetoothBleReadCharacteristic(params);
        break;
      case 'ble_write_characteristic':
        value = this.bluetoothBleWriteCharacteristic(params);
        break;
      case 'ble_write_and_read_characteristic':
        value = await this.bluetoothBleWriteAndReadCharacteristic(params);
        break;
      case 'ble_subscribe_characteristic':
        value = this.bluetoothBleSubscribeCharacteristic(params);
        break;
      case 'ble_read_notifications':
        value = this.bluetoothBleReadNotifications(params);
        break;
      default:
        throw new Error(`unsupported OpenHarmony Bluetooth command: ${command}`);
    }
    return {
      resultJson: JSON.stringify(value)
    };
  }

  /// Reads the current OpenHarmony Bluetooth state.
  private bluetoothState(): JsonPayload {
    const state = bluetoothManager.getState();
    const enabled = state === bluetoothManager.BluetoothState.STATE_ON ||
      state === bluetoothManager.BluetoothState.STATE_BLE_ON;
    return {
      supported: true,
      enabled: enabled,
      state: `${state}`
    };
  }

  /// Lists paired OpenHarmony Bluetooth devices.
  private bluetoothBondedDevices(): JsonPayload {
    const devices = bluetoothManager.getPairedDevices().map((address: string): JsonPayload => {
      return {
        name: bluetoothManager.getRemoteDeviceName(address),
        address: address,
        type: 'classic',
        bondState: 'bonded'
      };
    });
    return {
      devices: devices
    };
  }

  /// Scans OpenHarmony Bluetooth devices for the requested duration.
  private bluetoothScan(params: JsonPayload): Promise<JsonPayload> {
    const durationMs = this.objectNumber(params, 'durationMs');
    const includeBle = this.objectBool(params, 'includeBle');
    const devices = new Map<string, JsonPayload>();
    const classicCallback = (addresses: Array<string>): void => {
      addresses.forEach((address: string) => {
        devices.set(address, {
          name: bluetoothManager.getRemoteDeviceName(address),
          address: address,
          type: 'classic',
          bondState: 'unknown',
          source: 'classic',
          rssi: null
        });
      });
    };
    const bleCallback = (results: Array<bluetoothManager.ScanResult>): void => {
      results.forEach((entry: bluetoothManager.ScanResult) => {
        devices.set(entry.deviceId, {
          name: null,
          address: entry.deviceId,
          type: 'ble',
          bondState: 'unknown',
          source: 'ble',
          rssi: entry.rssi
        });
      });
    };
    bluetoothManager.on('bluetoothDeviceFind', classicCallback);
    bluetoothManager.startBluetoothDiscovery();
    if (includeBle) {
      bluetoothManager.BLE.on('BLEDeviceFind', bleCallback);
      bluetoothManager.BLE.startBLEScan([]);
    }
    return new Promise((resolve: (value: JsonPayload) => void) => {
      setTimeout(() => {
        bluetoothManager.stopBluetoothDiscovery();
        bluetoothManager.off('bluetoothDeviceFind', classicCallback);
        if (includeBle) {
          bluetoothManager.BLE.stopBLEScan();
          bluetoothManager.BLE.off('BLEDeviceFind', bleCallback);
        }
        resolve({
          devices: Array.from(devices.values()),
          durationMs: durationMs,
          includesBle: includeBle
        });
      }, durationMs);
    });
  }

  /// Connects to one classic Bluetooth SPP device.
  private async bluetoothClassicConnect(params: JsonPayload): Promise<JsonPayload> {
    const address = this.objectString(params, 'address');
    const uuid = this.objectString(params, 'uuid');
    const socket = await this.sppConnect(address, uuid);
    const sessionId = this.nextBluetoothSessionId('classic');
    this.registerClassicClientSession(sessionId, address, 'classic_client', socket);
    return {
      sessionId: sessionId,
      address: address,
      mode: 'classic_client'
    };
  }

  /// Starts one classic Bluetooth SPP listening socket.
  private async bluetoothClassicListen(params: JsonPayload): Promise<JsonPayload> {
    const name = this.objectString(params, 'name');
    const uuid = this.objectString(params, 'uuid');
    const serverSocket = await this.sppListen(name, uuid);
    const sessionId = this.nextBluetoothSessionId('classic-listener');
    this.classicBluetoothSessions.set(sessionId, {
      address: name,
      mode: 'classic_listener',
      clientSocket: null,
      serverSocket: serverSocket,
      readQueue: [],
      readCallback: null
    });
    return {
      sessionId: sessionId,
      address: name,
      mode: 'classic_listener'
    };
  }

  /// Accepts one incoming classic Bluetooth SPP client.
  private async bluetoothClassicAccept(params: JsonPayload): Promise<JsonPayload> {
    const listenerSessionId = this.objectString(params, 'listenerSessionId');
    const timeoutMs = this.objectNumber(params, 'timeoutMs');
    const listener = this.requireClassicSession(listenerSessionId);
    if (listener.serverSocket === null) {
      throw new Error(`OpenHarmony Bluetooth session is not a listener: ${listenerSessionId}`);
    }
    const socket = await this.sppAccept(listener.serverSocket, timeoutMs);
    const sessionId = this.nextBluetoothSessionId('classic');
    this.registerClassicClientSession(sessionId, listener.address, 'classic_server_client', socket);
    return {
      sessionId: sessionId,
      address: listener.address,
      mode: 'classic_server_client'
    };
  }

  /// Writes bytes to one classic Bluetooth SPP session.
  private bluetoothClassicSend(params: JsonPayload): JsonPayload {
    const sessionId = this.objectString(params, 'sessionId');
    const session = this.requireClassicClientSession(sessionId);
    const payload = this.bluetoothPayload(params);
    bluetoothManager.sppWrite(session.clientSocket as number, payload);
    return {
      sessionId: sessionId,
      bytesWritten: payload.byteLength
    };
  }

  /// Reads bytes from one classic Bluetooth SPP session.
  private async bluetoothClassicRead(params: JsonPayload): Promise<JsonPayload> {
    const sessionId = this.objectString(params, 'sessionId');
    const maxBytes = this.objectNumber(params, 'maxBytes');
    const timeoutMs = this.objectNumber(params, 'timeoutMs');
    const session = this.requireClassicClientSession(sessionId);
    const data = await this.readClassicSession(session, maxBytes, timeoutMs);
    return this.bluetoothReadData(sessionId, data);
  }

  /// Writes and then reads one classic Bluetooth SPP session.
  private async bluetoothClassicSendAndRead(params: JsonPayload): Promise<JsonPayload> {
    this.bluetoothClassicSend(params);
    return this.bluetoothClassicRead(params);
  }

  /// Closes one classic or BLE Bluetooth session.
  private bluetoothClose(params: JsonPayload): string {
    const sessionId = this.objectString(params, 'sessionId');
    const classic = this.classicBluetoothSessions.get(sessionId);
    if (classic !== undefined) {
      if (classic.clientSocket !== null) {
        if (classic.readCallback !== null) {
          bluetoothManager.off('sppRead', classic.clientSocket, classic.readCallback);
        }
        bluetoothManager.sppCloseClientSocket(classic.clientSocket);
      }
      if (classic.serverSocket !== null) {
        bluetoothManager.sppCloseServerSocket(classic.serverSocket);
      }
      this.classicBluetoothSessions.delete(sessionId);
      return 'ohos_bluetooth_session_closed';
    }
    const ble = this.bleBluetoothSessions.get(sessionId);
    if (ble !== undefined) {
      if (ble.notifyCallback !== null) {
        ble.client.off('BLECharacteristicChange', ble.notifyCallback);
      }
      ble.client.disconnect();
      ble.client.close();
      this.bleBluetoothSessions.delete(sessionId);
      return 'ohos_bluetooth_session_closed';
    }
    throw new Error(`OpenHarmony Bluetooth session is unknown: ${sessionId}`);
  }

  /// Connects to one BLE device.
  private async bluetoothBleConnect(params: JsonPayload): Promise<JsonPayload> {
    const address = this.objectString(params, 'address');
    const client = bluetoothManager.BLE.createGattClientDevice(address);
    await this.waitBleConnect(client, address);
    const sessionId = this.nextBluetoothSessionId('ble');
    this.bleBluetoothSessions.set(sessionId, {
      address: address,
      client: client,
      notifications: [],
      notifyCallback: null
    });
    return {
      sessionId: sessionId,
      address: address,
      mode: 'ble_client'
    };
  }

  /// Discovers BLE services for one connected session.
  private async bluetoothBleDiscoverServices(params: JsonPayload): Promise<JsonPayload> {
    const sessionId = this.objectString(params, 'sessionId');
    const session = this.requireBleSession(sessionId);
    const services = await session.client.getServices();
    return {
      sessionId: sessionId,
      services: services.map((service: bluetoothManager.GattService): BleServicePayload => {
        return {
          uuid: service.serviceUuid,
          characteristics: service.characteristics.map(
            (characteristic: bluetoothManager.BLECharacteristic): BleCharacteristicPayload => {
              return {
                uuid: characteristic.characteristicUuid,
                properties: [] as Array<string>
              };
            }
          )
        };
      })
    };
  }

  /// Reads one BLE characteristic.
  private async bluetoothBleReadCharacteristic(params: JsonPayload): Promise<JsonPayload> {
    const sessionId = this.objectString(params, 'sessionId');
    const serviceUuid = this.objectString(params, 'serviceUuid');
    const characteristicUuid = this.objectString(params, 'characteristicUuid');
    const session = this.requireBleSession(sessionId);
    const characteristic = await session.client.readCharacteristicValue({
      serviceUuid: serviceUuid,
      characteristicUuid: characteristicUuid,
      characteristicValue: new ArrayBuffer(0),
      descriptors: []
    });
    return this.bluetoothReadData(sessionId, characteristic.characteristicValue);
  }

  /// Writes one BLE characteristic.
  private bluetoothBleWriteCharacteristic(params: JsonPayload): JsonPayload {
    const sessionId = this.objectString(params, 'sessionId');
    const serviceUuid = this.objectString(params, 'serviceUuid');
    const characteristicUuid = this.objectString(params, 'characteristicUuid');
    const session = this.requireBleSession(sessionId);
    const payload = this.bluetoothPayload(params);
    session.client.writeCharacteristicValue({
      serviceUuid: serviceUuid,
      characteristicUuid: characteristicUuid,
      characteristicValue: payload,
      descriptors: []
    });
    return {
      sessionId: sessionId,
      bytesWritten: payload.byteLength
    };
  }

  /// Writes one BLE characteristic and reads another characteristic.
  private async bluetoothBleWriteAndReadCharacteristic(params: JsonPayload): Promise<JsonPayload> {
    const sessionId = this.objectString(params, 'sessionId');
    const session = this.requireBleSession(sessionId);
    const payload = this.bluetoothPayload(params);
    session.client.writeCharacteristicValue({
      serviceUuid: this.objectString(params, 'writeServiceUuid'),
      characteristicUuid: this.objectString(params, 'writeCharacteristicUuid'),
      characteristicValue: payload,
      descriptors: []
    });
    const readCharacteristic = await session.client.readCharacteristicValue({
      serviceUuid: this.objectString(params, 'readServiceUuid'),
      characteristicUuid: this.objectString(params, 'readCharacteristicUuid'),
      characteristicValue: new ArrayBuffer(0),
      descriptors: []
    });
    return this.bluetoothReadData(sessionId, readCharacteristic.characteristicValue);
  }

  /// Enables or disables notifications for one BLE characteristic.
  private bluetoothBleSubscribeCharacteristic(params: JsonPayload): JsonPayload {
    const sessionId = this.objectString(params, 'sessionId');
    const serviceUuid = this.objectString(params, 'serviceUuid');
    const characteristicUuid = this.objectString(params, 'characteristicUuid');
    const enable = this.objectBool(params, 'enable');
    const session = this.requireBleSession(sessionId);
    if (enable && session.notifyCallback === null) {
      session.notifyCallback = (characteristic: bluetoothManager.BLECharacteristic): void => {
        const data = characteristic.characteristicValue;
        session.notifications.push({
          characteristicUuid: characteristic.characteristicUuid,
          bytesRead: data.byteLength,
          text: this.arrayBufferToUtf8(data),
          dataBase64: this.arrayBufferToBase64(data),
          timestamp: Date.now()
        });
      };
      session.client.on('BLECharacteristicChange', session.notifyCallback);
    }
    session.client.setNotifyCharacteristicChanged({
      serviceUuid: serviceUuid,
      characteristicUuid: characteristicUuid,
      characteristicValue: new ArrayBuffer(0),
      descriptors: []
    }, enable);
    return {
      sessionId: sessionId,
      bytesWritten: 0
    };
  }

  /// Reads buffered BLE characteristic notifications.
  private bluetoothBleReadNotifications(params: JsonPayload): JsonPayload {
    const sessionId = this.objectString(params, 'sessionId');
    const limit = Math.max(0, this.objectNumber(params, 'limit'));
    const session = this.requireBleSession(sessionId);
    const notifications = session.notifications.splice(0, limit);
    return {
      sessionId: sessionId,
      notifications: notifications
    };
  }

  /// Connects one SPP client socket.
  private sppConnect(address: string, uuid: string): Promise<number> {
    return new Promise((resolve: (value: number) => void, reject: (error: Error) => void) => {
      bluetoothManager.sppConnect(address, {
        uuid: uuid,
        secure: true,
        type: bluetoothManager.SppType.SPP_RFCOMM
      }, (error: Error, socket: number) => {
        if (error) {
          reject(error);
          return;
        }
        resolve(socket);
      });
    });
  }

  /// Opens one SPP listening socket.
  private sppListen(name: string, uuid: string): Promise<number> {
    return new Promise((resolve: (value: number) => void, reject: (error: Error) => void) => {
      bluetoothManager.sppListen(name, {
        uuid: uuid,
        secure: true,
        type: bluetoothManager.SppType.SPP_RFCOMM
      }, (error: Error, socket: number) => {
        if (error) {
          reject(error);
          return;
        }
        resolve(socket);
      });
    });
  }

  /// Accepts one SPP client socket with a timeout.
  private sppAccept(serverSocket: number, timeoutMs: number): Promise<number> {
    return new Promise((resolve: (value: number) => void, reject: (error: Error) => void) => {
      const timer = setTimeout(() => {
        reject(new Error(`OpenHarmony Bluetooth SPP accept timed out after ${timeoutMs}ms`));
      }, timeoutMs);
      bluetoothManager.sppAccept(serverSocket, (error: Error, socket: number) => {
        clearTimeout(timer);
        if (error) {
          reject(error);
          return;
        }
        resolve(socket);
      });
    });
  }

  /// Waits for one BLE connection state change.
  private waitBleConnect(client: bluetoothManager.GattClientDevice, address: string): Promise<void> {
    return new Promise((resolve: () => void, reject: (error: Error) => void) => {
      let timer = -1;
      const callback = (state: bluetoothManager.BLEConnectChangedState): void => {
        if (state.deviceId !== address) {
          return;
        }
        if (state.state === bluetoothManager.ProfileConnectionState.STATE_CONNECTED) {
          clearTimeout(timer);
          client.off('BLEConnectionStateChange', callback);
          resolve();
        }
        if (state.state === bluetoothManager.ProfileConnectionState.STATE_DISCONNECTED) {
          clearTimeout(timer);
          client.off('BLEConnectionStateChange', callback);
          reject(new Error(`OpenHarmony BLE disconnected during connect: ${address}`));
        }
      };
      timer = setTimeout(() => {
        client.off('BLEConnectionStateChange', callback);
        reject(new Error(`OpenHarmony BLE connect timed out: ${address}`));
      }, 15000);
      client.on('BLEConnectionStateChange', callback);
      client.connect();
    });
  }

  /// Registers one classic SPP client session.
  private registerClassicClientSession(sessionId: string, address: string, mode: string, socket: number): void {
    const session: ClassicBluetoothSession = {
      address: address,
      mode: mode,
      clientSocket: socket,
      serverSocket: null,
      readQueue: [],
      readCallback: null
    };
    session.readCallback = (data: ArrayBuffer): void => {
      session.readQueue.push(data);
    };
    bluetoothManager.on('sppRead', socket, session.readCallback);
    this.classicBluetoothSessions.set(sessionId, session);
  }

  /// Reads one queued SPP payload or waits for the next payload.
  private readClassicSession(session: ClassicBluetoothSession, maxBytes: number, timeoutMs: number): Promise<ArrayBuffer> {
    if (session.readQueue.length > 0) {
      const data = session.readQueue.shift() as ArrayBuffer;
      return Promise.resolve(this.sliceArrayBuffer(data, maxBytes));
    }
    return new Promise((resolve: (value: ArrayBuffer) => void, reject: (error: Error) => void) => {
      const socket = session.clientSocket as number;
      let timer = -1;
      const callback = (data: ArrayBuffer): void => {
        clearTimeout(timer);
        bluetoothManager.off('sppRead', socket, callback);
        if (session.readCallback !== null) {
          bluetoothManager.on('sppRead', socket, session.readCallback);
        }
        resolve(this.sliceArrayBuffer(data, maxBytes));
      };
      timer = setTimeout(() => {
        bluetoothManager.off('sppRead', socket, callback);
        if (session.readCallback !== null) {
          bluetoothManager.on('sppRead', socket, session.readCallback);
        }
        reject(new Error(`OpenHarmony Bluetooth read timed out after ${timeoutMs}ms`));
      }, timeoutMs);
      if (session.readCallback !== null) {
        bluetoothManager.off('sppRead', socket, session.readCallback);
      }
      bluetoothManager.on('sppRead', socket, callback);
    });
  }

  /// Returns one classic Bluetooth session.
  private requireClassicSession(sessionId: string): ClassicBluetoothSession {
    const session = this.classicBluetoothSessions.get(sessionId);
    if (session === undefined) {
      throw new Error(`OpenHarmony classic Bluetooth session is unknown: ${sessionId}`);
    }
    return session;
  }

  /// Returns one classic Bluetooth client session.
  private requireClassicClientSession(sessionId: string): ClassicBluetoothSession {
    const session = this.requireClassicSession(sessionId);
    if (session.clientSocket === null) {
      throw new Error(`OpenHarmony classic Bluetooth session has no client socket: ${sessionId}`);
    }
    return session;
  }

  /// Returns one BLE session.
  private requireBleSession(sessionId: string): BleBluetoothSession {
    const session = this.bleBluetoothSessions.get(sessionId);
    if (session === undefined) {
      throw new Error(`OpenHarmony BLE session is unknown: ${sessionId}`);
    }
    return session;
  }

  /// Builds one Bluetooth read result.
  private bluetoothReadData(sessionId: string, data: ArrayBuffer): JsonPayload {
    return {
      sessionId: sessionId,
      bytesRead: data.byteLength,
      text: this.arrayBufferToUtf8(data),
      dataBase64: this.arrayBufferToBase64(data)
    };
  }

  /// Builds one ArrayBuffer payload from text or base64 bytes.
  private bluetoothPayload(params: JsonPayload): ArrayBuffer {
    const text = this.objectOptionalString(params, 'text');
    const dataBase64 = this.objectOptionalString(params, 'dataBase64');
    if (text !== null) {
      return this.utf8ToArrayBuffer(text);
    }
    if (dataBase64 !== null) {
      const bytes = new util.Base64Helper().decodeSync(dataBase64);
      return bytes.buffer;
    }
    throw new Error('Bluetooth payload requires text or dataBase64');
  }

  /// Returns the next Bluetooth session id.
  private nextBluetoothSessionId(prefix: string): string {
    const value = `${prefix}-${this.bluetoothSessionSeq}`;
    this.bluetoothSessionSeq += 1;
    return value;
  }

  /// Encodes UTF-8 text as an ArrayBuffer.
  private utf8ToArrayBuffer(text: string): ArrayBuffer {
    return new util.TextEncoder('utf-8').encodeInto(text).buffer;
  }

  /// Decodes an ArrayBuffer as UTF-8 text.
  private arrayBufferToUtf8(data: ArrayBuffer): string {
    return new util.TextDecoder('utf-8').decode(new Uint8Array(data));
  }

  /// Encodes an ArrayBuffer as base64 text.
  private arrayBufferToBase64(data: ArrayBuffer): string {
    return new util.Base64Helper().encodeToStringSync(new Uint8Array(data));
  }

  /// Slices an ArrayBuffer to the requested byte count.
  private sliceArrayBuffer(data: ArrayBuffer, maxBytes: number): ArrayBuffer {
    const count = Math.min(Math.max(0, maxBytes), data.byteLength);
    return new Uint8Array(data).slice(0, count).buffer;
  }

  /// Opens one readable file through the OpenHarmony ability resolver.
  private async ownerFileOpen(call: MethodCall): Promise<FileOperationResponse> {
    const path = this.mapString(call, 'path');
    this.requireAccessibleFile(path);
    await this.context.startAbility({
      action: 'ohos.want.action.viewData',
      uri: fileUri.getUriFromPath(path),
      type: this.fileType(path),
      flags: wantConstant.Flags.FLAG_AUTH_READ_URI_PERMISSION
    } as Want);
    return this.fileOperationSuccess();
  }

  /// Shares one readable file through the HarmonyOS system share panel.
  private async ownerFileShare(call: MethodCall): Promise<FileOperationResponse> {
    const path = this.mapString(call, 'path');
    const title = this.mapString(call, 'title');
    this.requireAccessibleFile(path);
    const record: systemShare.SharedRecord = {
      utd: this.fileType(path),
      uri: fileUri.getUriFromPath(path),
      title: title
    };
    const controller = new systemShare.ShareController(new systemShare.SharedData(record));
    await controller.show(this.context, {
      selectionMode: systemShare.SelectionMode.SINGLE,
      previewMode: systemShare.SharePreviewMode.DETAIL
    });
    return this.fileOperationSuccess();
  }

  /// Classifies file suffixes with system UTDs and represents extensionless files as files.
  private fileType(path: string): string {
    const fileName = path.substring(path.lastIndexOf('/') + 1);
    const extensionIndex = fileName.lastIndexOf('.');
    if (extensionIndex <= 0 || extensionIndex === fileName.length - 1) {
      return uniformTypeDescriptor.UniformDataType.FILE;
    }
    const extension = fileName.substring(extensionIndex).toLowerCase();
    return uniformTypeDescriptor.getUniformDataTypeByFilenameExtension(extension);
  }

  /// Requires that one file path is accessible to the OpenHarmony app.
  private requireAccessibleFile(path: string): void {
    if (!fs.accessSync(path)) {
      throw new Error(`File is not accessible: ${path}`);
    }
  }

  /// Builds a successful file-operation response for Dart.
  private fileOperationSuccess(): FileOperationResponse {
    return {
      success: true,
      error: null
    };
  }

  /// Builds a failed file-operation response for Dart.
  private fileOperationError(error: Object): FileOperationResponse {
    return {
      success: false,
      error: `${error}`
    };
  }

  /// Reads one required string argument.
  private requiredStringArg(call: MethodCall, method: string): string {
    const value: Object | null = call.args as Object | null;
    if (typeof value !== 'string' || value.length === 0) {
      throw new Error(`${method} expects a non-empty string`);
    }
    return value;
  }

  /// Reads one required numeric argument.
  private requiredNumberArg(call: MethodCall, method: string): number {
    const value: Object | null = call.args as Object | null;
    if (typeof value !== 'number') {
      throw new Error(`${method} expects a number`);
    }
    return value;
  }

  /// Reads one required string value from a map argument.
  private mapString(call: MethodCall, key: string): string {
    const value = call.argument(key) as string | null;
    if (typeof value !== 'string' || value.length === 0) {
      throw new Error(`${key} is required`);
    }
    return value;
  }

  /// Reads one optional string value from a map argument.
  private mapOptionalString(call: MethodCall, key: string): string | null {
    const value = call.argument(key) as string | null;
    if (typeof value !== 'string' || value.length === 0) {
      return null;
    }
    return value;
  }

  /// Reads one required numeric value from a map argument.
  private mapNumber(call: MethodCall, key: string): number {
    const value = call.argument(key) as number | null;
    if (typeof value !== 'number') {
      throw new Error(`${key} is required`);
    }
    return value;
  }

  /// Reads one required boolean value from a map argument.
  private mapBool(call: MethodCall, key: string): boolean {
    const value = call.argument(key) as boolean | null;
    if (typeof value !== 'boolean') {
      throw new Error(`${key} is required`);
    }
    return value;
  }

  /// Reads one required number from an object map.
  private objectNumber(values: JsonPayload, key: string): number {
    const value = this.objectValue(values, key);
    if (typeof value !== 'number') {
      throw new Error(`${key} is required`);
    }
    return value;
  }

  /// Reads one required boolean from an object map.
  private objectBool(values: JsonPayload, key: string): boolean {
    const value = this.objectValue(values, key);
    if (typeof value !== 'boolean') {
      throw new Error(`${key} is required`);
    }
    return value;
  }

  /// Reads one required string from an object map.
  private objectString(values: JsonPayload, key: string): string {
    const value = this.objectValue(values, key);
    if (typeof value !== 'string' || value.length === 0) {
      throw new Error(`${key} is required`);
    }
    return value;
  }

  /// Reads one optional string from an object map.
  private objectOptionalString(values: JsonPayload, key: string): string | null {
    const value = this.objectValue(values, key);
    if (typeof value !== 'string' || value.length === 0) {
      return null;
    }
    return value;
  }

  /// Reads one known field from a JSON payload.
  private objectValue(values: JsonPayload, key: string): Object | null {
    switch (key) {
      case 'message':
        return values.message ?? null;
      case 'title':
        return values.title ?? null;
      case 'namespace':
        return values.namespace ?? null;
      case 'setting':
        return values.setting ?? null;
      case 'value':
        return values.value ?? null;
      case 'path':
        return values.path ?? null;
      case 'packageName':
        return values.packageName ?? null;
      case 'includeSystemApps':
        return values.includeSystemApps ?? null;
      case 'limit':
        return values.limit ?? null;
      case 'includeOngoing':
        return values.includeOngoing ?? null;
      case 'sinceHours':
        return values.sinceHours ?? null;
      case 'timeout':
        return values.timeout ?? null;
      case 'highAccuracy':
        return values.highAccuracy ?? null;
      case 'includeAddress':
        return values.includeAddress ?? null;
      case 'durationMs':
        return values.durationMs ?? null;
      case 'includeBle':
        return values.includeBle ?? null;
      case 'address':
        return values.address ?? null;
      case 'uuid':
        return values.uuid ?? null;
      case 'name':
        return values.name ?? null;
      case 'listenerSessionId':
        return values.listenerSessionId ?? null;
      case 'sessionId':
        return values.sessionId ?? null;
      case 'maxBytes':
        return values.maxBytes ?? null;
      case 'serviceUuid':
        return values.serviceUuid ?? null;
      case 'characteristicUuid':
        return values.characteristicUuid ?? null;
      case 'enable':
        return values.enable ?? null;
      case 'text':
        return values.text ?? null;
      case 'dataBase64':
        return values.dataBase64 ?? null;
      case 'writeServiceUuid':
        return values.writeServiceUuid ?? null;
      case 'writeCharacteristicUuid':
        return values.writeCharacteristicUuid ?? null;
      case 'readServiceUuid':
        return values.readServiceUuid ?? null;
      case 'readCharacteristicUuid':
        return values.readCharacteristicUuid ?? null;
      default:
        throw new Error(`Unsupported OpenHarmony JSON payload field: ${key}`);
    }
  }

  /// Validates one OpenHarmony storage root path.
  private requiredRoot(path: string | null, label: string): string {
    if (typeof path !== 'string' || path.trim().length === 0) {
      throw new Error(`${label} is required`);
    }
    const value = path.trim();
    if (!value.startsWith('/')) {
      throw new Error(`${label} must be an absolute OpenHarmony path`);
    }
    return value;
  }
}
