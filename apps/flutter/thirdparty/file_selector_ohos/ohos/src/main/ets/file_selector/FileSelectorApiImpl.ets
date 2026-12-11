// Copyright (c) 2023 Hunan OpenValley Digital Industry Development Co., Ltd.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE_ODID file.
// Based on FileSelectorApiImpl.java originally written by
// Copyright 2013 The Flutter Authors.

import fs from '@ohos.file.fs';
import fileUri from '@ohos.file.fileuri';
import picker from '@ohos.file.picker';
import Log from '@ohos/flutter_ohos/src/main/ets/util/Log';
import { Result, FileTypes, FileResponse, FileSelectorApiCodec } from './GeneratedFileSelectorApi'
import { BinaryMessenger } from '@ohos/flutter_ohos/src/main/ets/plugin/common/BinaryMessenger';
import MessageCodec from '@ohos/flutter_ohos/src/main/ets/plugin/common/MessageCodec';
import BasicMessageChannel, { Reply } from '@ohos/flutter_ohos/src/main/ets/plugin/common/BasicMessageChannel';
import MethodChannel, { MethodResult } from '@ohos/flutter_ohos/src/main/ets/plugin/common/MethodChannel';
import MethodCall from '@ohos/flutter_ohos/src/main/ets/plugin/common/MethodCall';
import { AbilityPluginBinding } from '@ohos/flutter_ohos/src/main/ets/embedding/engine/plugins/ability/AbilityPluginBinding';
import { BusinessError } from '@kit.BasicServicesKit';
import { filePicker, pickerFileSuffixes } from './FIleSelectorUtil'
import { pickSandboxDirectory } from './OhosDirectoryPicker';

const TAG = "FileSelectorApiImpl";
const MIME_TYPE = "*/*";
export class FileSelectorApiImpl {

  binding: AbilityPluginBinding;
  private saveChannel: MethodChannel | null = null;
  private inputChannel: MethodChannel | null = null;
  private directoryChannel: BasicMessageChannel<ESObject> | null = null;
  private cancelDirectory: (() => void) | null = null;
  private inputs: Map<string, DocumentInput> = new Map<string, DocumentInput>();
  private nextInputId: number = 0;
  private inputOperations: Promise<void> = Promise.resolve();
  private detached: boolean = false;

  constructor(binding: AbilityPluginBinding) {
    this.binding = binding;
  }

  /// Selects one file while preserving cancellation and native failure separately.
  async openFileWithExtensions(initialDirectory: string | null, allowedTypes: FileTypes,
    result: Result<FileResponse | null>): Promise<void> {
    try {
      const files = await filePicker(this.binding.getAbility().context, initialDirectory, allowedTypes, 1);
      result.success(files.length == 0 ? null : await FileSelectorApiImpl.toFileResponse(files[0], MIME_TYPE));
    } catch (error) {
      result.error(error as Error);
    }
  }

  /// Selects files and returns an empty list when the user cancels.
  async openFilesWithExtensions(initialDirectory: string | null, allowedTypes: FileTypes,
    result: Result<Array<FileResponse>>): Promise<void> {
    try {
      const files = await filePicker(this.binding.getAbility().context, initialDirectory, allowedTypes);
      result.success(await FileSelectorApiImpl.toFileListResponse(files, MIME_TYPE));
    } catch (error) {
      result.error(error as Error);
    }
  }

  /// Opens the system save dialog and returns the selected writable document URI.
  async getSavePath(
    initialDirectory: string | null,
    suggestedName: string | null,
    allowedTypes: FileTypes,
    result: Result<ESObject>,
  ): Promise<void> {
    try {
      const options = new picker.DocumentSaveOptions();
      if (initialDirectory != null) options.defaultFilePathUri = new fileUri.FileUri(initialDirectory).toString();
      if (suggestedName != null) options.newFileNames = [suggestedName];
      const suffixes = pickerFileSuffixes(allowedTypes);
      if (suffixes.length > 100) throw new Error('OpenHarmony supports at most 100 save suffix choices');
      if (suffixes.length > 0) options.fileSuffixChoices = suffixes;
      const pickerResult = await new picker.DocumentViewPicker(this.binding.getAbility().context).save(options);
      result.success(pickerResult.length == 0 ? null : pickerResult[0]);
    } catch (error) {
      result.error(error as Error);
    }
  }

