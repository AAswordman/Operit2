#pragma once
#include "base/fd.h"
#include "base/support.h"
#include "linux/error_mapping.h"
#include <cerrno>
#include <fcntl.h>
#include <optional>
#include <sys/stat.h>
#include <unistd.h>
#ifdef OPERIT_EMULATED_SYMLINKS
#include <sys/xattr.h>
#endif

namespace operit::arm64::host_links {
// This inode format is shared with native-common/RootfsSymlink.rs. It never
// creates a host lnk_file; rename, unlink and hardlink operate on the same inode.
constexpr char attribute[] = "user.operit.symlink";

/// Reads explicitly tagged guest links without interpreting ordinary file contents.
inline std::optional<std::string> stored_target(int parent, const char *name, const struct stat &info) {
#ifdef OPERIT_EMULATED_SYMLINKS
    if (!S_ISREG(info.st_mode) || info.st_size != 0 || (info.st_mode & 0777) != 0600)
        return {};
    FD file(::openat(parent, name, O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC));
    check_host(file.get());
    struct stat actual{};
    check_host(::fstat(file.get(), &actual));
    if (actual.st_dev != info.st_dev || actual.st_ino != info.st_ino)
        guest_error(11);
    char target[max_path];
    const auto count = ::fgetxattr(file.get(), attribute, target, sizeof(target));
    if (count < 0) {
        // Untagged files and filesystems without user attributes are ordinary files.
        if (errno == ENODATA || errno == ENOTSUP)
            return {};
        guest_error(linux_errno(errno));
    }
    if (!count || size_t(count) >= sizeof(target))
        guest_error(36);
    return std::string(target, size_t(count));
#else
    (void)parent; (void)name; (void)info;
    return {};
#endif
}

/// Reports the Linux link type and target length while retaining the pinned host inode identity.
inline void translate_stat(int parent, const char *name, struct stat &info) {
    if (auto target = stored_target(parent, name, info)) {
        info.st_mode = S_IFLNK | 0777;
        info.st_size = target->size();
    }
}

/// Reads link contents in the guest namespace, without following their target in the host.
inline std::string read(int parent, const char *name) {
    struct stat info{};
    check_host(::fstatat(parent, name, &info, AT_SYMLINK_NOFOLLOW));
    if (auto target = stored_target(parent, name, info))
        return *target;
    char buffer[max_path];
    const auto count = ::readlinkat(parent, name, buffer, sizeof(buffer));
    check_host(count);
    if (size_t(count) == sizeof(buffer))
        guest_error(36);
    return std::string(buffer, size_t(count));
}

/// Creates guest links using the host's declared inode representation without retrying native symlinks.
inline void create(const std::string &target, int parent, const char *name) {
    if (target.empty())
        guest_error(2);
    if (target.size() >= max_path)
        guest_error(36);
#ifdef OPERIT_EMULATED_SYMLINKS
    FD file(::openat(parent, name, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0600));
    check_host(file.get());
    if (::fchmod(file.get(), 0600) < 0 ||
        ::fsetxattr(file.get(), attribute, target.data(), target.size(), 0) < 0) {
        const auto error = linux_errno(errno);
        ::unlinkat(parent, name, 0);
        guest_error(error);
    }
#else
    check_host(::symlinkat(target.c_str(), parent, name));
#endif
}
} // namespace operit::arm64::host_links
