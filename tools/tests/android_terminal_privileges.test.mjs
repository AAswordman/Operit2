import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';

const root = new URL('../../', import.meta.url);
const android = 'apps/flutter/app/android/app/src/main/kotlin/app/operit/';

/** Reads the production Rust and Android JNI sources for cross-language ABI checks. */
function source(path) { return readFileSync(new URL(path, root), 'utf8'); }

test('Rust owns priority selection and only the non-proot shell reads privileges', () => {
  const policy = source('hosts/android/src/terminal_privilege.rs');
  assert.match(policy, /Some\(arguments\) => Ok\(ShellTransport::Root\(arguments\)\)/);
  assert.match(policy, /None if self.shizuku_authorized => Ok\(ShellTransport::Shizuku\)/);
  assert.match(policy, /None => Ok\(ShellTransport::App\)/);
  const terminal = source('hosts/android/src/terminal.rs');
  const bash = terminal.slice(terminal.indexOf('fn buildAndroidBashPtyCommand('), terminal.indexOf('fn buildAndroidShellPtyCommand('));
  assert.doesNotMatch(bash, /privileges\(\)|Shizuku|suArguments/);
  assert.match(terminal, /androidShellTransport\(native\.is_some\(\), fullAccess, crate::terminal_privilege::privileges\)\?/);
  assert.match(terminal, /if nativeBash && !fullAccess[\s\S]*?ShellTransport::App[\s\S]*?read\(\)\?\.select\(\)/);
  assert.match(terminal, /buildAndroidShellProcess\(directory, script, false, profile, fullAccess\)/);
  assert.match(terminal, /buildAndroidShellProcess\(workingDir, None, true, Some\(profile\), fullAccess\)/);
  const bridge = source('apps/flutter/native/operit-flutter-bridge/src/platform_runtime/android.rs');
  assert.match(bridge, /withManualBashAccess[\s\S]*?getAiPermissionMode\(\)[\s\S]*?AiPermissionMode::Full/);
});

test('native bridge exposes the same terminal method and keeps direct process entry points', () => {
  const rust = source('hosts/android/src/terminal_privilege.rs');
  assert.match(rust, /"terminalPrivilegeOperation"/);
  assert.match(source(android + 'AndroidRuntimeHost.kt'), /fun terminalPrivilegeOperation\(request: String\): String = terminalPrivileges.execute\(request\)/);
  assert.match(source(android + 'OperitRuntimeNative.kt'), /external fun privilegedPtyOperation\(request: String\): String/);
  assert.match(source('apps/flutter/native/operit-flutter-bridge/src/AndroidJni.rs'), /Java_app_operit_OperitRuntimeNative_privilegedPtyOperation/);
  assert.match(source('apps/flutter/app/android/app/proguard-rules.pro'), /-keep class app\.operit\.AndroidTerminalProcess/);
});