  /// Opens the sandbox directory browser and reports the real writable POSIX path.
  getDirectoryPath(initialDirectory: string | null, result: Result<string | null>): void {
    if (this.cancelDirectory !== null) {
      result.error(new Error('A directory picker is already open'));
      return;
    }
    const complete = (path: string | null): void => {
      this.cancelDirectory = null;
      result.success(path);
    };
    try {
      this.cancelDirectory = pickSandboxDirectory(this.binding.getAbility().context, initialDirectory, complete,
        (error: Error): void => {
          this.cancelDirectory = null;
          result.error(error);
        });
    } catch (error) {
      this.cancelDirectory = null;
      result.error(error as Error);
    }
  }

  /// Releases both channels and every input descriptor when registration is detached.
  closeChannels(): void {
    this.cancelDirectory?.();
    this.directoryChannel?.setMessageHandler(null);
    this.directoryChannel = null;
    this.saveChannel?.setMethodCallHandler(null);
    this.saveChannel = null;
    this.detached = true;
    this.inputChannel?.setMethodCallHandler(null);
    this.inputChannel = null;
    // Drain any read already in flight before closing its descriptor.
    this.inputOperations = this.inputOperations.then(async (): Promise<void> => {
      for (const input of this.inputs.values()) {
        try {
          await fs.close(input.file);
        } catch (error) {
          Log.e(TAG, 'Failed to close document input: ' + String(error));
        }
      }
      this.inputs.clear();
    });
  }

  /// Performs a native file copy with opened document handles and deterministic resource release.
  private async copyFileReference(call: MethodCall, result: MethodResult): Promise<void> {
    const argumentsMap = call.args as Map<string, string>;
    const sourcePath = argumentsMap.get('sourcePath');
    const destinationUri = argumentsMap.get('destinationUri');
    if (typeof sourcePath != 'string' || sourcePath.length == 0 ||
        typeof destinationUri != 'string' || destinationUri.length == 0) {
      result.error('INVALID_SAVE_ARGS', 'sourcePath and destinationUri are required', null);
      return;
    }
    try {
      const source = await fs.open(sourcePath, fs.OpenMode.READ_ONLY);
      try {
        const destination = await fs.open(destinationUri, fs.OpenMode.READ_WRITE | fs.OpenMode.CREATE | fs.OpenMode.TRUNC);
        try {
          if (call.method == 'copyFileFromPathWithProgress') {
            const total = (await fs.stat(source.fd)).size;
            let completed = 0;
            let lastReport = 0;
            this.reportSaveProgress(completed, total);
            const buffer = new ArrayBuffer(65536);
            while (completed < total) {
              const count = Math.min(buffer.byteLength, total - completed);
              const read = await fs.read(source.fd, buffer, { offset: completed, length: count });
              if (read != count) throw new Error('Truncated document copy source');
              const written = await fs.write(destination.fd, buffer, { offset: completed, length: count });
              if (written != count) throw new Error('Incomplete document destination write');
              completed += written;
              const now = Date.now();
              if (now - lastReport >= 50) { this.reportSaveProgress(completed, total); lastReport = now; }
            }
            await fs.fsync(destination.fd);
            this.reportSaveProgress(completed, total);
          } else {
            await fs.copyFile(source.fd, destination.fd);
          }
        } finally {
          await fs.close(destination);
        }
      } finally {
        await fs.close(source);
      }
      result.success(null);
    } catch (error) {
      result.error('SAVE_WRITE_FAILED', String(error), null);
    }
  }

  /// Publishes measured URI copy counters through the registered platform channel.
  private reportSaveProgress(completed: number, total: number): void {
    if (this.saveChannel == null) throw new Error('Document save channel is detached');
    const progress = new Map<string, Object>();
    progress.set('completed', completed);
    progress.set('total', total);
    this.saveChannel.invokeMethod('saveProgress', progress);
  }

