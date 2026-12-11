// Copyright (c) 2023 Hunan OpenValley Digital Industry Development Co., Ltd.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE_ODID file.

import picker from '@ohos.file.picker';
import fileUri from '@ohos.file.fileuri';
import uniformTypeDescriptor from '@ohos.data.uniformTypeDescriptor';
import common from '@ohos.app.ability.common';
import { FileTypes } from './GeneratedFileSelectorApi';

/// Combines explicit extensions and system-registered MIME suffixes for picker filtering.
export function pickerFileSuffixes(allowedTypes: FileTypes): Array<string> {
  if (allowedTypes.mimeTypes.some((value: string): boolean => value.toLowerCase() === '*/*')) return [];
  const suffixes = new Set<string>();
  for (const extension of allowedTypes.extensions) {
    suffixes.add(extension.startsWith('.') ? extension : `.${extension}`);
  }
  for (const input of allowedTypes.mimeTypes) {
    const mime = input.toLowerCase();
    const wildcard = mime.endsWith('/*');
    const ids = wildcard
      ? Object.values(uniformTypeDescriptor.UniformDataType)
      : uniformTypeDescriptor.getUniformDataTypesByMIMEType(mime);
    let matched = false;
    for (const id of ids) {
      const descriptor = uniformTypeDescriptor.getTypeDescriptor(id);
      if (descriptor == null || !descriptor.mimeTypes.some((value: string): boolean => wildcard
        ? value.toLowerCase().startsWith(mime.slice(0, -1)) : value.toLowerCase() === mime)) continue;
      for (const extension of descriptor.filenameExtensions) {
        if (extension.length === 0) continue;
        suffixes.add(extension.startsWith('.') ? extension : `.${extension}`);
        matched = true;
      }
    }
    if (!matched) throw new Error(`OpenHarmony cannot filter MIME type: ${input}`);
  }
  return Array.from(suffixes);
}

/// Opens the document picker and validates wildcard selections against registered suffixes.
export async function filePicker(context: common.UIAbilityContext, initialDirectory: string | null,
  allowedTypes: FileTypes, selectorNumber?: number): Promise<Array<string>> {
  const options = new picker.DocumentSelectOptions();
  if (initialDirectory != null) options.defaultFilePathUri = new fileUri.FileUri(initialDirectory).toString();
  if (selectorNumber != undefined) options.maxSelectNumber = selectorNumber;
  const suffixes = pickerFileSuffixes(allowedTypes);
  const wildcard = suffixes.length > 0 &&
    allowedTypes.mimeTypes.some((value: string): boolean => value.endsWith('/*'));
  if (!wildcard && suffixes.length > 100) throw new Error('OpenHarmony supports at most 100 picker suffixes');
  if (!wildcard && suffixes.length > 0) options.fileSuffixFilters = [suffixes.join(',')];
  const selected = await new picker.DocumentViewPicker(context).select(options);
  if (wildcard) {
    for (const uri of selected) {
      const name = new fileUri.FileUri(uri).name.toLowerCase();
      if (!suffixes.some((suffix: string): boolean => name.endsWith(suffix.toLowerCase()))) {
        throw new Error('Selected file does not match the requested file types');
      }
    }
  }
  return selected;
}
