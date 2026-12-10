// Copyright (c) 2023 Hunan OpenValley Digital Industry Development Co., Ltd.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE_ODID file.

import picker from '@ohos.file.picker';
import common from '@ohos.app.ability.common';
import { FileTypes } from './GeneratedFileSelectorApi';

/// Opens the OpenHarmony document picker with the requested file extensions.
export function filePicker(context: common.UIAbilityContext, initialDirectory: string | null,
  allowedTypes: FileTypes, selectorNumber?: number): Promise<Array<string>> {
  const options = new picker.DocumentSelectOptions();
  if (initialDirectory != null) options.defaultFilePathUri = initialDirectory;
  if (selectorNumber != undefined) options.maxSelectNumber = selectorNumber;
  if (allowedTypes.extensions.length > 0) {
    options.fileSuffixFilters = allowedTypes.extensions.map((extension: string): string => `.${extension}`);
  }
  return new picker.DocumentViewPicker(context).select(options);
}
