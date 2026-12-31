import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import test from 'node:test';

// These checks inspect authoritative source contracts; they do not execute the Rust backend.
const here = dirname(fileURLToPath(import.meta.url));
const repository = resolve(here, '../../../../../../..');
const manager = readFileSync(resolve(here, 'ThemeConfigManager.rs'), 'utf8');
const validator = readFileSync(resolve(here, 'ThemePreferenceSnapshot.rs'), 'utf8');
const rustTests = readFileSync(resolve(here, 'ThemeConfigManager.tests.rs'), 'utf8');
const preferences = readFileSync(resolve(here, 'UserPreferencesManager.rs'), 'utf8');
const fixture = JSON.parse(readFileSync(resolve(here, 'theme_snapshot_fixture.json'), 'utf8'));
const dart = readFileSync(resolve(repository, 'apps/flutter/packages/operit_ui/lib/src/model/theme_preference_snapshot.dart'), 'utf8');
const reader = readFileSync(resolve(repository, 'apps/flutter/app/lib/data/preferences/UserPreferencesManager.dart'), 'utf8');
const surfaces = readFileSync(resolve(repository, 'apps/flutter/packages/operit_ui/lib/src/model/theme_surface_style.dart'), 'utf8');
const appearanceUi = readFileSync(resolve(repository, 'apps/flutter/app/lib/ui/features/settings/appearance/AppearanceSettingsPanel.dart'), 'utf8');
const bubbleUi = readFileSync(resolve(repository, 'apps/flutter/app/lib/ui/features/settings/appearance/BubbleImageAdjustEditor.dart'), 'utf8');
const application = readFileSync(resolve(repository, 'core/crates/runtime/application/src/core/application/OperitApplication.rs'), 'utf8');
const modules = readFileSync(resolve(here, 'mod.rs'), 'utf8');
const store = readFileSync(resolve(repository, 'core/crates/persistence/store/src/PreferencesDataStore.rs'), 'utf8');
const paths = readFileSync(resolve(repository, 'core/crates/foundation/host-contract/src/RuntimeStorageLayout.rs'), 'utf8');
const factoryScanner = readFileSync(resolve(repository, 'core/crates/proxy/scan/src/build_scanner.rs'), 'utf8');

