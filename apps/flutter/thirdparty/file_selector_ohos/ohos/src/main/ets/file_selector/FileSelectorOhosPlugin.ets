// Copyright (c) 2023 Hunan OpenValley Digital Industry Development Co., Ltd.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE_ODID file.
// Based on FileSelectorAndroidPlugin.java originally written by
// Copyright 2013 The Flutter Authors.

import AbilityAware from '@ohos/flutter_ohos/src/main/ets/embedding/engine/plugins/ability/AbilityAware';
import {
  AbilityPluginBinding
} from '@ohos/flutter_ohos/src/main/ets/embedding/engine/plugins/ability/AbilityPluginBinding';
import {
  FlutterPlugin,
  FlutterPluginBinding
} from '@ohos/flutter_ohos/src/main/ets/embedding/engine/plugins/FlutterPlugin';
import { FileSelectorApiImpl } from './FileSelectorApiImpl'
import common from '@ohos.app.ability.common';
import { restoreFolderGrants as restoreStoredFolderGrants } from './OhosFolderGrantStore';

const TAG = "FileSelectorOhosPlugin"

export default class FileSelectorOhosPlugin implements FlutterPlugin, AbilityAware {
  private static folderGrantRestores: Map<string, Promise<void>> = new Map<string, Promise<void>>();

  private pluginBinding: FlutterPluginBinding | null = null;
  private fileSelectorApi: FileSelectorApiImpl | null = null;
  private folderGrantsReady: Promise<void> = Promise.resolve();

  /// Restores persisted system folder grants once for the current application storage.
  static restoreFolderGrants(context: common.UIAbilityContext): Promise<void> {
    const existing = FileSelectorOhosPlugin.folderGrantRestores.get(context.filesDir);
    if (existing !== undefined) return existing;
    const pending = restoreStoredFolderGrants(context).catch((error: Object): never => {
      FileSelectorOhosPlugin.folderGrantRestores.delete(context.filesDir);
      throw error as Error;
    });
    FileSelectorOhosPlugin.folderGrantRestores.set(context.filesDir, pending);
    return pending;
  }

  getUniqueClassName(): string {
    return "FileSelectorOhosPlugin"
  }

  onAttachedToAbility(binding: AbilityPluginBinding): void {
    this.folderGrantsReady = FileSelectorOhosPlugin.restoreFolderGrants(binding.getAbility().context);
    this.fileSelectorApi = new FileSelectorApiImpl(binding, this.folderGrantsReady);
    if (this.pluginBinding != null) {
      this.fileSelectorApi.setup(this.pluginBinding.getBinaryMessenger(), binding);
    }
  }

  /// Releases document input handles and channel registrations when the owning ability is detached.
  onDetachedFromAbility(): void {
    this.fileSelectorApi?.closeChannels();
    this.fileSelectorApi = null;
  }

  onAttachedToEngine(binding: FlutterPluginBinding): void {
    console.debug(TAG, 'onAttachedToEngine file selector  ')
    this.pluginBinding = binding;
    if (this.fileSelectorApi != null) {
      this.fileSelectorApi.setup(binding.getBinaryMessenger(), this.fileSelectorApi.binding);
    }
  }

  /// Releases document input handles and channel registrations when the Flutter engine is detached.
  onDetachedFromEngine(binding: FlutterPluginBinding): void {
    this.fileSelectorApi?.closeChannels();
    this.pluginBinding = null;
  }
}
