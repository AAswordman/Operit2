import fs from '@ohos.file.fs';

export interface DirectoryListing {
  path: string;
  writable: boolean;
  directories: Array<string>;
}

/// Browses real directories owned by this application without exposing document URIs as paths.
export class OhosLocalDirectoryAccess {
  readonly root: string;

  /// Keeps the sandbox root supplied by the ability rather than guessing a storage mount.
  constructor(root: string) {
    this.root = root;
  }

  /// Rejects traversal and symlinks on every component below the sandbox root.
  private async resolve(path: string): Promise<void> {
    if (path !== this.root && !path.startsWith(`${this.root}/`)) {
      throw new Error('Directory is outside application storage');
    }
    const segments = path === this.root ? [] : path.substring(this.root.length + 1).split('/');
    let current = this.root;
    const rootStat = await fs.lstat(current);
    if (!rootStat.isDirectory() || rootStat.isSymbolicLink()) throw new Error('Application storage is not a real folder');
    for (const segment of segments) {
      if (segment.length === 0 || segment === '.' || segment === '..' || segment.includes('\\') || segment.includes('\0')) {
        throw new Error('Invalid directory path');
      }
      current = `${current}/${segment}`;
      const stat = await fs.lstat(current);
      if (!stat.isDirectory() || stat.isSymbolicLink()) throw new Error('Directory is not a real folder');
    }
  }

  /// Enumerates direct child directories and checks actual write access.
  async list(path: string): Promise<DirectoryListing> {
    await this.resolve(path);
    const names = await fs.listFile(path);
    const directories: Array<string> = [];
    for (const name of names) {
      if (!name.startsWith('.')) {
        const child = `${path}/${name}`;
        const stat = await fs.lstat(child);
        if (stat.isDirectory() && !stat.isSymbolicLink()) directories.push(name);
      }
    }
    directories.sort((left: string, right: string): number => left.localeCompare(right));
    return {
      path,
      writable: await fs.access(path, fs.AccessModeType.WRITE),
      directories
    };
  }

  /// Creates one direct child after validating its name and real parent directory.
  async create(path: string, name: string): Promise<DirectoryListing> {
    if (name.length === 0 || name !== name.trim() || name === '.' || name === '..' ||
      name.includes('/') || name.includes('\\') || name.includes('\0')) {
      throw new Error('Invalid folder name');
    }
    await this.resolve(path);
    await fs.mkdir(`${path}/${name}`);
    return this.list(`${path}/${name}`);
  }
}