const jsonStart = dart.indexOf('Map<String, Object?> toJson()');
const jsonEnd = dart.indexOf('factory ThemePreferenceSnapshot.fromJson');
assert.ok(jsonStart >= 0 && jsonEnd > jsonStart);
const surfaceKeys = [...surfaces.matchAll(/\w+\(\s*'([A-Za-z]+)',\s*'([^']+)'/g)].map(match => match[1]);
const dartKeys = [...dart.slice(jsonStart, jsonEnd).matchAll(/'([A-Za-z]+)'\s*:/g)].map(match => match[1]).concat(surfaceKeys);
const dartTypes = new Map([...dart.slice(0, jsonStart).matchAll(/final (\w+\??) (\w+);/g)].map(match => [match[2], match[1]]));
const dartConstants = new Map([...reader.matchAll(/static const String (\w+)\s*=\s*'([^']*)';/g)].map(match => [match[1], match[2]]));
const fields = [...validator.slice(0, validator.indexOf('/// Enumerates the declared ordinary appearance fields')).matchAll(/SnapshotField\s*\{\s*json_key:\s*"([^"]+)",\s*preference_key:\s*"([^"]+)",\s*kind:\s*(FieldKind::(?:\w+\([^)]*\)|Number\s*\{[^}]*\}|\w+))/g)].map(match => ({
  name: match[1],
  preferenceKey: match[2],
  rule: match[3],
}));

/// Extracts one Rust function body without treating quoted strings or comments as block delimiters.
function body(source, name) {
  const match = new RegExp(`\\bfn\\s+${name}(?:<[^\\n]*>)?\\s*\\(`).exec(source);
  assert.ok(match, `missing function ${name}`);
  const start = source.indexOf('{', match.index + match[0].length);
  let depth = 0;
  let quoted = false;
  let comment = false;
  for (let index = start; index < source.length; index += 1) {
    const ch = source[index];
    if (comment) {
      if (ch === '\n') comment = false;
      continue;
    }
    if (quoted) {
      if (ch === '\\') index += 1;
      else if (ch === '"') quoted = false;
      continue;
    }
    if (ch === '/' && source[index + 1] === '/') { comment = true; index += 1; continue; }
    if (ch === '"') { quoted = true; continue; }
    if (ch === '{') depth += 1;
    if (ch === '}' && --depth === 0) return source.slice(start + 1, index);
  }
  throw new Error(`unclosed function ${name}`);
}

/// Reads an explicitly declared field rule from the Rust schema table.
function rule(field) {
  const kind = /^FieldKind::(\w+)/.exec(field.rule);
  assert.ok(kind, field.name);
  if (kind[1] === 'Number') {
    const range = /min:\s*(-?[\d.]+),\s*max:\s*([\d.]+|f64::MAX)/.exec(field.rule);
    assert.ok(range, field.name);
    return { kind: kind[1], min: Number(range[1]), max: range[2] === 'f64::MAX' ? Number.MAX_VALUE : Number(range[2]) };
  }
  return { kind: kind[1], allowed: [...field.rule.matchAll(/"([^"]+)"/g)].map(match => match[1]) };
}

/// Verifies one fixture value against source-derived field rules without emulating the Rust repository.
function assertFixtureField(field) {
  assert.ok(Object.hasOwn(fixture, field.name), field.name);
  const value = fixture[field.name];
  const constraint = rule(field);
  switch (constraint.kind) {
    case 'Boolean': assert.equal(typeof value, 'boolean', field.name); break;
    case 'OptionalColor': assert.ok(value === null || (Number.isInteger(value) && value >= 0 && value <= 0xffffffff), field.name); break;
    case 'OptionalString': assert.ok(value === null || typeof value === 'string', field.name); break;
    case 'Enum': assert.ok(constraint.allowed.includes(value), field.name); break;
    case 'Number': assert.ok(typeof value === 'number' && Number.isFinite(value) && value >= constraint.min && value <= constraint.max, field.name); break;
    default: throw new Error(`unrecognized schema rule ${constraint.kind}`);
  }
}

/// Finds one exact field rather than inferring its meaning from partial key matches.
function field(name) {
  const result = fields.find(item => item.name === name);
  assert.ok(result, name);
  return result;
}

/// Checks English documentation on each new Rust function, including test host methods.
function assertRustFunctionDocs(source) {
  source = source.replaceAll('\r\n', '\n');
  const declared = [...source.matchAll(/\bfn\s+(\w+)(?:<[^\n]*>)?\s*\(/g)].map(match => match[1]);
  const documented = [...source.matchAll(/(?:\/\/\/[^\n]*\n\s*)+(?:#\[[^\n]*\]\n\s*)*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+(\w+)(?:<[^\n]*>)?\s*\(/g)].map(match => match[1]);
  assert.deepEqual(documented.sort(), declared.sort());
}

/// Keeps the validator field set exactly equal to the complete Flutter serialization shape.
test('Rust schema matches the shared Flutter wire shape and released fixture', () => {
  assert.equal(new Set(dartKeys).size, dartKeys.length);
  assert.equal(new Set(fields.map(item => item.name)).size, fields.length);
  assert.equal(new Set(fields.map(item => item.preferenceKey)).size, fields.length);
  assert.deepEqual(fields.filter(item => item.name !== 'chatStyle').map(item => item.name).sort(), [...dartKeys].sort());
  const required = validator.slice(validator.indexOf('const SNAPSHOT_FIELDS'), validator.indexOf('const EXTENDED_SNAPSHOT_FIELDS'));
  for (const match of required.matchAll(/json_key:\s*"([^"]+)"/g)) assert.ok(Object.hasOwn(fixture, match[1]), match[1]);
  for (const name of Object.keys(fixture)) field(name);
});

/// Cross-checks ordinary preference mappings using the actual Flutter preference reader.
test('all mappings match the ordinary Flutter reader and preserve legacy bubble key names', () => {
  const start = reader.indexOf('_appearancePreferenceKeys =');
  assert.ok(start >= 0);
  const mappings = new Map([...reader.slice(start, reader.indexOf('\n  };', start)).matchAll(/'([^']+)':\s*'([^']+)'/g)].map(match => [match[1], match[2]]));
  assert.deepEqual([...mappings.keys()].sort(), [...dartKeys].sort());
  for (const item of fields.filter(item => item.name !== 'chatStyle')) assert.equal(item.preferenceKey, mappings.get(item.name), item.name);
  assert.equal(field('bubbleUserRoundedCornersEnabled').preferenceKey, 'bubble_rounded_corners_enabled');
  assert.equal(field('bubbleUserContentPaddingLeft').preferenceKey, 'bubble_content_padding_left');
  assert.equal(field('bubbleUserContentPaddingRight').preferenceKey, 'bubble_content_padding_right');
});

/// Checks declared JSON types against the Flutter snapshot field declarations.
test('every field validation rule matches the Flutter declared wire type', () => {
  for (const item of fields) {
    if (item.name === 'chatStyle') continue;
    const constraint = rule(item);
    const type = surfaceKeys.includes(item.name) ? 'String' : dartTypes.get(item.name);
    switch (type) {
      case 'bool': assert.equal(constraint.kind, 'Boolean', item.name); break;
      case 'int?': assert.equal(constraint.kind, 'OptionalColor', item.name); break;
      case 'double': assert.equal(constraint.kind, 'Number', item.name); break;
      case 'String?': assert.equal(constraint.kind, item.name === 'themePaletteJson' ? 'OptionalPalette' : 'OptionalString', item.name); break;
      case 'String': case 'ThemeMode': assert.equal(constraint.kind, 'Enum', item.name); break;
      default: throw new Error(`unclassified Dart type ${type}`);
    }
  }
});

/// Confirms that the existing ordinary default snapshot is valid under all source-derived constraints.
test('complete ordinary default fixture satisfies types, enums, ranges and repeat intervals', () => {
  for (const item of fields.filter(item => Object.hasOwn(fixture, item.name))) assertFixtureField(item);
  for (const prefix of ['bubbleUser', 'bubbleAi']) {
    for (const axis of ['', 'Y']) {
      assert.ok(fixture[`${prefix}ImageRepeat${axis}End`] >= fixture[`${prefix}ImageRepeat${axis}Start`] + 0.01);
    }
  }
});

/// Locks enum choices to the current ordinary appearance constants rather than plugin-specific values.
test('enum validators match all current ordinary Flutter choices', () => {
  const expected = {
    themeMode: ['system', 'light', 'dark'],
    backgroundMediaType: ['MEDIA_TYPE_IMAGE', 'MEDIA_TYPE_VIDEO'].map(name => dartConstants.get(name)),
    inputStyle: ['INPUT_STYLE_CLASSIC', 'INPUT_STYLE_AGENT'].map(name => dartConstants.get(name)),
    chatStyle: ['CHAT_STYLE_CURSOR', 'CHAT_STYLE_BUBBLE'].map(name => dartConstants.get(name)),
    avatarShape: ['AVATAR_SHAPE_CIRCLE', 'AVATAR_SHAPE_SQUARE'].map(name => dartConstants.get(name)),
  };
  for (const [name, allowed] of Object.entries(expected)) assert.deepEqual(rule(field(name)).allowed, allowed);
  for (const prefix of ['', 'bubbleUser', 'bubbleAi']) {
    const fontType = prefix === '' ? 'fontType' : `${prefix}FontType`;
    const fontName = prefix === '' ? 'systemFontName' : `${prefix}SystemFontName`;
    assert.deepEqual(rule(field(fontType)).allowed, ['FONT_TYPE_SYSTEM', 'FONT_TYPE_FILE', 'FONT_TYPE_DEVICE'].map(name => dartConstants.get(name)));
    assert.equal(rule(field(fontName)).kind, 'OptionalString');
  }
  for (const name of ['bubbleUserImageRenderMode', 'bubbleAiImageRenderMode']) {
    assert.deepEqual(rule(field(name)).allowed, ['BUBBLE_IMAGE_RENDER_MODE_TILED_NINE_SLICE', 'BUBBLE_IMAGE_RENDER_MODE_NINE_PATCH'].map(name => dartConstants.get(name)));
  }
});

/// Cross-checks numeric limits against actual sliders and requires finite nonnegative pixel dimensions.
test('numeric limits include the Flutter sliders without silently clamping input', () => {
  const fontScaleRule = rule(field('fontScale'));
  // The settings slider exposes a conservative readable range; the wire validator stays wider for peer-synced and legacy snapshots.
  assert.match(appearanceUi, /snapshot\.fontScale\.clamp\(0\.85,\s*1\.3\)/);
  assert.ok(fontScaleRule.min <= 0.85 && fontScaleRule.max >= 1.3);
  assert.match(appearanceUi, /snapshot\.backgroundBlurRadius\.clamp\(0(?:\.0)?,\s*40(?:\.0)?\)/);
  assert.match(bubbleUi, /value:\s*_style\.imageScale,\s*min:\s*0\.2,\s*max:\s*3/);
  assert.match(bubbleUi, /double min = 0,\s*double max = 0\.45/);
  assert.match(bubbleUi, /const\s+_bubbleRepeatStartMin\s*=\s*0\.05\s*;/);
  assert.match(bubbleUi, /const\s+_bubbleRepeatStartMax\s*=\s*0\.90\s*;/);
  assert.match(bubbleUi, /min:\s*_bubbleRepeatStartMin,\s*max:\s*_bubbleRepeatStartMax/);
  for (const [name, min, max] of [['backgroundImageOpacity', 0, 1], ['backgroundBlurRadius', 0, 40], ['fontScale', 0.8, 1.5], ['bubbleAiImageScale', 0.2, 3], ['bubbleUserImageCropLeft', 0, 0.45], ['bubbleAiImageRepeatStart', 0.05, 0.9], ['bubbleUserImageRepeatEnd', 0.06, 0.95]]) {
    assert.deepEqual(rule(field(name)), {kind: 'Number', min, max});
  }
  assert.match(body(validator, 'validateField'), /number\.is_finite\(\)\s*&&\s*number\s*>=\s*min\s*&&\s*number\s*<=\s*max/);
  assert.doesNotMatch(validator, /\.clamp\(/);
  assert.match(body(validator, 'validateThemePreferenceSnapshot'), /end_value\s*<\s*start_value\s*\+\s*0\.01/);
});

/// Requires direct mutations to read and validate the current state inside one shared transaction.
test('mutators read and write current state inside one try_edit_result transaction', () => {
  for (const name of ['create', 'update', 'rename', 'delete', 'apply', 'useCustomAppearance']) {
    const code = body(manager, name);
    assert.equal([...code.matchAll(/\.editTheme\(/g)].length, 1, name);
    const transaction = code.indexOf('.editTheme(');
    const read = code.indexOf('readState(preferences)?');
    const write = code.indexOf('writeState(preferences, &state)');
    assert.ok(read > transaction && write > read, name);
    assert.doesNotMatch(code.slice(0, transaction), /data\(|readState\(/, name);
    assert.doesNotMatch(code, /\.edit\(|\.replace\(|\.migrate\(/, name);
  }
  assert.match(body(manager, 'editTheme'), /self\.dataStore\.try_edit_result\([\s\S]*edit\(preferences\)\?/);
  assert.match(body(store, 'try_edit_result_internal'), /let transaction = self\.lockTransaction\(\)\.await;[\s\S]*self\.editOwned[\s\S]*\(transaction, transform, recordSyncOperations\)\.await/);
  assert.match(body(store, 'lockTransaction'), /sharedState[\s\S]*transaction[\s\S]*lock\(/);
  assert.match(body(store, 'editOwned'), /let result = transform\(&mut preferences\)\?/);
});

/// Requires active selection and full ordinary appearance to be committed together without a second ledger.
test('apply, active update and ordinary save commit the full snapshot and named selection together', () => {
  const apply = body(manager, 'apply');
  assert.match(apply, /writeThemePreferenceSnapshot\(preferences, &config\.snapshot\)\?/);
  assert.match(apply, /state\.activeThemeConfigId = Some\(config\.id\.clone\(\)\)/);
  assert.match(body(manager, 'update'), /state\.activeThemeConfigId\.as_deref\(\) == Some\(id\.as_str\(\)\)[\s\S]*writeThemePreferenceSnapshot/);
  assert.match(body(manager, 'saveAppearance'), /\.editTheme\(\|preferences\| commitAppearance\(preferences, &snapshot\)\)/);
  assert.match(body(manager, 'commitAppearance'), /findConfigIndex\(&state, &id\)\?[\s\S]*snapshot: snapshot\.clone\(\)[\s\S]*state\.configs\[index\] = config\.clone\(\)/);
  assert.match(body(manager, 'commitAppearance'), /writeThemePreferenceSnapshot\(preferences, snapshot\)\?/);
  assert.equal([...manager.matchAll(/const\s+[A-Z_]+_KEY:/g)].length, 1);
  assert.match(manager, /const THEME_CONFIG_PREFIX: &str = "theme_config_"/);
  assert.doesNotMatch(manager, /active_snapshot|activeSnapshot|role_theme|group_theme/);
});

/// Checks deletion refusal and explicit custom selection without silent reassignment.
test('active deletion is refused and custom selection is explicit', () => {
  const deletion = body(manager, 'delete');
  assert.ok(deletion.indexOf('Cannot delete active theme configuration') < deletion.indexOf('state.configs.remove(index)'));
  assert.match(deletion, /return Err\(/);
  assert.doesNotMatch(deletion, /state\.activeThemeConfigId\s*=/);
  const custom = body(manager, 'useCustomAppearance');
  assert.match(custom, /state\.activeThemeConfigId = None/);
  assert.doesNotMatch(custom, /\.create\(|\.apply\(/);
});

/// Validates catalog integrity on read and appearance consistency only when committing state.
test('catalog reads allow appearance divergence while writes require synchronized appearance', () => {
  const read = body(manager, 'readState');
  assert.match(read, /validateState\(&state\)\?/);
  assert.doesNotMatch(read, /assertThemePreferenceSnapshot/);
  assert.match(body(manager, 'writeState'), /assertThemePreferenceSnapshot\(preferences,[\s\S]*findConfig\(state, id\)\?/);
});

/// Keeps malformed catalog entries and dangling selections as explicit errors.
test('corrupt catalog and dangling selection remain errors', () => {
  const read = body(manager, 'readState');
  assert.match(read, /serde_json::from_value\(value\.clone\(\)\)\?/);
  assert.match(read, /Some\(value\) => serde_json::from_value::<Option<String>>\(value\.clone\(\)\)\?/);
  assert.match(read, /validateState\(&state\)\?/);
  assert.match(body(manager, 'validateState'), /Duplicate theme configuration identifier/);
  assert.match(body(manager, 'findConfigIndex'), /Theme configuration not found/);
  assert.match(body(validator, 'assertThemePreferenceSnapshot'), /active ordinary preference differs/);
  assert.match(body(validator, 'assertThemePreferenceSnapshot'), /\(Value::Null, Some\(_\)\) =>[\s\S]*active ordinary preference must be absent/);
  assert.match(body(validator, 'validateThemePreferenceSnapshot'), /unknown field/);
  assert.match(body(validator, 'validateThemePreferenceSnapshot'), /missing field/);
  assert.doesNotMatch(manager + validator, /\.unwrap\(|\.expect\(|\.catch\(|defaultRuntimeStorageHost|RuntimeStorePaths::default|CharacterCardManager|HostProvider|PluginStore|target_arch|exec\(/);
  assert.match(manager, /#\[serde\(deny_unknown_fields\)\]/);
});

/// Requires the application factory and all manager instances to share the owning runtime host and ordinary path.
test('factory and manager use the actual runtime-bound ordinary preference host', () => {
  const factory = body(application, 'themeConfigManager');
  assert.match(factory, /self\.hostManager\.runtimeStorageHost\.clone\(\)\.ok_or_else/);
  assert.match(factory, /Ok\(ThemeConfigManager::new\(storageHost\)\)/);
  assert.doesNotMatch(factory, /defaultRuntimeStorageHost|RuntimeStorePaths|UserPreferencesManager::getInstance/);
  assert.match(body(manager, 'new'), /UserPreferencesManager::store\(storageHost\)/);
  assert.match(body(preferences, 'store'), /PreferencesDataStore::newWithStorage\(storage, OperitPaths::USER_PREFERENCES_PATH\)/);
  assert.match(paths, /USER_PREFERENCES_PATH:\s*&str\s*=\s*"runtime\/config\/preferences\/user_preferences\.preferences\.json"/);
  assert.match(modules, /#\[path = "ThemeConfigManager.rs"\]\s*pub mod ThemeConfigManager/);
  assert.match(modules, /pub use ThemeConfigManager::\*/);
  assert.match(factoryScanner, /fn factory_returned_object_type[\s\S]*generic_args\(return_type, "Result"\)/);
});

/// Keeps watch backed by strict shared preference observation rather than an ad hoc catalog event bus.
test('watch derives coherent strict state from the shared dataFlow', () => {
  assert.match(body(manager, 'watch'), /self\.dataStore\s*\.dataFlow\(\)\s*\.mapResult\(\|preferences\| readState\(&preferences\)\)/);
  assert.match(body(store, 'dataFlow'), /preferencesDataStoreFlowObservation/);
  assert.match(body(store, 'editOwned'), /self\.notifyChanged\(\)/);
  assert.match(body(validator, 'writeThemePreferenceSnapshot'), /preferences\.remove\(&stringPreferencesKey\("use_system_theme"\)\)/);
});

/// Ensures all newly added functions are documented and the real-host Rust tests stay available for later execution.
test('functions have English docs and real-host Rust integration tests remain present', () => {
  for (const source of [manager, validator, rustTests]) assertRustFunctionDocs(source);
  assert.ok([...rustTests.matchAll(/^#\[(?:tokio::)?test\]/gm)].length >= 18);
  assert.match(rustTests, /NativeRuntimeStorageHost::new/);
  assert.match(rustTests, /host_write_failure_preserves_committed_state/);
  assert.match(rustTests, /watch_observes_cross_context_commits_once/);
  assert.match(rustTests, /actual_runtime_hosts_isolate_catalogs_and_selection/);
  assert.doesNotMatch(rustTests, /setDefaultRuntimeStorageHost|setDefaultRuntimeStoreRootConfig/);
});
