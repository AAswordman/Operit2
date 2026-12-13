import common from '@ohos.app.ability.common';
import { fileShare } from '@kit.CoreFileKit';
import { preferences } from '@kit.ArkData';
import { BusinessError } from '@kit.BasicServicesKit';

const STORE_NAME: string = 'operit_folder_access';
const GRANTS_KEY: string = 'authorized_folder_uris';

/// Builds the read and write policy used for one selected directory URI.
function folderPolicy(uri: string): fileShare.PolicyInfo {
  return {
    uri: uri,
    operationMode: fileShare.OperationMode.READ_MODE | fileShare.OperationMode.WRITE_MODE
  };
}

/// Restores all persisted folder grants for the current application process.
export async function restoreFolderGrants(context: common.UIAbilityContext): Promise<void> {
  const store = await preferences.getPreferences(context, STORE_NAME);
  const storedUris = await store.get(GRANTS_KEY, []) as string[];
  for (const uri of storedUris) {
    try {
      await fileShare.activatePermission([folderPolicy(uri)]);
    } catch (error) {
      console.error(`Failed to reactivate folder permission for ${uri}: ${error as BusinessError}`);
    }
  }
}

/// Persists, activates, verifies, and records one user-selected folder grant.
export async function persistFolderGrant(context: common.UIAbilityContext, uri: string): Promise<void> {
  const store = await preferences.getPreferences(context, STORE_NAME);
  const policy = folderPolicy(uri);
  const storedUris = await store.get(GRANTS_KEY, []) as string[];
  if (!storedUris.includes(uri)) {
    storedUris.push(uri);
    await store.put(GRANTS_KEY, storedUris);
    await store.flush();
  }
  await fileShare.persistPermission([policy]);
  await fileShare.activatePermission([policy]);
  const permissionStates = await fileShare.checkPersistentPermission([policy]);
  if (permissionStates.length === 0 || permissionStates[0] !== true) {
    throw new Error('The system did not retain access to the selected folder');
  }
}
