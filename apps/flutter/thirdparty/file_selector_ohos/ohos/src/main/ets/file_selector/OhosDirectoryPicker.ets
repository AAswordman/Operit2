import common from '@ohos.app.ability.common';
import { picker, fileUri } from '@kit.CoreFileKit';
import { BusinessError } from '@kit.BasicServicesKit';
import { persistFolderGrant } from './OhosFolderGrantStore';

const FOLDER_SELECTION_SYSCAP: string = 'SystemCapability.FileManagement.UserFileService.FolderSelection';

/// Opens the system folder picker and returns its authorized native path.
export async function pickAuthorizedDirectory(context: common.UIAbilityContext): Promise<string | null> {
  if (!canIUse(FOLDER_SELECTION_SYSCAP)) {
    throw new Error('This device does not provide the system folder picker');
  }
  const options: picker.DocumentSelectOptions = new picker.DocumentSelectOptions();
  options.maxSelectNumber = 1;
  options.selectMode = picker.DocumentSelectMode.FOLDER;
  let pickerResult: string[];
  try {
    pickerResult = await new picker.DocumentViewPicker(context).select(options);
  } catch (error) {
    const pickerError = error as BusinessError;
    if (pickerError.code === 0 || pickerError.code === 13900020) return null;
    throw pickerError as Error;
  }
  if (pickerResult.length === 0) return null;
  const uri = pickerResult[0];
  const path = new fileUri.FileUri(uri).path;
  if (path.length === 0) throw new Error('The system folder picker returned an empty path');
  await persistFolderGrant(context, uri);
  return path;
}
