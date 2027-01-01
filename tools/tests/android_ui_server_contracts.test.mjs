import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import test from 'node:test';

const root = new URL('../../', import.meta.url);
const android = 'apps/flutter/app/android/app/src/main/kotlin/app/operit/';
const payload = 'tools/apps/builtin/android-ui-server/';

test('floating windows bound their input layer to the card and expose the entire top drag strip', () => {
  const window = source(payload + 'src/main/java/app/operit/uiserver/DisplayWindow.java');
  const chrome = source(payload + 'src/main/java/app/operit/uiserver/WindowChrome.java');
  assert.match(window, /layout\.width = frame\.width\(\) \+ 2 \* shadow/);
  assert.match(window, /layout\.height = frame\.height\(\) \+ 2 \* shadow/);
  assert.match(window, /side < 0 \? Gravity\.RIGHT : Gravity\.LEFT/);
  assert.match(window, /manager\.updateViewLayout\(chrome\.root, layout\)/);
  assert.doesNotMatch(window, /new WindowManager\.LayoutParams\(screen\.width\(\)/);
  assert.match(chrome, /addView\(grip, new FrameLayout\.LayoutParams\(-1, dp\(28\), Gravity\.TOP\)\)/);
});

test('shell window labels skip themed widgets and typeface factories that can recurse on HyperOS', () => {
  const chrome = source(payload + 'src/main/java/app/operit/uiserver/WindowChrome.java');
  assert.doesNotMatch(chrome, /\b(?:TextView|Button)\b|\bTypeface\.create\w*\s*\(/);
});

/** Reads each side of an Android build, Binder or JNI contract. */
function source(path) { return readFileSync(new URL(path, root), 'utf8'); }

test('the independent DEX payload is built and embedded without installed Android components', () => {
  const settings = source('apps/flutter/app/android/settings.gradle.kts');
  const gradle = source('apps/flutter/app/android/app/build.gradle.kts');
  const module = source(payload + 'build.gradle.kts');
  assert.match(settings, /project\(":windowServer"\)\.projectDir = file\("\.\.\/\.\.\/\.\.\/\.\.\/tools\/apps\/builtin\/android-ui-server"\)/);
  assert.match(gradle, /"path" to ":windowServer"/);
  assert.match(gradle, /rename \{ "operit-ui-server\.jar" \}/);
  assert.match(module, /SingleArtifact\.APK/);
  assert.match(module, /isMinifyEnabled = false/);
  assert.doesNotMatch(source(payload + 'src/main/AndroidManifest.xml'), /<(?:service|provider|activity|receiver)\b/);
  const client = source(android + 'AndroidUiServer.kt');
  assert.match(client, /assets\.open\("companions\/operit-ui-server\.jar"\)/);
  assert.match(client, /\/data\/local\/tmp\/operit-ui-/);
  assert.match(client, /chmod 444/);
  assert.match(client, /Process\.is64Bit\(\)/);
  assert.doesNotMatch(client, /sourceDir|AccessibilityService|ContentResolver|su 2000|requestPermission\(/);
});

test('automation completion releases hosted displays without needing an accessibility connection or restarting the server', () => {
  const owner = source(android + 'AndroidUiAutomation.kt');
  const client = source(android + 'AndroidUiServer.kt');
  const main = source(payload + 'src/main/java/app/operit/uiserver/UiServerMain.java');
  const clear = owner.slice(owner.indexOf('if (operation == "focus_window"'), owner.indexOf('val hosted = uiServer.windows()', owner.indexOf('private fun executeOperation')));
  assert.match(clear, /optBoolean\("close_windows", false\)\) uiServer\.closeWindows\(\)/);
  assert.match(clear, /selectedWindowId = null/);
  const release = client.slice(client.indexOf('fun closeWindows()'), client.indexOf('/** Disposes windows'));
  assert.match(release, /server\?\.let \{ call\(it, JSONObject\(\)\.put\("operation", "close_windows"\)\) \}/);
  assert.doesNotMatch(release, /requireServer\(|shutdown|server = null/);
  const dispatch = main.slice(main.indexOf('if (operation.equals("close_windows"))'), main.indexOf('} else if (operation.equals("close_package"))'));
  assert.match(dispatch, /new ArrayList<>\(windows\.values\(\)\)\) window\.close\(\)/);
  assert.match(client, /endpoint\.protocolVersion == 4/);
  assert.match(main, /getProtocolVersion\(\) \{ checkCaller\(\); return 4; \}/);
});

test('Root and Shizuku use the existing Host shell identity boundary before the payload starts Binder', () => {
  const client = source(android + 'AndroidUiServer.kt');
  assert.match(client, /AndroidPrivilegedCommandExecutor\.execute\(context, target/);
  assert.match(client, /rootExecutionSettings\(context\)/);
  assert.match(client, /chown 2000:2000/);
  const main = source(payload + 'src/main/java/app/operit/uiserver/UiServerMain.java');
  assert.match(client, /target == AndroidPrivilegedCommandTarget\.Shizuku\) executable/);
  assert.match(client, /liboperit_shizuku\.so.*--exec-shell \$executable/);
  assert.match(client, /\$launcher \/ app\.operit\.uiserver\.UiServerMain/);
  assert.doesNotMatch(main, /restartAsShell|System\.load\(/);
  assert.match(main, /args\.length != 3/);
  assert.match(main, /Process\.myUid\(\) != 2000 \|\| Os\.getgid\(\) != 2000/);
  const starter = source('tools/apps/builtin/android-shizuku/src/main/cpp/starter.cpp');
  assert.match(starter, /"--exec-shell"\)\) \{[\s\S]*?return 126;\s*\}\s*enter_shell\(\);\s*execv\(argv\[2\], argv \+ 2\);\s*fail\("exec shell process"\)/);
  assert.match(starter, /setuid\(2000\)[\s\S]*write\(fd, context, sizeof\(context\)\) != sizeof\(context\)\) fail\(/);
  assert.match(starter, /read\(fd, actual,[\s\S]*strcmp\(actual, context\)[^}]*_exit\(126\)/);
  assert.doesNotMatch(source('apps/flutter/native/operit-flutter-bridge/src/AndroidJni.rs'), /UiServerMain_restartAsShell/);
});

test('the tmp process owns direct Surfaces and preserves full native event streams', () => {
  const directory = new URL(payload + 'src/main/java/app/operit/uiserver/', root);
  const java = readdirSync(directory).filter(name => name.endsWith('.java') && !['ShellUiAutomation.java', 'DisplayOutput.java'].includes(name))
    .map(name => readFileSync(new URL(name, directory), 'utf8')).join('\n');
  assert.doesNotMatch(java, /MediaCodec|ImageReader|Bitmap|VideoSink|Base64/);
  assert.match(java, /createVirtualDisplay\([\s\S]*?output\.surface\(\), flags\)/);
  assert.match(java, /MotionEvent\.obtain\(original\)/);
  assert.match(java, /event\.transform\(matrix\)/);
  assert.match(java, /setDisplay\.invoke\(event, displayId\)/);
  assert.match(java, /ACTION_DOWN, KeyEvent\.ACTION_UP/);
  assert.match(java, /setDisplayImePolicy/);
  assert.match(java, /setShouldShowIme/);
});

test('hosted displays request trust, an independent power group and local IME only with the shell grant', () => {
  const window = source(payload + 'src/main/java/app/operit/uiserver/DisplayWindow.java');
  const create = window.slice(window.indexOf('private void createDisplay()'), window.indexOf('public void surfaceCreated'));
  assert.match(create, /trusted = context\.checkSelfPermission\("android\.permission\.ADD_TRUSTED_DISPLAY"\)\s*== PackageManager\.PERMISSION_GRANTED/);
  assert.match(create, /VIRTUAL_DISPLAY_FLAG_OWN_CONTENT_ONLY\s*\| SUPPORTS_TOUCH \| DESTROY_CONTENT_ON_REMOVAL;/);
  assert.match(create, /if \(trusted\) \{[^}]*flags \|= TRUSTED;[^}]*OWN_DISPLAY_GROUP[^}]*OWN_FOCUS;/);
  assert.match(create, /createVirtualDisplay\([\s\S]*if \(!trusted\) return;[\s\S]*newWakeLock[\s\S]*setDisplayImePolicy[\s\S]*setShouldShowIme/);
});

