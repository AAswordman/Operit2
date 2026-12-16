# Guest symbolic links on restricted hosts

OpenHarmony application data does not permit native `lnk_file` operations. A Linux
rootfs must therefore store guest links independently of host symbolic links.
The OHOS build enables `OPERIT_EMULATED_SYMLINKS` explicitly; other builds use
native links. Linux test builds can enable the same option to exercise it under
a process sandbox that rejects `symlink` and `symlinkat`.

The shared on-disk representation is an empty regular file with mode `0600` and
the `user.operit.symlink` extended attribute containing the target pathname bytes
without a terminating NUL. Targets must be nonempty and shorter than 4096 bytes.
`RootfsSymlink.rs` writes this format during installation, and `fs/host_links.h`
implements the matching runtime operations. Attribute errors during creation
fail the operation; native symlinks are never attempted as an alternative.

The guest resolver interprets absolute targets relative to its guest root. Guest
`lstat`, `readlink`, `O_PATH|O_NOFOLLOW`, and directory enumeration report Linux
symbolic-link semantics. Rename, unlink, hardlink, and timestamps operate on the
ordinary backing inode. The reserved attribute is hidden from guest xattr APIs.
Host mounts without this attribute keep their ordinary inode semantics.

Bundled and downloaded rootfs archives use the same confined extractor. It
creates regular files before links, preserves executable permissions, and only
publishes a successfully extracted installation. The bundled tar has no distro
prefix; downloaded distribution archives have one explicit prefix.
