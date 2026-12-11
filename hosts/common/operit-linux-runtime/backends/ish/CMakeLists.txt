cmake_minimum_required(VERSION 3.20)
project(OperitIshRuntime LANGUAGES C ASM)
find_package(Python3 COMPONENTS Interpreter REQUIRED)
find_package(Threads REQUIRED)
set(ISH_SOURCE "${CMAKE_CURRENT_SOURCE_DIR}/upstream")
set(SQLITE_SOURCE "${CMAKE_CURRENT_SOURCE_DIR}/../../third_party/sqlite")
if(NOT EXISTS "${ISH_SOURCE}/kernel/init.c" OR NOT EXISTS "${SQLITE_SOURCE}/sqlite3.c")
  message(FATAL_ERROR "Prepare pinned sources with tools/runtime/linux/prepare_sources.py")
endif()
set(ISH_ASSEMBLY entry memory control math bits string misc)
set(ISH_SOURCES
  emu/tlb.c emu/fpu.c emu/vec.c emu/mmx.c emu/float80.c
  asbestos/asbestos.c asbestos/gen.c asbestos/helpers.c
  kernel/init.c kernel/errno.c kernel/calls.c kernel/memory.c kernel/user.c
  kernel/vdso.c kernel/task.c kernel/group.c kernel/log.c kernel/fork.c
  kernel/exec.c kernel/exit.c kernel/time.c kernel/mmap.c kernel/uname.c
  kernel/tls.c kernel/futex.c kernel/getset.c kernel/signal.c kernel/resource.c
  kernel/random.c kernel/misc.c kernel/eventfd.c kernel/ipc.c kernel/ptrace.c
  kernel/fs.c kernel/fs_info.c kernel/poll.c kernel/epoll.c
  fs/mount.c fs/fd.c fs/inode.c fs/stat.c fs/dir.c fs/generic.c fs/path.c
  fs/real.c fs/fake.c fs/fake-db.c fs/fake-migrate.c fs/fake-rebuild.c
  fs/proc.c fs/proc/entry.c fs/proc/ish.c fs/proc/root.c fs/proc/pid.c
  fs/dyndev.c fs/adhoc.c fs/sock.c fs/pipe.c fs/sockrestart.c fs/lock.c
  fs/dev.c fs/mem.c fs/tty.c fs/pty.c fs/tmp.c fs/poll.c
  util/timer.c util/sync.c util/fifo.c util/fchdir.c platform/linux.c)
list(TRANSFORM ISH_SOURCES PREPEND "${ISH_SOURCE}/")
foreach(name IN LISTS ISH_ASSEMBLY)
  list(APPEND ISH_SOURCES "${ISH_SOURCE}/asbestos/gadgets-x86_64/${name}.S")
endforeach()
file(MAKE_DIRECTORY "${CMAKE_CURRENT_BINARY_DIR}/vdso")
set(ISH_VDSO "${CMAKE_CURRENT_BINARY_DIR}/vdso/libvdso.so.elf")
add_custom_command(OUTPUT "${ISH_VDSO}"
  COMMAND "${CMAKE_C_COMPILER}" --target=i386-linux -fuse-ld=lld -nostdlib -shared -fPIC
    "${ISH_SOURCE}/vdso/vdso.S" "${ISH_SOURCE}/vdso/vdso.c"
    "-Wl,-T,${ISH_SOURCE}/vdso/vdso.lds" -Wl,--hash-style,sysv -o "${ISH_VDSO}"
  DEPENDS "${ISH_SOURCE}/vdso/vdso.S" "${ISH_SOURCE}/vdso/vdso.c" "${ISH_SOURCE}/vdso/vdso.lds" VERBATIM)
add_custom_target(operit_ish_vdso DEPENDS "${ISH_VDSO}")
set(OFFSET_COMMAND "[\"${CMAKE_C_COMPILER}\"")
if(CMAKE_C_COMPILER_TARGET)
  string(APPEND OFFSET_COMMAND ",\"--target=${CMAKE_C_COMPILER_TARGET}\"")
endif()
if(CMAKE_SYSROOT)
  string(APPEND OFFSET_COMMAND ",\"--sysroot=${CMAKE_SYSROOT}\"")
endif()
string(APPEND OFFSET_COMMAND ",\"-D_GNU_SOURCE\",\"-DENGINE_ASBESTOS=1\",\"-I${ISH_SOURCE}\",\"-include\",\"${ISH_SOURCE}/tools/staticdefine.h\",\"-S\",\"${ISH_SOURCE}/asbestos/offsets.c\",\"-o\",\"-\"]")
file(WRITE "${CMAKE_CURRENT_BINARY_DIR}/offset-command.json" "${OFFSET_COMMAND}")
set(ISH_OFFSETS "${CMAKE_CURRENT_BINARY_DIR}/cpu-offsets.h")
add_custom_command(OUTPUT "${ISH_OFFSETS}"
  COMMAND "${Python3_EXECUTABLE}" "${CMAKE_CURRENT_SOURCE_DIR}/generate_offsets.py"
    --command "${CMAKE_CURRENT_BINARY_DIR}/offset-command.json" --output "${ISH_OFFSETS}"
  DEPENDS "${ISH_SOURCE}/asbestos/offsets.c" "${CMAKE_CURRENT_SOURCE_DIR}/generate_offsets.py" VERBATIM)
add_library(operit_ish_sqlite STATIC "${SQLITE_SOURCE}/sqlite3.c")
target_compile_definitions(operit_ish_sqlite PRIVATE SQLITE_OMIT_LOAD_EXTENSION=1)
target_link_libraries(operit_ish_sqlite PRIVATE Threads::Threads)
set_target_properties(operit_ish_sqlite PROPERTIES POSITION_INDEPENDENT_CODE ON)
add_library(operit_ish STATIC ${ISH_SOURCES} "${ISH_OFFSETS}")
add_dependencies(operit_ish operit_ish_vdso)
target_include_directories(operit_ish PUBLIC "../../include" PRIVATE "${ISH_SOURCE}" "${CMAKE_CURRENT_BINARY_DIR}" "${SQLITE_SOURCE}")
# Embedded sessions use iSH's software PTY rather than the host's stdin terminal.
target_compile_definitions(operit_ish PRIVATE _GNU_SOURCE ENGINE_ASBESTOS=1 LOG_HANDLER_STDERR=1)
target_compile_options(operit_ish PRIVATE -Wno-unused-command-line-argument -Wno-incompatible-pointer-types)
target_link_libraries(operit_ish PUBLIC operit_ish_sqlite Threads::Threads m)
set_target_properties(operit_ish PROPERTIES POSITION_INDEPENDENT_CODE ON)