  /// Every allocation is bounded before bytes cross the Flutter channel.
  private async handleInput(call: MethodCall, result: MethodResult): Promise<void> {
    try {
      if (this.detached) {
        throw new Error('Document input has been detached');
      }
      const args = call.args as Map<string, Object>;
      if (call.method == 'open') {
        const path = args.get('path') as string;
        const start = args.get('start') as number;
        if (typeof path != 'string' || !Number.isSafeInteger(start) || start < 0) {
          throw new Error('Invalid document input metadata');
        }
        const file = await fs.open(path, fs.OpenMode.READ_ONLY);
        const token = String(++this.nextInputId);
        this.inputs.set(token, new DocumentInput(file, start));
        result.success(token);
        return;
      }
      const token = args.get('token') as string;
      if (call.method == 'close') {
        const input = this.inputs.get(token);
        this.inputs.delete(token);
        if (input != undefined) await fs.close(input.file);
        result.success(null);
        return;
      }
      if (call.method == 'readChunk') {
        const input = this.inputs.get(token);
        const maxBytes = args.get('maxBytes') as number;
        if (input == undefined || !Number.isSafeInteger(maxBytes) ||
          maxBytes <= 0 || maxBytes > 1024 * 1024) {
          throw new Error('Invalid document input read');
        }
        const buffer = new ArrayBuffer(maxBytes);
        const count = await fs.read(input.file.fd, buffer, {
          offset: input.offset,
          length: maxBytes,
        });
        input.offset += count;
        result.success(new Uint8Array(buffer, 0, count));
        return;
      }
      result.notImplemented();
    } catch (error) {
      result.error('DOCUMENT_INPUT_FAILED', String(error), null);
    }
  }

  static getCodec(): MessageCodec<ESObject> {
    return FileSelectorApiCodec.INSTANCE;
  }

  /// Installs the native file-backed save operation beside the generated file selector channels.
  setup(binaryMessenger: BinaryMessenger, abilityPluginBinding: AbilityPluginBinding): void {
    this.detached = false;
    this.inputChannel = new MethodChannel(binaryMessenger, 'dev.flutter.packages.file_selector_ohos/input');
    this.inputChannel.setMethodCallHandler({
      onMethodCall: (call: MethodCall, result: MethodResult): void => {
        this.inputOperations = this.inputOperations.then((): Promise<void> => this.handleInput(call, result));
      }
    });
    this.saveChannel = new MethodChannel(binaryMessenger, 'dev.flutter.packages.file_selector_ohos/save');
    this.saveChannel.setMethodCallHandler({
      /// Handles explicit source-file copies into selected document URIs.
      onMethodCall: (call: MethodCall, result: MethodResult): void => {
        if (call.method != 'copyFileFromPath' && call.method != 'copyFileFromPathWithProgress') {
          result.notImplemented();
          return;
        }
        this.copyFileReference(call, result);
      }
    });
    let api = this;
    {
      this.binding = abilityPluginBinding;
      const channel: BasicMessageChannel<ESObject> = new BasicMessageChannel<ESObject>(
        binaryMessenger, "dev.flutter.pigeon.FileSelectorApi.openFile", FileSelectorApiImpl.getCodec());
      channel.setMessageHandler({
        onMessage(msg: ESObject, reply: Reply<ESObject>): void {
          Log.d(TAG, 'onMessage reply:' + reply)
          const wrapped: Array<ESObject> = new Array<ESObject>();
          const args: Array<ESObject> = msg as Array<ESObject>;
          const initialDirectoryArg = args[0] as string | null;
          const allowedTypesArg = args[1] as FileTypes;
          const resultCallback: Result<FileResponse | null> = new ResultBuilder((result: FileResponse | null): void => {
            wrapped.push(result);
            reply.reply(wrapped);
          },(error: Error): void => {
            const wrappedError: Array<ESObject> = wrapPickerError(error);
            reply.reply(wrappedError);
          })
          api.openFileWithExtensions(initialDirectoryArg, allowedTypesArg, resultCallback);
        }
      });
    }
    {
      this.binding = abilityPluginBinding;
      const channel: BasicMessageChannel<ESObject>  = new BasicMessageChannel<ESObject>(
        binaryMessenger, "dev.flutter.pigeon.FileSelectorApi.openFiles", FileSelectorApiImpl.getCodec());
      channel.setMessageHandler({
        onMessage(msg: ESObject, reply: Reply<ESObject>): void {
          Log.d(TAG, 'onMessage reply:' + reply)
          const wrapped: Array<ESObject> = new Array<ESObject>();
          const args: Array<ESObject> = msg as Array<ESObject>;
          const initialDirectoryArg = args[0] as string | null;
          const allowedTypesArg = args[1] as FileTypes;
          const resultCallback: Result<Array<FileResponse>> = new ResultsBuilder((result: Array<FileResponse>): void => {
            wrapped.push(result);
            reply.reply(wrapped);
          },(error: Error): void => {
            const wrappedError: Array<ESObject> = wrapPickerError(error);
            reply.reply(wrappedError);
          })
          api.openFilesWithExtensions(initialDirectoryArg, allowedTypesArg, resultCallback);
        }
      });
    }
    {
      this.binding = abilityPluginBinding;
      const channel: BasicMessageChannel<ESObject> = new BasicMessageChannel<ESObject>(
        binaryMessenger,
        "dev.flutter.pigeon.FileSelectorApi.getSavePath",
        FileSelectorApiImpl.getCodec(),
      );
      channel.setMessageHandler({
        onMessage(msg: ESObject, reply: Reply<ESObject>): void {
          const wrapped: Array<ESObject> = new Array<ESObject>();
          const args: Array<ESObject> = msg as Array<ESObject>;
          const initialDirectoryArg = args[0] as string | null;
          const suggestedNameArg = args[1] as string | null;
          const allowedTypesArg = args[2] as FileTypes;
          const resultCallback: Result<ESObject> = new ResultBuilder(
            (result: ESObject): void => {
              wrapped.push(result);
              reply.reply(wrapped);
            },
            (error: Error): void => {
              reply.reply(wrapPickerError(error));
            },
          );
          api.getSavePath(
            initialDirectoryArg,
            suggestedNameArg,
            allowedTypesArg,
            resultCallback,
          );
        },
      });
    }
    {
      const channel: BasicMessageChannel<ESObject> = new BasicMessageChannel<ESObject>(
        binaryMessenger, 'dev.flutter.pigeon.FileSelectorApi.getDirectoryPath', FileSelectorApiImpl.getCodec());
      this.directoryChannel = channel;
      channel.setMessageHandler({
        onMessage(msg: ESObject, reply: Reply<ESObject>): void {
          const args: Array<ESObject> = msg as Array<ESObject>;
          const callback: Result<string | null> = new ResultBuilder(
            (path: string | null): void => { reply.reply([path]); },
            (error: Error): void => { reply.reply(wrapPickerError(error)); }
          );
          try {
            api.getDirectoryPath(args[0] as string | null, callback);
          } catch (error) {
            callback.error(error as Error);
          }
        }
      });
    }
  }

