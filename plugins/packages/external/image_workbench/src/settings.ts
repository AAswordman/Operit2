import { PACKAGE_NAME } from './catalog';

/** Reads the declared subpackage settings consistently from tools, native hooks and UI contexts. */
export async function readSetting(key: string): Promise<string> {
  return (await Tools.SoftwareSettings.readEnvironmentVariable(PACKAGE_NAME, key)).value ?? '';
}