test('Android 12 preview projects the exact hosted stack and releases it before display teardown', () => {
  const window = source(payload + 'src/main/java/app/operit/uiserver/DisplayWindow.java');
  const create = window.slice(window.indexOf('public void surfaceCreated'), window.indexOf('public void surfaceChanged'));
  const destroy = window.slice(window.indexOf('public void surfaceDestroyed'), window.indexOf('private void detachProjection'));
  const close = window.slice(window.indexOf('void close()'));
  assert.match(create, /SDK_INT == 31 \|\| Build\.VERSION\.SDK_INT == 32/);
  assert.match(create, /detachProjection\(\);[\s\S]*new Rect\(0, 0, displayWidth, displayHeight\)/);
  assert.match(create, /projectLayerStack\(display\.getDisplay\(\),\s*holder\.getSurface\(\), Surface\.ROTATION_0, bounds, bounds\)/);
  assert.match(create, /else \{\s*output\.attachPreview/);
  assert.match(destroy, /detachProjection\(\);/);
  assert.match(close, /detachProjection\(\);[\s\S]*releasing\.release\(\)/);
  assert.doesNotMatch(create, /DEFAULT_DISPLAY|\.setSurface\(|getSurface\(\)\.release/);
});

test('hosted snapshots read the live projection and reject stale preview generations', () => {
  const dir = payload + 'src/main/java/app/operit/uiserver/';
  const main = source(dir + 'UiServerMain.java');
  const shell = source(dir + 'ShellUiAutomation.java');
  const window = source(dir + 'DisplayWindow.java');
  assert.match(main, /params\.has\("window_id"\) \? null\s*: windows\.get\(params\.optInt\("display_id", -1\)\)/);
  assert.match(main, /hosted\.previewForCapture\(\);\s*worker\.execute\(\(\) -> automation\.capture\(request, worker, preview,/);
  assert.match(window, /previewProjection = ShellDisplayMirror\.projectLayerStack[\s\S]*preview = new Preview\(displayId\(\), holder\.getSurface\(\)\)/);
  assert.match(window, /preview\.detached = true;\s*preview = null;/);
  assert.match(shell, /target\.display != preview\.displayId/);
  const copy = shell.slice(shell.indexOf('private CompletableFuture<Void> capturePreview('), shell.indexOf('private static Bitmap readFrame('));
  assert.match(copy, /PixelCopy\.request\(preview\.surface, image,/);
  assert.match(copy, /PixelCopy\.ERROR_SOURCE_NO_DATA[\s\S]*postDelayed/);
  assert.match(copy, /postDelayed\(timeout, 2000\)/);
  assert.match(copy, /copied\.handleAsync[\s\S]*removeCallbacks\(timeout\)[\s\S]*encodeScreenshot[\s\S]*!preview\.valid\(\)[\s\S]*complete\.accept\(frame, null\)/);
  assert.match(copy, /PixelCopy\.SUCCESS[\s\S]*image\.recycle\(\)/);
  assert.doesNotMatch(copy, /\.(?:get|join|await)\(/);
  assert.doesNotMatch(copy, /projectLayerStack|createDisplay|ImageReader|captureDisplay\(/);
});

test('hosted output survives preview destruction without CPU pixel transport or display replacement', () => {
  const window = source(payload + 'src/main/java/app/operit/uiserver/DisplayWindow.java');
  const output = source(payload + 'src/main/java/app/operit/uiserver/DisplayOutput.java');
  assert.match(output, /ImageFormat\.PRIVATE, 2, HardwareBuffer\.USAGE_GPU_SAMPLED_IMAGE/);
  assert.match(output, /image\.close\(\)/);
  assert.doesNotMatch(output, /getPlanes|getHardwareBuffer|Bitmap|ByteBuffer|USAGE_CPU/);
  assert.match(output, /transaction\.reparent\(mirror, parent\)\.setVisibility\(mirror, true\)\.apply\(\)/);
  assert.match(window, /output\.attachPreview\(displayId\(\), surface\.getSurfaceControl\(\)\)/);
  const destroy = window.slice(window.indexOf('void surfaceDestroyed'), window.indexOf('/** Starts or brings'));
  assert.match(destroy, /output\.detachPreview\(\)/);
  assert.doesNotMatch(window, /display\.setSurface\(/);
  assert.doesNotMatch(destroy, /display\.release|output\.close/);
});

test('sessions wake without blanking the panel or forcing sleep and preserve secure keyguard policy', () => {
  const power = source(payload + 'src/main/java/app/operit/uiserver/ShellDisplayPower.java');
  const main = source(payload + 'src/main/java/app/operit/uiserver/UiServerMain.java');
  assert.match(power, /primary\.getState\(\) == Display\.STATE_OFF/);
  assert.doesNotMatch(power, /setDisplayPowerMode|getPhysicalDisplayToken|goToSleep/);
  assert.match(power, /awake != null && keyguard\.isKeyguardLocked\(\) && !keyguard\.isKeyguardSecure\(\)/);
  assert.match(power, /main\.postDelayed\(poll, 32\)/);
  assert.doesNotMatch(power, /Thread\.sleep|\.await\(|synchronized/);
  assert.match(main, /case "prepare_surface_video": case "check_surface_video": lease = "video"/);
  assert.match(main, /displayPower\.release\("manual"\)/);
  assert.match(main, /displayPower\.release\("video"\)/);
  assert.match(main, /displayPower\.close\(/);
});

test('ordinary UI requests release distinct power leases without an explicit automation completion', () => {
  const main = source(payload + 'src/main/java/app/operit/uiserver/UiServerMain.java');
  const prepare = main.slice(main.indexOf('private void prepareAutomation('), main.indexOf('private void respondAutomation('));
  assert.match(prepare, /default: lease = "request:" \+ java\.util\.UUID\.randomUUID\(\); break;/);
  assert.match(prepare, /case "begin_surface_control": case "interact_surface": lease = "manual"/);
  assert.match(prepare, /case "prepare_surface_video": case "check_surface_video": lease = "video"/);
  const response = main.slice(main.indexOf('private void automationResponse('), main.indexOf('private void videoSurface('));
  assert.match(response, /finally \{\s*boolean failed = !succeeded;\s*main\.post\(\(\) -> \{\s*if \(lease != null && lease\.startsWith\("request:"\)\) displayPower\.release\(lease\);/);
  for (const path of [
    payload + 'src/main/java/app/operit/uiserver/UiServerMain.java',
    payload + 'src/main/java/app/operit/uiserver/ShellUiAutomation.java',
    android + 'AndroidUiServer.kt',
    android + 'AndroidUiAutomation.kt',
  ]) {
    assert.doesNotMatch(source(path), /end_ui_operation|finishAutomation|lease = "automation"|displayPower\.release\("automation"\)/);
  }
});

test('idle display sessions do not undo a user screen-off transition', () => {
  const power = source(payload + 'src/main/java/app/operit/uiserver/ShellDisplayPower.java');
  const changed = power.slice(power.indexOf('@Override public void onDisplayChanged('), power.indexOf('@Override public void onDisplayAdded('));
  assert.match(changed, /id == Display\.DEFAULT_DISPLAY && failure == null && !ready\.isEmpty\(\)\) advance\(\)/);
  assert.doesNotMatch(changed, /leases\.isEmpty/);
});

test('nonce, caller identity and Binder death bind all windows to one live owner', () => {
  const client = source(android + 'AndroidUiServer.kt');
  const main = source(payload + 'src/main/java/app/operit/uiserver/UiServerMain.java');
  assert.match(client, /intent\.getStringExtra\("nonce"\) != nonce/);
  assert.match(client, /Manifest\.permission\.DUMP/);
  assert.match(client, /endpoint\.attach\(owner, AndroidWindowSession\.forServer\(endpoint\.asBinder\(\)\)\)/);
  const session = source('apps/flutter/app/android/app/src/main/java/app/operit/AndroidWindowSession.java');
  assert.match(session, /Build\.VERSION\.SDK_INT == Build\.VERSION_CODES\.R/);
  assert.match(session, /Binder\.getCallingUid\(\) != 2000 \|\| !server\.isBinderAlive\(\)/);
  assert.match(session, /session\.transact\(code, data, reply, flags\)/);
  assert.match(main, /Binder\.getCallingUid\(\) != ownerUid/);
  assert.match(main, /token\.linkToDeath\(death, 0\)/);
  assert.match(main, /DeathRecipient death = \(\) -> main\.post\(this::shutdown\)/);
  assert.match(main, /15000/);
  assert.match(main, /window\.close\(\)/);
});

test('the standalone renderer reuses the registered owner window session on Android 15', () => {
  const context = source(payload + 'src/main/java/app/operit/uiserver/ShellContext.java');
  const window = source(payload + 'src/main/java/app/operit/uiserver/DisplayWindow.java');
  const client = source(android + 'AndroidUiServer.kt');
  assert.match(context, /ownerInfo\.uid != ownerUid/);
  assert.match(context, /"sWindowSession", standalone/);
  assert.match(context, /getSystemPreinstalledFontConfigFromLegacyXml/);
  assert.match(window, /layout\.packageName = viewContext\.getPackageName\(\)/);
  assert.match(client, /Settings\.canDrawOverlays\(context\)/);
  assert.doesNotMatch(window, /TYPE_SYSTEM_DIALOG/);
});

test('standalone input uses native window channels without application gesture hooks or vendor fields', () => {
  const context = source(payload + 'src/main/java/app/operit/uiserver/ShellContext.java');
  const receiver = source(payload + 'src/main/java/app/operit/uiserver/WindowInputReceiver.java');
  const window = source(payload + 'src/main/java/app/operit/uiserver/DisplayWindow.java');
  assert.match(context, /INPUT_FEATURE_NO_INPUT_CHANNEL/);
  assert.match(context, /parameters\[index\] == InputChannel\.class/);
  assert.match(context, /method\.invoke\(session, arguments\)/);
  assert.match(receiver, /extends InputEventReceiver/);
  assert.match(receiver, /root\.dispatchTouchEvent\(motion\)/);
  assert.match(receiver, /finally \{\s*finishInputEvent\(event, handled\)/);
  assert.match(receiver, /consumeBatchedInputEvents\(frameTimeNanos\)/);
  assert.match(window, /receiver\.dispose\(\)/);
  assert.match(source(payload + 'build.gradle.kts'), /compileOnly\(files\(frameworkStubJar/);
  assert.doesNotMatch(context + receiver, /Oplus|oplus|OnePlus|mInputEventReceiver|mInputChannel|mViewRootImplExt/);
});

test('standalone rendering initializes platform libraries and uses public display metrics', () => {
  const context = source(payload + 'src/main/java/app/operit/uiserver/ShellContext.java');
  const main = source(payload + 'src/main/java/app/operit/uiserver/UiServerMain.java');
  assert.ok(main.indexOf('"setArgV0", String.class') < main.indexOf('Looper.prepare();'));
  assert.match(context, /set\(bindClass, bind, "processName", PROCESS_NAME\)/);
  assert.match(context, /ZygoteInit.*getDeclaredMethod\("preloadSharedLibraries"\)/);
  assert.match(context, /getMethod\("setBounds", Rect\.class\)\.invoke\(window, bounds\);\s*if \(Build\.VERSION\.SDK_INT >= Build\.VERSION_CODES\.S\) \{\s*window\.getClass\(\)\.getMethod\("setMaxBounds", Rect\.class\)/);
  assert.match(context, /getMaximumWindowMetrics\(\)/);
  assert.match(context, /getInsetsIgnoringVisibility\(WindowInsets\.Type\.systemBars\(\) \| WindowInsets\.Type\.displayCutout\(\)\)/);
  assert.doesNotMatch(context, /calculateInsets|ApplicationSharedMemory/);
});

test('ordinary launch and window selection share the existing public abstraction', () => {
  const packages = source(android + 'AndroidPackageOperations.kt');
  assert.match(packages, /NameNotFoundException[\s\S]*installed but disabled[\s\S]*no available launcher activity/);
  assert.match(source(android + 'AndroidPackageOperations.kt'), /uiAutomation\.launch\(component\.flattenToString\(\)\)/);
  const host = source(android + 'AndroidUiAutomation.kt');
  assert.match(host, /uiServer\.launch\(component\)/);
  assert.match(host, /it\.getInt\("displayId"\) == window\.getInt\("displayId"\)/);
  assert.match(host, /it\.getString\("windowId"\) == targetId/);
  assert.match(host, /parameters\.put\("display_id", displayId\)/);
  assert.match(host, /result\.put\("windowId", targetId\)/);
  assert.match(host, /operation == "get_page_info" && targetId != null\) selectedWindowId = targetId/);
  assert.match(host, /overlay\.remove\("displayId"\)/);
  assert.match(host, /hosted\.values\.any \{ it\.getString\("windowId"\) == selectedWindowId \} -> "selected"/);
  assert.match(host, /!uiServer\.isAuthorized\(\) -> "unavailable"/);
  assert.match(host, /\.put\("virtualDisplay", virtualDisplay\)/);
  const service = source('tools/apps/builtin/android-accessibility/src/main/kotlin/app/operit/accessibility/UiAccessibilityService.kt');
  assert.match(service, /it\.isActive && displayIdOf\(it\) == displayId/);
  assert.match(service, /builder\.setDisplayId\(displayId\)/);
  for (const path of [
    'core/crates/foundation/host-contract/src/UiAutomation.rs',
    'core/crates/plugin/sdk/src/js_sdk/ui.rs',
    'plugins/packages/buildin/automatic_ui_base/src/tools.ts',
  ]) {
    assert.doesNotMatch(source(path), /[Oo]penVirtualWindow|open_virtual_window|close_virtual_window|UiVirtualWindowTransport|is_virtual|isVirtual/);
  }
});

test('Android automation targets the display without restoring or gating its minimized preview', () => {
  const host = source(android + 'AndroidUiAutomation.kt');
  const route = host.slice(host.indexOf('val virtual = hosted.values.singleOrNull'), host.indexOf('val result = readProviderResponse(JSONObject().put("operation", operation)'));
  assert.match(route, /if \(virtual != null\) \{\s*(?:\/\/[^\n]+\s*)?if \(operation == "focus_window"\) \{\s*selectedWindowId = checkNotNull\(targetId\)\s*return@synchronized JSONObject\(\)/);
  assert.match(host, /maxByOrNull \{ it.getInt\("applicationLayer"\) \}[\s\S]*overlay\.put\("packageName", pkg\)\.put\("title"/);
  assert.match(host, /window.remove\("applicationLayer"\)/);
  assert.match(route, /parameters\.put\("display_id", displayId\)/);
  assert.doesNotMatch(route, /isMinimized|uiServer\.control\("focus"/);
  const main = source(payload + 'src/main/java/app/operit/uiserver/UiServerMain.java');
  const reuse = main.slice(main.indexOf('if (window.packageName.equals(packageName))'), main.indexOf('DisplayWindow window = new DisplayWindow'));
  assert.match(reuse, /window\.launch\(component\)/);
  assert.doesNotMatch(reuse, /window\.raise\(\)/);
});

test('authorized shell automation uses a private streamed endpoint and never requires the companion or overlay', () => {
  const host = source(android + 'AndroidUiAutomation.kt');
  const client = source(android + 'AndroidUiServer.kt');
  const setup = source(android + 'AndroidAccessibilitySetup.kt');
  const main = source(payload + 'src/main/java/app/operit/uiserver/UiServerMain.java');
  assert.match(source(payload + 'contract/src/main/aidl/app/operit/windowserver/IUiServer.aidl'), /ParcelFileDescriptor executeAutomation\(String requestJson\)/);
  assert.match(client, /endpoint\.executeAutomation\(request\.toString\(\)\)/);
  assert.doesNotMatch(client.slice(client.indexOf('private fun requireServer()')), /canDrawOverlays/);
  assert.match(host, /if \(privileged\) uiServer\.executeAutomation\(request\)\s+else readResponse\(requireProvider\(\), request\)/);
  assert.doesNotMatch(host.slice(host.indexOf('private fun readSelectedProvider'), host.indexOf('private fun readResponse')), /catch|runCatching/);
  assert.match(host, /manualPrivileged \?: uiServer\.isAuthorized\(\)/);
  assert.match(setup, /if \(hasPrivilegedAutomation\(\)\) return "Satisfied"/);
  assert.match(setup, /if \(hasPrivilegedAutomation\(\)\) \{ complete\(null\); return \}/);
  assert.match(main, /ParcelFileDescriptor\.createPipe\(\)/);
  assert.match(main, /\? captureWorker : automationWorker/);
});

test('one page read waits only for a live virtual display to publish its next root', () => {
  const main = source(payload + 'src/main/java/app/operit/uiserver/UiServerMain.java');
  const shell = source(payload + 'src/main/java/app/operit/uiserver/ShellUiAutomation.java');
  const read = shell.slice(shell.indexOf('JSONObject pageSnapshot('), shell.indexOf('private AccessibilityNodeInfo root('));
  assert.match(read, /hosted = id == null && display != Display\.DEFAULT_DISPLAY/);
  assert.match(read, /hosted && screen == null/);
  assert.match(read, /root\.getBoundsInScreen\(bounds\)/);
  assert.match(read, /!viewport\.contains\(bounds\) && !bounds\.contains\(viewport\)/);
  assert.match(read, /if \(timedOut\).*did not settle/);
  assert.match(read, /has no UI tree/);
  assert.match(read, /Build\.VERSION\.SDK_INT >= 34\) semantic\(\)\.clearCache\(\)/);
  assert.ok(read.indexOf('contains(bounds)') < read.indexOf('node(root, target.origin)'));
  assert.match(read, /selectWindow\(windows, id, display\)/);
  assert.match(read, /window\.getRoot\(\)/);
  assert.equal(read.match(/windows\(\)/g)?.length, 1);
  assert.equal(read.match(/if \(hosted && !timedOut\) return null/g)?.length, 2);
  assert.match(main, /"get_page_info"\.equals\(request\.optString\("operation"\)\)/);
  const pending = main.slice(main.indexOf('private void schedulePage('), main.indexOf('private void automationResponse('));
  assert.match(pending, /SystemClock\.uptimeMillis\(\) >= deadline/);
  assert.match(pending, /main\.postDelayed\(\(\) -> schedulePage\(request, output, lease, deadline\)/);
  assert.doesNotMatch(pending, /Thread\.sleep|automation\.execute/);
});

test('a shell tap posts an ordered down and up without a hold interval', () => {
  const shell = source(payload + 'src/main/java/app/operit/uiserver/ShellUiAutomation.java');
  const gesture = shell.slice(shell.indexOf('private void gesture('), shell.indexOf('private void touch('));
  const tap = gesture.slice(gesture.indexOf('if (operation.equals("tap"))'), gesture.indexOf('long duration ='));
  assert.match(tap, /ACTION_DOWN, down, start\[0\], start\[1\][\s\S]+ACTION_UP, down, start\[0\], start\[1\][\s\S]+return;/);
  assert.doesNotMatch(tap, /sleep|wait\(/);
  assert.match(gesture, /swipe \? parameters\.getLong\("duration"\) : 600/);
});

test('shell input preserves exact displays, native hover and physical state without an accessibility gesture dependency', () => {
  const shell = source(payload + 'src/main/java/app/operit/uiserver/ShellUiAutomation.java');
  assert.match(shell, /UiAutomation\.FLAG_DONT_SUPPRESS_ACCESSIBILITY_SERVICES/);
  assert.match(shell, /new HandlerThread\("operit-ui-events"\)/);
  assert.match(shell, /getWindowsOnAllDisplays\(\)/);
  assert.match(shell, /if \(first\) mouse\(pointerDisplay, MotionEvent\.ACTION_DOWN/);
  assert.match(shell, /MotionEvent\.ACTION_HOVER_MOVE : MotionEvent\.ACTION_MOVE/);
  assert.match(shell, /input\.send\(event, display\)/);
  assert.match(shell, /key\(keyboardDisplay, code, false\)/);
  assert.doesNotMatch(shell, /dispatchGesture|GestureDescription|extends AccessibilityService|takeScreenshot\(/);
  const nativeTarget = shell.slice(shell.indexOf('private Target target('), shell.indexOf('private Target semanticTarget('));
  assert.match(nativeTarget, /return new Target\(display,/);
  assert.match(shell, /captureDisplay\.invoke\(manager, target\.display, null, listener\)/);
  assert.match(shell, /getDisplay\(target\.display\)[\s\S]*ShellDisplayMirror\.projectLayerStack\(screen, reader\.getSurface\(\), Surface\.ROTATION_0, bounds, bounds\)/);
  assert.doesNotMatch(shell, /getMethod\("(?:mirrorDisplay|captureLayers)"/);
  assert.match(shell, /node\.isPassword\(\) \? JSONObject\.NULL/);
});

test('device smoke coverage can exercise the privileged endpoint with no installed companion', () => {
  const fixture = source('tools/tests/fixtures/android_window_smoke/SmokeActivity.java');
  const driver = source('tools/tests/run_android_window_smoke.py');
  assert.match(fixture, /server\.executeAutomation\(request\)/);
  assert.doesNotMatch(fixture, /IUiAutomationProvider|bindService|app\.operit\.accessibility/);
  assert.match(driver, /parser\.add_argument\("--automation", action="store_true"\)/);
  assert.doesNotMatch(driver, /accessibilityCompanion\/generated/);
});

test('shell semantics accept existing window snapshots without requiring a change event', () => {
  const shell = source(payload + 'src/main/java/app/operit/uiserver/ShellUiAutomation.java');
  assert.match(shell, /AccessibilityEvent\.TYPE_WINDOWS_CHANGED\) windowsReady\.countDown\(\)/);
  assert.match(shell, /if \(!hasWindows\(created\)\) windowsReady\.await\(5, TimeUnit\.SECONDS\)/);
  assert.ok(shell.indexOf('windowsReady.await(') < shell.indexOf('automation = created;'));
  assert.doesNotMatch(shell, /Android did not publish the initial interactive window set/);
  assert.match(shell, /connection\.getWindowsOnAllDisplays\(\)/);
  const snapshot = shell.slice(shell.indexOf('private static boolean hasWindows('), shell.indexOf('/** Dispatches'));
  assert.match(snapshot, /window\.recycle\(\)/);
});

test('shell framework services receive a container-free application context with shell app-op identity', () => {
  const context = source(payload + 'src/main/java/app/operit/uiserver/ShellContext.java');
  assert.match(context, /getDeclaredMethod\("createAppContext", threadClass,/);
  assert.match(context, /createAppContext\.invoke\(null, thread, packageInfo\.get\(shellPackage\)\)/);
  assert.match(context, /!"com\.android\.shell"\.equals\(shell\.getOpPackageName\(\)\)/);
  assert.ok(context.indexOf('createAppContext.invoke(') < context.indexOf('shell.createDisplayContext('));
});

test('shell semantics preserve the current editor caret', () => {
  const shell = source(payload + 'src/main/java/app/operit/uiserver/ShellUiAutomation.java');
  assert.match(shell, /node\.isShowingHintText\(\) \? "" : text\(node\.getText\(\)\)/);
  assert.match(shell, /int start = current\.isEmpty\(\) \? 0/);
  assert.match(shell, /if \(!node\.refresh\(\)\)/);
  assert.match(shell, /if \(node\.getTextSelectionStart\(\) != caret \|\| node\.getTextSelectionEnd\(\) != caret\)/);
});

test('failed privilege bootstrap does not deploy or clean an uncreated directory', () => {
  const client = source(android + 'AndroidUiServer.kt');
  assert.match(client, /var directoryCreated = false/);
  assert.ok(client.indexOf('command(target, "mkdir') < client.indexOf('directoryCreated = true'));
  assert.match(client, /if \(directoryCreated\) try \{/);
  const transport = source(android + 'AndroidTerminalPrivileges.kt');
  assert.match(transport, /ready\.cancel\(false\)/);
  assert.match(transport, /pending\.remove\(nonce\)/);
  assert.match(transport, /\.newProcess\(/);
});

test('authorized physical display video reaches the GPU through shell without projection consent', () => {
  const owner = source(android + 'AndroidUiAutomation.kt');
  const selection = owner.slice(owner.indexOf('val hosted = target?.let'), owner.indexOf('"update_surface_video" ->'));
  assert.match(selection, /hosted != null \|\| uiServer\.isAuthorized\(\)/);
  assert.ok(selection.indexOf('uiServer.prepareVideo(target)') < selection.indexOf('val manager = projection()'));
  assert.match(selection, /uiServer\.detachVideoSurface\(source\.getString\("windowId"\)\)/);
  const video = source(android + 'AndroidDisplayVideo.kt');
  assert.match(video, /server\.attachVideoSurface\(windowId, gpu\.surface\)/);
  assert.match(video, /ProjectionVideoEncoder\(context, gpu, bounds, config\)/);
  assert.match(video, /if \(shellVideo\) server\.checkVideo\(windowId\)/);
  const mirror = source(payload + 'src/main/java/app/operit/uiserver/ShellDisplayMirror.java');
  assert.doesNotMatch(mirror, /import .*MediaProjection|ImageReader|Bitmap|captureLayers|captureDisplay/);
  assert.match(mirror, /setDisplayIdToMirror", int\.class\)\.invoke\(builder, displayId\)/);
  assert.match(mirror, /setDisplayLayerStack/);
  assert.match(mirror, /destroyDisplay/);
  const shell = source(payload + 'src/main/java/app/operit/uiserver/ShellUiAutomation.java');
  assert.match(shell, /current\.display != source\.target\.display \|\| !current\.bounds\.equals\(source\.target\.bounds\)/);
  const main = source(payload + 'src/main/java/app/operit/uiserver/UiServerMain.java');
  assert.match(main, /automation\.closeVideoSurfaces\(\)/);
});


test('selection validates identity without focusing arbitrary controls and guards display input', () => {
  const shell = source(payload + 'src/main/java/app/operit/uiserver/ShellUiAutomation.java');
  const service = source('tools/apps/builtin/android-accessibility/src/main/kotlin/app/operit/accessibility/UiAccessibilityService.kt');
  assert.match(shell, /Target target = target\(parameters\);[\s\S]*case "focus_window": break;/);
  assert.doesNotMatch(shell, /focusNode\(/);
  assert.match(shell, /target.id != null && !target.focused/);
  assert.match(service, /"focus_window" -> withWindow\(windowId, displayId\)/);
  for (const src of [shell,service]) assert.match(src, /visible.contains/);
  assert.match(shell, /failure != null && !stopping\) capture\(request, worker, null, complete\)/);
});