  /// Reads document metadata and the filename provided by the system URI API.
  static async toFileResponse(uri: string, type: string): Promise<FileResponse> {
    const file = await fs.open(uri, fs.OpenMode.READ_ONLY);
    try {
      const stat = await fs.stat(file.fd);
      return new FileResponse(uri, type, new fileUri.FileUri(uri).name, stat.size);
    } finally {
      await fs.close(file);
    }
  }

  static async toFileListResponse(uris: string[], type: string): Promise<Array<FileResponse>> {
    const files = new Array<FileResponse>();
    for (const uri of uris) {
      files.push(await FileSelectorApiImpl.toFileResponse(uri, type));
    }
    return files;
  }
}

/// Descriptor and cursor only; never owns a complete file buffer.
class DocumentInput {
  file: fs.File;
  offset: number;

  constructor(file: fs.File, offset: number) {
    this.file = file;
    this.offset = offset;
  }
}

/// Preserves native picker error codes, messages, and stacks in the Pigeon envelope.
function wrapPickerError(error: Error): Array<ESObject> {
  const code = (error as BusinessError).code;
  return [typeof code === 'number' || typeof code === 'string' ? String(code) : error.name,
    error.message, error.stack ?? null];
}

class ResultBuilder<T> {
  success : (result: T)=>void
  error: (error: Error) =>void

  constructor(success: (result: T) => void, error: (error: Error) => void) {
    this.success = success
    this.error = error
  }
}
class ResultsBuilder{
  success : (result: Array<FileResponse>)=>void
  error: (error: Error) =>void

  constructor(success:ESObject , error:ESObject) {
    this.success = success
    this.error = error
  }
}