/** Verifies the cross-language bootstrap boundary used by both chroot execution modes. */
test('chroot enters through the host JNI bootstrap and executes guest code only as the app unless fullAccess is authorized', () => {
  const bootstrap = source('hosts/android/src/terminal_chroot.sh');
  assert.match(bootstrap, /exec \/system\/bin\/app_process \/ app\.operit\.AndroidChrootProcess/);
  assert.doesNotMatch(bootstrap, /exec \/system\/bin\/chroot|\/usr\/bin\/env|^\s*(?:exec\s+)?[^\s]*\/bin\/bash\b/m);
  assert.match(source(android + 'AndroidChrootProcess.kt'), /external fun enter\(rootfs: String, request: String\)/);
  assert.match(source('apps/flutter/native/operit-flutter-bridge/src/AndroidJni.rs'), /Java_app_operit_AndroidChrootProcess_enter/);
  assert.match(source('apps/flutter/app/android/app/proguard-rules.pro'), /-keep class app\.operit\.AndroidChrootProcess/);
  const native = source('hosts/android/src/terminal_chroot.rs');
  assert.doesNotMatch(native, /proot|terminalBridgeEndpoint|documentBridge/i);
  const enter = native.slice(native.indexOf('pub fn enter('));
  const restricted = enter.slice(enter.indexOf('if libc::prctl('));
  const order = ['libc::setgroups(', 'libc::setresgid(', 'libc::setresuid(', 'libc::SYS_capset', 'libc::execve('].map(call => restricted.indexOf(call));
  assert.ok(enter.indexOf('libc::chroot(') < enter.indexOf('if launch.retainRoot {\n            libc::execve('));
  assert.ok(order.every((position, index) => position >= 0 && (index === 0 || position > order[index - 1])));
  assert.match(enter, /libc::SYS_capset/);
  assert.match(enter, /PATH=\/run\/operit\/bin:.*:\/system\/bin:\/system\/xbin:\/vendor\/bin/);
  assert.match(enter, /if launch\.retainRoot \{[\s\S]*ANDROID_ROOT/);
  assert.doesNotMatch(enter, /PR_SET_NO_NEW_PRIVS/);
  const launcher = source('hosts/android/src/terminal.rs');
  assert.match(launcher, /buildAndroidChrootProcess\(rootfs, workingDir, mounts, None, true, fullAccess, workspaceDirectories, &\[\]\)/);
  assert.match(launcher, /buildAndroidChrootProcess\(&rootfs, directory, &mounts, script, false, fullAccess, workspaceDirectories, &\[\]\)/);
});

/** Keep native directories and provider grants scoped to the requested session. */
test('chroot binds local directories and keeps the FUSE device out of the app', () => {
  const host = source('hosts/android/src/terminal.rs');
  const launch = host.slice(host.indexOf('fn buildAndroidChrootProcess('), host.indexOf('pub(crate) fn buildAndroidChrootRuntimeCommand('));
  const restrictedLaunch = launch.slice(0, launch.indexOf('if fullAccess {\n        for mount in mounts'));
  assert.match(restrictedLaunch, /"operation": "chrootMounts"/);
  assert.doesNotMatch(restrictedLaunch, /androidWorkspaceRoots|mount\.source|\bproot|AndroidProot|_PROOT/i);
  assert.match(launch, /if fullAccess \{\s*for mount in mounts/);
  assert.match(launch, /for path in \[[^\]]*"\/storage"[^\]]*\] \{\s*arguments\.extend\(\[path\.into\(\), path\.into\(\), "rbind"/);
  assert.match(launch, /"\/sdcard"\.into\(\), "bind"/);
  assert.match(launch, /for path in \["\/system", "\/apex", "\/linkerconfig"\]/);
  assert.match(source('hosts/android/src/terminal_chroot.rs'), /PATH=[^"\n]*:\/system\/bin:\/system\/xbin(?::\/vendor\/bin)?"/);
  const bootstrap = source(android + 'AndroidChrootProcess.kt');
  const app = source(android + 'ChrootFuse.kt');
  assert.match(app, /if \(documents\.isEmpty\(\)\) return plan[\s\S]*LocalServerSocket\(endpoint\)/);
  assert.doesNotMatch(bootstrap + app, /ancillaryFileDescriptors|setFileDescriptorsForSend|\/dev\/fuse/);
  assert.match(bootstrap, /mountDirectory\(arguments\[1\][\s\S]+transport\.fd\)[\s\S]+enter\(arguments/);
  assert.match(bootstrap, /FileOutputStream\(FileDescriptor\.err\)/);
  const jni = source('apps/flutter/native/operit-flutter-bridge/src/AndroidChrootMount.rs');
  assert.match(jni, /Java_app_operit_AndroidChrootProcess_mountDirectory[\s\S]*libc::MS_BIND[\s\S]*return Ok\(\(\)\);[\s\S]*open\("\/dev\/fuse"\)/);
  assert.match(jni, /libc::mount\(c"operit"\.as_ptr\(\), path\.as_ptr\(\), c"fuse"/);
  assert.match(jni, /libc::setresuid\(uid, uid, uid\)[\s\S]*PR_SET_PDEATHSIG[\s\S]*exchange\(device, socket/);
});

test('Shizuku owns the PTY and transports ordinary pipes with the same process lifecycle', () => {
  const client = source(android + 'AndroidTerminalPrivileges.kt');
  const service = source(android + 'AndroidTerminalProcess.kt');
  assert.match(client, /hasRootConsent\(context\)/);
  assert.doesNotMatch(client, /requestPermission\(/);
  assert.match(client, /"readFd", first\.detachFd\(\)/);
  assert.match(client, /"writeFd", second\.detachFd\(\)/);
  assert.match(client, /RemoteSession\(binder, response\.getInt\("pid"\)\)/);
  assert.match(client, /session\?\.binder \?: terminalBinder\(\)/);
  assert.match(client, /it\.server === server && it\.binder\.isBinderAlive/);
  assert.match(client, /RemoteService\(server, binder, process\)/);
  assert.doesNotMatch(client, /Shizuku\.(?:bindUserService|unbindUserService)|UserServiceArgs|ServiceConnection/);
  assert.match(client, /IShizukuService\.Stub\.asInterface\(server\)\.newProcess\(/);
  assert.match(client, /pending\[nonce\] = Pending\(server, uid, ready\)/);
  assert.match(client, /Binder\.getCallingUid\(\) == launch\.uid/);
  assert.match(client, /pending\.remove\(nonce\)/);
  assert.match(service, /DirectProcessBinder\.publish/);
  const bootstrap = source('tools/apps/builtin/android-shizuku/src/main/java/app/operit/embeddedshizuku/DirectProcessBinder.java');
  assert.match(bootstrap, /ownerUid \/ 100000/);
  assert.match(bootstrap, /packageName \+ "\.shizuku"/);
  assert.match(bootstrap, /"sendTerminalBinder"/);
  assert.match(service, /ParcelFileDescriptor\.adoptFd/);
  assert.match(service, /ParcelFileDescriptor\.createPipe\(\)/);
  assert.match(service, /HostTaskScheduler\.executeServices/);
  assert.doesNotMatch(service, /writeTypedObject\(master/);
  assert.match(service, /token\.linkToDeath/);
  assert.match(service, /getCallingUid\(\) == ownerUid/);
  assert.match(service, /"poll", "resize", "close"/);
  assert.doesNotMatch(service, /newProcess\(/);
  const terminal = source('hosts/android/src/terminal.rs');
  assert.match(terminal, /AndroidPtyProcess::Shizuku/);
  assert.match(terminal, /resizeAndroidPtyProcess\(&mut session.process, session.masterFd, rows, cols\)/);
  assert.match(terminal, /"readFd"/);
  assert.match(terminal, /"writeFd"/);
  assert.match(terminal, /Android PTY reached EOF/);
});

test('a root-started Shizuku drops PTY children to the shell identity before exec', () => {
  const terminal = source('hosts/android/src/terminal.rs');
  const privileged = terminal.slice(terminal.indexOf('fn privilegedPtyCommand('));
  assert.match(privileged, /dropRootToShell: true/);
  const drop = terminal.slice(terminal.indexOf('unsafe fn dropRootToShellIdentity('), terminal.indexOf('fn forkPtyExecve('));
  const groups = drop.indexOf('libc::setgroups(');
  const gid = drop.indexOf('libc::setgid(SHELL_GID)');
  const uid = drop.indexOf('libc::setuid(SHELL_UID)');
  const setcon = drop.indexOf('/proc/self/attr/current');
  assert.ok(groups >= 0 && gid > groups && uid > gid && setcon > uid, 'drop order must be groups, gid, uid, then setcon');
  assert.match(drop, /u:r:shell:s0/);
  assert.match(drop, /libc::getuid\(\) != SHELL_UID \|\| libc::getgid\(\) != SHELL_GID/);
  assert.match(drop, /libc::_exit\(126\)/);
  const fork = terminal.slice(terminal.indexOf('fn forkPtyExecve('), terminal.indexOf('fn operitTermios('));
  assert.match(fork, /command\.dropRootToShell && libc::geteuid\(\) == 0/);
  assert.ok(fork.indexOf('dropRootToShellIdentity()') < fork.indexOf('libc::execve('), 'identity drop must happen before execve');
  const appBuilders = terminal.slice(terminal.indexOf('fn buildAndroidBashPtyCommand('), terminal.indexOf('fn buildAndroidShellPtyCommand('))
    + terminal.slice(terminal.indexOf('fn buildAndroidShellPtyCommand('), terminal.indexOf('fn quoteAndroidShellArgument('));
  assert.doesNotMatch(appBuilders, /dropRootToShell: true/, 'app-side and Root transports keep their explicitly authorized identity');
});

test('one-shot commands and PTYs launch directly without UserService binding', () => {
  const executor = source(android + 'core/tools/system/AndroidPrivilegedCommandExecutor.kt');
  assert.doesNotMatch(executor, /newProcess\(/);
  assert.match(executor, /AndroidTerminalPrivileges\.shared\(context\)\.executePiped\(command, deadline\.remainingMillis\(\)\)/);
  const client = source(android + 'AndroidTerminalPrivileges.kt');
  assert.match(client, /fun shared\(context: Context\): AndroidTerminalPrivileges/);
  assert.match(client, /One client per process owns the direct terminal process and session handles/);
  assert.match(client, /"stdoutFd", first\.detachFd\(\)/);
  assert.match(client, /"stderrFd", second\.detachFd\(\)/);
  assert.match(client, /fun executePiped\(command: String, timeoutMillis: Long\): AndroidPrivilegedCommandResult/);
  assert.match(client, /AndroidCommandProcessRunner\.collect/);
  const commands = client.slice(client.indexOf('fun executePiped('));
  assert.doesNotMatch(commands, /Shizuku\.newProcess\(/);
  assert.match(commands, /checkNotNull\(Shizuku\.getBinder\(\)\)/);
  assert.match(commands, /IShizukuService\.Stub\.asInterface\(server\)\.newProcess\(/);
  assert.match(commands, /ParcelFileDescriptor\.AutoCloseInputStream\(process\.inputStream\)\.use/);
  assert.match(commands, /ParcelFileDescriptor\.AutoCloseInputStream\(process\.errorStream\)\.use/);
  assert.doesNotMatch(commands, /remoteOperation\(|bindService\(|Thread\.sleep|"operation", "exec"/);
  assert.match(commands, /process\.outputStream\.close\(\)/);
  assert.match(commands, /awaitExit = \{ process\.waitFor\(\) \}/);
  assert.match(commands, /destroy = \{ process\.destroy\(\) \}/);
  assert.match(commands, /when \(val uid = Shizuku\.getUid\(\)\)/);
  assert.match(commands, /2000 -> arrayOf\("\/system\/bin\/sh"/);
  assert.match(commands, /0 -> arrayOf\(".*liboperit_shizuku\.so",\s*"--exec-shell", "\/system\/bin\/sh", "-c", command\)/);
  assert.doesNotMatch(commands, /app_process|AndroidShellCommand/);
  const service = source(android + 'AndroidTerminalProcess.kt');
  assert.match(service, /"start", "exec" ->/);
  assert.match(service, /private fun startExecSession/);
  assert.match(service, /val descriptor: ParcelFileDescriptor\?/);
  assert.match(service, /checkNotNull\(session\.descriptor\) \{ "Shizuku exec session has no PTY" \}/);
  assert.match(source(android + 'AndroidRuntimeHost.kt'), /AndroidTerminalPrivileges\.shared\(applicationContext\)/);
  const terminal = source('hosts/android/src/terminal.rs');
  const exec = terminal.slice(terminal.indexOf('fn forkPipeExecve('), terminal.indexOf('fn operitTermios('));
  assert.doesNotMatch(exec, /forkpty/);
  assert.match(exec, /libc::pipe\(/);
  const dup2 = exec.indexOf('libc::dup2(stdoutPipe[1]');
  const drop = exec.indexOf('dropRootToShellIdentity()');
  const execve = exec.indexOf('libc::execve(');
  assert.ok(dup2 >= 0 && drop > dup2 && execve > drop, 'pipes first so a refused drop is visible in stderr, then exec');
  const parser = terminal.slice(terminal.indexOf('fn privilegedPtyCommand('), terminal.indexOf('pub fn androidPrivilegedPtyOperation('));
  assert.match(parser, /dropRootToShell: true/);
  const dispatch = terminal.slice(terminal.indexOf('pub fn androidPrivilegedPtyOperation('), terminal.indexOf('#[cfg(test)]'));
  assert.match(dispatch, /Some\("exec"\) => \{\s*let command = privilegedPtyCommand\(&request\)\?;\s*let \(pid, stdoutFd, stderrFd\) = forkPipeExecve\(&command\)\?;/);
});

test('embedded ADB pairing and activation never resolve the endpoint port on an unconnected Socket', () => {
  for (const name of ['AdbClient.kt', 'AdbPairingClient.kt']) {
    const client = source('tools/apps/builtin/android-shizuku/upstream/adb/' + name);
    assert.doesNotMatch(client, /Socket\(\)\.(?:apply|run)\s*\{/);
    assert.match(client, /socket = Socket\(\)\s+socket\.connect\(java\.net\.InetSocketAddress\(host, port\), 10000\)/);
  }
});
