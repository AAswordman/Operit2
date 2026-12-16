#include "fs/host_links.h"
#include "fs/filesystem.h"
#ifndef OPERIT_HOST_LINKS_FILESYSTEM_ONLY
#include "linux/syscalls.h"
#endif
#include <algorithm>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <linux/filter.h>
#include <linux/seccomp.h>
#include <sys/prctl.h>
#include <sys/syscall.h>

using namespace operit::arm64;

/// Fails the regression with a readable operation name.
static void require(bool value, const char *operation) {
    if (!value) throw std::runtime_error(operation);
}

/// Reproduces the application sandbox's native-symlink denial for this process only.
static void prohibit_native_symlinks() {
    sock_filter filter[] = {
        BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(seccomp_data, nr)),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, SYS_symlinkat, 0, 1),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | EACCES),
#ifdef SYS_symlink
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, SYS_symlink, 0, 1),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | EACCES),
#endif
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW),
    };
    sock_fprog program{static_cast<unsigned short>(sizeof(filter) / sizeof(filter[0])), filter};
    require(::prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == 0, "no_new_privs");
    require(::prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &program) == 0, "seccomp");
}

/// Exercises the real guest resolver and syscall dispatcher with native symlink creation forbidden.
int main(int argc, char **argv) {
    if (argc == 2) {
        prohibit_native_symlinks();
        Filesystem fs(argv[1]);
        for (const auto *path : {"/bin/arch", "/bin/sh", "/usr/bin/env", "/usr/bin/python3"}) {
            const auto data = fs.read_file(path, 512 * 1024 * 1024);
            require(data.size() > 20 && !std::memcmp(data.data(), "\177ELF", 4), "guest ELF link resolution");
        }
        std::cout << "Real ARM64 rootfs arch, shell, env and Python resolve to ELF executables with native symlinks denied.\n";
        return 0;
    }
    char pattern[] = "/tmp/operit-host-links-XXXXXX";
    const auto directory = ::mkdtemp(pattern);
    require(directory, "temporary root");
    const std::string root = directory;
    try {
        prohibit_native_symlinks();
        require(::symlink("/bin/busybox", (root + "/denied").c_str()) < 0 && errno == EACCES,
                "sandbox must reject native links");
        std::filesystem::create_directory(root + "/bin");
        std::ofstream(root + "/bin/busybox") << "busybox";
        FD native(::open(root.c_str(), O_RDONLY | O_DIRECTORY));
        host_links::create("/bin/busybox", native.get(), "arch");
        host_links::create("arch", native.get(), "sh");
        host_links::create("/bin", native.get(), "tools");
        Filesystem fs(root.c_str());
        const auto link = fs.resolve("/arch", "/", false);
        require(S_ISLNK(link.stat().st_mode) && link.stat().st_size == 12, "lstat link metadata");
        require(link.readlink() == "/bin/busybox", "absolute readlink");
        auto data = fs.read_file("/sh", 100);
        require(std::string(data.begin(), data.end()) == "busybox", "forward absolute guest resolution");
        require(fs.read_file("/tools/busybox", 100) == data, "directory link resolution");
        auto new_file = fs.resolve("/new-file").open(O_WRONLY | O_CREAT | O_EXCL, 0600);
        require(new_file.get() >= 0, "ordinary file creation");
        struct stat actual{};
        require(::lstat((root + "/arch").c_str(), &actual) == 0 && S_ISREG(actual.st_mode),
                "host inode must remain regular");
#ifndef OPERIT_HOST_LINKS_FILESYSTEM_ONLY
        Memory memory{1 << 20};
        memory.map(0x10000, 0x10000, read_perm | write_perm);
        Scheduler scheduler;
        ort_arm64_config config{};
        config.root_directory = root.c_str();
        Syscalls sys(memory, fs, config, scheduler);
        /// Invokes one Linux AArch64 syscall through the production dispatcher.
        const auto call = [&](uint64_t number, std::initializer_list<uint64_t> args) {
            auto &cpu = scheduler.current().cpu;
            cpu.x.fill(0);
            std::copy(args.begin(), args.end(), cpu.x.begin());
            cpu.x[8] = number;
            sys.handle(cpu);
            return int64_t(cpu.x[0]);
        };
        /// Copies a guest pathname into mapped test memory.
        const auto text = [&](const char *value, uint64_t address) {
            memory.copy_in(address, value, std::strlen(value) + 1);
            return address;
        };
        require(call(36, {text("/arch", 0x10000), uint64_t(-100), text("/created", 0x10100)}) == 0,
                "guest symlinkat under sandbox");
        require(fs.read_file("/created", 100) == data, "new guest link resolution");
        const auto handle = call(56, {uint64_t(-100), text("/created", 0x10000), 0x220000, 0});
        require(handle >= 0, "O_PATH|O_NOFOLLOW link handle");
        require(call(78, {uint64_t(handle), text("", 0x10000), 0x11000, 100}) == 5,
                "readlinkat on pinned link");
        require(call(56, {uint64_t(-100), text("/created", 0x10000), 0x20000, 0}) == -40,
                "O_NOFOLLOW must reject stored links");
        const auto dir = call(56, {uint64_t(-100), text("/", 0x10000), 0x10000, 0});
        require(dir >= 0, "directory handle");
        const auto count = call(61, {uint64_t(dir), 0x12000, 4096});
        require(count > 0, "getdents64");
        bool listed = false;
        for (uint64_t offset = 0; offset < uint64_t(count);) {
            char name[256]{};
            const auto length = memory.load(0x12000 + offset + 16, 2);
            require(length >= 24, "directory record");
            memory.copy_out(0x12000 + offset + 19, name, std::min<uint64_t>(255, length - 19));
            if (!std::strcmp(name, "created")) {
                require(memory.load(0x12000 + offset + 18, 1) == DT_LNK, "directory must expose DT_LNK");
                listed = true;
            }
            offset += length;
        }
        require(listed, "guest link listed");
        require(call(38, {uint64_t(-100), text("/created", 0x10000), uint64_t(-100), text("/moved", 0x10100)}) == 0,
                "rename link inode");
        require(fs.read_file("/moved", 100) == data, "rename retains target");
        require(call(35, {uint64_t(-100), text("/moved", 0x10000), 0}) == 0, "unlink link inode");
        require(fs.read_file("/arch", 100) == data, "unlink preserves target");
#endif
        std::filesystem::remove_all(root);
#ifdef OPERIT_HOST_LINKS_FILESYSTEM_ONLY
        std::cout << "Guest link installation, resolution, stat, readlink and ordinary file creation passed with native symlinks denied.\n";
#else
        std::cout << "Guest link installation, resolution, stat, readlink, open, getdents, rename and unlink passed with native symlinks denied.\n";
#endif
        return 0;
    } catch (...) {
        std::filesystem::remove_all(root);
        throw;
    }
}
