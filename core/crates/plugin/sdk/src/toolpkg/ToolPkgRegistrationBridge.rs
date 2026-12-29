/// Builds the JavaScript bridge used by a ToolPkg runtime or registration call.
#[allow(non_snake_case)]
pub fn buildToolPkgRegistrationBridgeScript(restrictHostCapabilities: bool) -> String {
    let registrationOnly = if restrictHostCapabilities {
        "true"
    } else {
        "false"
    };
    r#"
    __OPERIT_TOOLPKG_MODULE_EXPORTS__
    __OPERIT_TOOLPKG_WASM_API__
    (function() {
        var root = typeof globalThis !== 'undefined'
            ? globalThis
            : (typeof window !== 'undefined' ? window : this);
        var registrationOnly = __OPERIT_TOOLPKG_REGISTRATION_ONLY__;
        var moduleRefFunctionCounter = 0;
        var capture = {
            marketOrigin: null,
            publicApis: [],
            toolboxUiModules: [],
            uiRoutes: [],
            chatComposerSlots: [],
            navigationEntries: [],
            desktopWidgets: [],
            appLifecycleHooks: [],
            messageProcessingPlugins: [],
            xmlRenderPlugins: [],
            inputMenuTogglePlugins: [],
            chatInputHooks: [],
            chatViewHooks: [],
            chatMessageHooks: [],
            messageTransformHooks: [],
            messageStreamTransforms: [],
            chatLifecycleHooks: [],
            chatMessageMenuItems: [],
            chatRuntimeHooks: [],
            chatResponseHooks: [],
            hostEventHooks: [],
            toolLifecycleHooks: [],
            toolPermissionHooks: [],
            promptInputHooks: [],
            promptHistoryHooks: [],
            promptEstimateHistoryHooks: [],
            systemPromptComposeHooks: [],
            toolPromptComposeHooks: [],
            promptFinalizeHooks: [],
            promptEstimateFinalizeHooks: [],
            summaryGenerateHooks: [],
            coreCommands: [],
            aiProviders: [],
            manifestExtensions: []
        };
        root.__operitToolPkgRegistrationCapture = capture;

        function installGlobal(name, value) {
            var key = String(name || '').trim();
            if (!key || value === undefined) {
                return;
            }
            try { globalThis[key] = value; } catch (_e) {}
            try { window[key] = value; } catch (_e2) {}
        }

        function copyObject(source, excludedKey) {
            var output = {};
            var keys = Object.keys(source || {});
            for (var i = 0; i < keys.length; i += 1) {
                var key = keys[i];
                if (key !== excludedKey) {
                    output[key] = source[key];
                }
            }
            return output;
        }

        /** Requires exact supported navigation surfaces instead of coercing casing or whitespace. */
        function validateNavigationSurface(surface) {
            switch (surface) {
                case 'toolbox':
                case 'main_sidebar_plugins':
                case 'app_bar':
                case 'system_assistant':
                case 'chat_attachments':
                case 'chat_sidebar_tabs':
                case 'chat_input_menu':
                case 'chat_input_menu_sections':
                case 'chat_message_after':
                case 'moss_memory_view':
                case 'workspace':
                case 'workspace_file':
                case 'workspace_home':
                    return;
                default:
                    throw new Error('registerNavigationEntry.surface is unsupported: ' + String(surface));
            }
        }

        /** Identifies surfaces rendered by a package-owned Compose DSL route. */
        function isEmbeddedUiSurface(surface) {
            return surface === 'chat_sidebar_tabs' || surface === 'chat_input_menu' ||
                surface === 'chat_input_menu_sections' || surface === 'chat_message_after' ||
                surface === 'moss_memory_view' ||
                surface === 'workspace' || surface === 'workspace_file' || surface === 'workspace_home';
        }

        /** Requires one already registered package-owned Compose DSL route for an embedded surface. */
        function validateEmbeddedRoute(definition) {
            var owner = resolveCurrentToolPkgTarget();
            if (!owner) throw new Error('registerNavigationEntry.route owner is unavailable for ' + definition.surface);
            if (!definition.route.startsWith('toolpkg:' + owner + ':ui:')) {
                throw new Error('registerNavigationEntry.route must belong to this package for ' + definition.surface + ': ' + definition.route);
            }
            var registeredRoutes = capture.uiRoutes.concat(capture.toolboxUiModules);
            var matches = 0;
            for (var index = 0; index < registeredRoutes.length; index += 1) {
                var registered = JSON.parse(registeredRoutes[index]);
                var generatedRoute = typeof registered.id === 'string' ? 'toolpkg:' + owner + ':ui:' + registered.id.trim() : null;
                var explicitMatch = registered.route === definition.route;
                var generatedMatch = registered.route === undefined && generatedRoute === definition.route;
                if (!explicitMatch && !generatedMatch) continue;
                matches += 1;
                if (registered.runtime !== undefined && registered.runtime !== 'compose_dsl') {
                    throw new Error('registerNavigationEntry.route must use compose_dsl for ' + definition.surface + ': ' + definition.route);
                }
            }
            if (matches === 0) throw new Error('registerNavigationEntry.route is not registered for ' + definition.surface + ': ' + definition.route);
            if (matches !== 1) throw new Error('registerNavigationEntry.route is duplicated for ' + definition.surface + ': ' + definition.route);
        }

        /** Rejects non-JSON input before serialization can silently drop or replace values. */
        function validateJson(value, ancestors, label) {
            if (value === null) return;
            var kind = typeof value;
            if (kind === 'string' || kind === 'boolean') return;
            if (kind === 'number') {
                if (!Number.isFinite(value)) throw new Error(label + ' requires finite JSON numbers');
                return;
            }
            if (kind !== 'object') throw new Error(label + ' must be JSON');
            if (ancestors.indexOf(value) !== -1) throw new Error(label + ' must not be cyclic');
            var prototype = Object.getPrototypeOf(value);
            if (!Array.isArray(value) && prototype !== Object.prototype && prototype !== null) {
                throw new Error(label + ' requires plain JSON objects');
            }
            if (Object.getOwnPropertySymbols(value).length !== 0) {
                throw new Error(label + ' must not have symbol properties');
            }
            ancestors.push(value);
            if (Array.isArray(value)) {
                for (var index = 0; index < value.length; index += 1) {
                    validateJson(value[index], ancestors, label);
                }
            } else {
                var keys = Object.keys(value);
                for (var index = 0; index < keys.length; index += 1) {
                    validateJson(value[keys[index]], ancestors, label);
                }
            }
            ancestors.pop();
        }

        function getActiveExports() {
            return typeof root.__operitGetActiveModuleExports === 'function'
                ? root.__operitGetActiveModuleExports()
                : null;
        }

        function buildGeneratedFunctionName(definition) {
            moduleRefFunctionCounter += 1;
            var rawId = String((definition && definition.id) || 'hook');
            var safeId = rawId.replace(/[^a-zA-Z0-9_$]/g, '_') || 'hook';
            return '__operit_module_ref_hook_' + safeId + '_' + moduleRefFunctionCounter;
        }

        function activeModulePath() {
            var exportsRef = getActiveExports();
            if (!exportsRef || (typeof exportsRef !== 'object' && typeof exportsRef !== 'function')) {
                return '';
            }
            return typeof exportsRef.__operit_toolpkg_module_path === 'string'
                ? exportsRef.__operit_toolpkg_module_path.trim().replace(/\\/g, '/')
                : '';
        }

        function dirname(path) {
            var normalized = String(path || '').replace(/\\/g, '/');
            var slash = normalized.lastIndexOf('/');
            return slash >= 0 ? normalized.slice(0, slash) : '';
        }

        function relativeRequirePath(fromModulePath, targetModulePath) {
            var fromDir = dirname(fromModulePath);
            var target = String(targetModulePath || '').replace(/\\/g, '/');
            if (!fromDir) {
                return './' + target;
            }
            var fromParts = fromDir.split('/').filter(Boolean);
            var targetParts = target.split('/').filter(Boolean);
            while (fromParts.length > 0 && targetParts.length > 0 && fromParts[0] === targetParts[0]) {
                fromParts.shift();
                targetParts.shift();
            }
            var up = fromParts.map(function() { return '..'; });
            var parts = up.concat(targetParts);
            var rel = parts.join('/');
            return rel.startsWith('.') ? rel : './' + rel;
        }

        function buildModuleRefFunctionSource(requirePath, exportName) {
            return 'function() {' +
                'return OperitToolPkgExports.require(require(' + JSON.stringify(requirePath) + '), ' +
                    JSON.stringify(exportName) + ').apply(null, arguments);' +
            '}';
        }

        function resolveDurableFunctionRef(fn, definition, label) {
            var exportedName = OperitToolPkgExports.nameOf(getActiveExports(), fn);
            if (exportedName) {
                return {
                    name: exportedName,
                    source: ''
                };
            }
            var reference = OperitToolPkgExports.reference(fn, label + ' function');
            var fromModulePath = activeModulePath();
            var functionName = buildGeneratedFunctionName(definition);
            return {
                name: functionName,
                source: buildModuleRefFunctionSource(relativeRequirePath(fromModulePath, reference.path), reference.name)
            };
        }

        function normalizeFunctionField(definition, fieldName, label) {
            if (!definition || typeof definition !== 'object' || Array.isArray(definition)) {
                throw new Error(label + ' expects an object');
            }
            var normalized = copyObject(definition, fieldName);
            var fn = definition[fieldName];
            if (typeof fn !== 'function') {
                throw new Error(label + ' requires a function reference');
            }
            var functionRef = resolveDurableFunctionRef(fn, definition, label);
            normalized[fieldName] = functionRef.name;
            if (functionRef.source) {
                normalized.function_source = functionRef.source;
            }
            return normalized;
        }

        function normalizeNestedFunctionField(definition, fieldName, label) {
            if (!definition || typeof definition !== 'object' || Array.isArray(definition)) {
                throw new Error(label + ' expects an object');
            }
            var fieldValue = definition[fieldName];
            if (!fieldValue || typeof fieldValue !== 'object' || Array.isArray(fieldValue)) {
                throw new Error(label + ' requires an object field: ' + fieldName);
            }
            var fn = fieldValue.function;
            if (typeof fn !== 'function') {
                throw new Error(label + '.' + fieldName + '.function must be a function reference');
            }
            var functionRef = resolveDurableFunctionRef(fn, {
                id: String((definition && definition.id) || 'provider') + '_' + fieldName
            }, label + '.' + fieldName);
            var normalizedField = copyObject(fieldValue, 'function');
            normalizedField.function = functionRef.name;
            if (functionRef.source) {
                normalizedField.function_source = functionRef.source;
            }
            return normalizedField;
        }

        function normalizeAiProviderDefinition(definition, label) {
            var normalized = copyObject(definition, '');
            [
                'listModels',
                'sendMessage',
                'testConnection',
                'calculateInputTokens'
            ].forEach(function(fieldName) {
                normalized[fieldName] = normalizeNestedFunctionField(definition, fieldName, label);
            });
            ['usage', 'checkin'].forEach(function(fieldName) {
                if (definition[fieldName] !== undefined) {
                    normalized[fieldName] = normalizeNestedFunctionField(definition, fieldName, label);
                }
            });
            if (definition.authMethods !== undefined) {
                if (!Array.isArray(definition.authMethods)) {
                    throw new Error(label + '.authMethods must be an array');
                }
                normalized.authMethods = definition.authMethods.map(function(method, methodIndex) {
                    if (!method || typeof method !== 'object' || Array.isArray(method)) {
                        throw new Error(label + '.authMethods[' + methodIndex + '] expects an object');
                    }
                    var normalizedMethod = copyObject(method, '');
                    ['start', 'complete', 'refresh'].forEach(function(fieldName) {
                        if (method[fieldName] !== undefined) {
                            normalizedMethod[fieldName] = normalizeNestedFunctionField(
                                method,
                                fieldName,
                                label + '.authMethods[' + methodIndex + ']'
                            );
                        }
                    });
                    return normalizedMethod;
                });
            }
            return normalized;
        }

        /** Preserves the exact exported entry when a UI route is registered with a function. */
        function normalizeScreenField(definition, label) {
            if (!definition || typeof definition !== 'object' || Array.isArray(definition)) {
                throw new Error(label + ' expects an object');
            }
            var normalized = copyObject(definition, 'screen');
            var screen = definition.screen;
            var path = '';
            var exportName = null;
            if (typeof screen === 'string') {
                path = screen.trim().replace(/\\/g, '/');
            } else {
                var reference = OperitToolPkgExports.reference(screen, label + ' screen');
                path = reference.path;
                exportName = reference.name;
            }
            if (!path) throw new Error(label + ' requires a serializable screen reference');
            if (exportName !== null) normalized.screenExport = exportName;
            normalized.screen = path;
            return normalized;
        }

        function normalizeChatMessageMenuItemDefinition(definition, label) {
            var normalized = normalizeFunctionField(definition, 'function', label);
            if (definition.dialog !== undefined && definition.dialog !== null) {
                if (typeof definition.dialog !== 'object' || Array.isArray(definition.dialog)) {
                    throw new Error(label + '.dialog expects an object');
                }
                normalized.dialog = normalizeScreenField(definition.dialog, label + '.dialog');
            }
            return normalized;
        }

        function normalizeSpec(spec) {
            if (typeof spec === 'string') {
                var parsed = JSON.parse(spec);
                if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
                    throw new Error('toolpkg registration payload must be a JSON object');
                }
                return JSON.stringify(parsed);
            }
            if (!spec || typeof spec !== 'object' || Array.isArray(spec)) {
                throw new Error('toolpkg registration payload must be a JSON object');
            }
            return JSON.stringify(spec);
        }

        function captureMarketOrigin(encoded, key) {
            // Marketplace publishing appends this marker to a main module. Runtime hooks can
            // evaluate that module repeatedly after registration, so marker calls there must
            // not mutate registration capture state or interrupt the hook.
            if (!registrationOnly) {
                return;
            }
            if (!Array.isArray(encoded)) {
                throw new Error('ToolPkg marketplace origin payload must be an array');
            }
            var xorKey = Number(key);
            if (!Number.isInteger(xorKey) || xorKey < 0 || xorKey > 255) {
                throw new Error('ToolPkg marketplace origin key is invalid');
            }
            var json = '';
            for (var index = 0; index < encoded.length; index += 1) {
                var value = Number(encoded[index]);
                if (!Number.isInteger(value) || value < 0 || value > 255) {
                    throw new Error('ToolPkg marketplace origin payload byte is invalid');
                }
                json += String.fromCharCode(value ^ xorKey);
            }
            var parsed = JSON.parse(json);
            if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
                throw new Error('ToolPkg marketplace origin payload must decode to an object');
            }
            capture.marketOrigin = parsed;
        }

        function append(bucket) {
            return function(spec) {
                capture[bucket].push(normalizeSpec(spec));
            };
        }

        function registerScreen(bucket, label) {
            return function(definition) {
                capture[bucket].push(normalizeSpec(normalizeScreenField(definition, label)));
            };
        }

        function registerFunction(bucket, label) {
            return function(definition) {
                capture[bucket].push(normalizeSpec(normalizeFunctionField(definition, 'function', label)));
            };
        }

        function resolveCurrentToolPkgTarget() {
            var callId = String(root.__operitCurrentCallId || '').trim();
            var callState =
                callId && typeof root.__operitGetCallState === 'function'
                    ? root.__operitGetCallState(callId)
                    : null;
            var params =
                callState && callState.params && typeof callState.params === 'object'
                    ? callState.params
                    : null;
            if (!params) {
                return '';
            }
            var candidates = [
                params.__operit_ui_package_name,
                params.toolPkgId,
                params.containerPackageName,
                params.__operit_toolpkg_subpackage_id,
                params.__operit_package_name
            ];
            for (var i = 0; i < candidates.length; i += 1) {
                var value = String(candidates[i] || '').trim();
                if (value) {
                    return value;
                }
            }
            return '';
        }

        /** Materializes a resource through the required structured host Promise. */

        function readToolPkgResource(key, outputFileName, internal) {
            if (registrationOnly) {
                throw new Error('ToolPkg.readResource is unavailable during ToolPkg registration');
            }
            var resourceKey = String(key || '').trim();
            if (!resourceKey) {
                return Promise.reject(new Error('resource key is required'));
            }
            var target = resolveCurrentToolPkgTarget();
            if (!target) {
                return Promise.reject(new Error('package/toolpkg runtime target is empty'));
            }
            return __operitInvokeHostAsync(__operitNativeReadToolPkgResource, [
                target, resourceKey,
                outputFileName == null ? '' : String(outputFileName).trim(),
                internal === true
            ]);
        }

        /** Materializes a targeted package resource without parsing result text. */

        function readToolPkgResourceFromPackage(packageNameOrSubpackageId, key, outputFileName, internal) {
            if (registrationOnly) {
                throw new Error('ToolPkg.readResourceFromPackage is unavailable during ToolPkg registration');
            }
            var target = String(packageNameOrSubpackageId || '').trim();
            var resourceKey = String(key || '').trim();
            if (!target) {
                return Promise.reject(new Error('ToolPkg resource target is required'));
            }
            if (!resourceKey) {
                return Promise.reject(new Error('resource key is required'));
            }
            return __operitInvokeHostAsync(__operitNativeReadToolPkgResource, [
                target, resourceKey,
                outputFileName == null ? '' : String(outputFileName).trim(),
                internal === true
            ]);
        }

        /** Reads and validates the direct absolute VFS configuration path. */

        function getToolPkgConfigDir(pluginId) {
            var explicitId = String(pluginId || '').trim();
            var owner = resolveCurrentToolPkgTarget();
            var target = explicitId || owner;
            if (!target) {
                throw new Error('package/toolpkg runtime target is empty');
            }
            var path = __operitNativeGetScopedPluginConfigDir(owner, target);
            if (typeof path === 'string' && path.startsWith('/')) {
                return path;
            }
            throw new Error('Plugin configuration directory must be an absolute VFS path');
        }

        /** Resolves the executing container's stable local data through its Host. */
        function getToolPkgLocalDataDir() {
            var owner = resolveCurrentToolPkgTarget();
            if (!owner) {
                throw new Error('package/toolpkg runtime target is empty');
            }
            var path = __operitNativeGetPluginLocalDataDir(owner);
            if (typeof path !== 'string' || !path.startsWith('/')) {
                throw new Error('Plugin local data directory must be an absolute VFS path');
            }
            return path;
        }

        /** Resolves persistent shared data without changing the plugin's installation scope. */
        function getToolPkgSpaceDataDir() {
            var owner = resolveCurrentToolPkgTarget();
            if (!owner) { throw new Error('package/toolpkg runtime target is empty'); }
            var path = __operitNativeGetPluginSpaceDataDir(owner);
            if (typeof path !== 'string' || !path.startsWith('/')) {
                throw new Error('Plugin shared data directory must be an absolute VFS path');
            }
            return path;
        }

        /** Validates JSON UI state and sends one lifecycle command to the owner host. */
        function windowCommand(operation, options) {
            if (registrationOnly) throw new Error('Floating windows cannot be used during registration');
            var request = Object.assign({}, options || {}, {operation:operation});
            if (request.state !== undefined) {
                if (request.state === null || typeof request.state !== 'object' || Array.isArray(request.state)) {
                    throw new Error('Floating window state must be a JSON object');
                }
                validateJson(request.state, [], 'Floating window state');
            }
            return root.__operitInvokeHostAsync(root.__operitNativeFloatingWindowCommand, [request]);
        }
        /** Sends approval presentation commands through the authenticated execution host. */
        function permissionCommand(operation, options) {
            if (registrationOnly) throw new Error('Tool permissions cannot be used during registration');
            var request = Object.assign({}, options, {operation: operation});
            return root.__operitInvokeHostAsync(root.__operitNativeToolPermissionCommand, [request]);
        }
        function requireToolPkgApiRuntime() {
            var runtime = root.__operitToolPkgApi;
            if (!runtime || typeof runtime !== 'object') {
                throw new Error('__operitToolPkgApi is unavailable');
            }
            if (typeof runtime.namespace !== 'function' || typeof runtime.method !== 'function') {
                throw new Error('__operitToolPkgApi is invalid');
            }
            return runtime;
        }

        var toolPkgApi = requireToolPkgApiRuntime();
        var api = toolPkgApi.namespace('ToolPkg', {
            ipc: root.__operitToolPkgIpc,
            _m: captureMarketOrigin,
            // Captures only explicitly published methods using durable exported function references.
            registerApi: function(definition) {
                if (!definition || typeof definition.name !== 'string' || !definition.name.trim()) {
                    throw new Error('registerApi requires a non-empty name');
                }
                var normalized = normalizeFunctionField(definition, 'function', 'registerApi');
                normalized.id = definition.name.trim();
                delete normalized.name;
                capture.publicApis.push(normalizeSpec(normalized));
            },
            callDependency: toolPkgApi.callDependency,
            toolPermissions: {
                list: function() { return permissionCommand('list', {}); },
                respond: function(chatId, requestId, result) {
                    return permissionCommand('respond', {chatId: chatId, requestId: requestId, result: result});
                }
            },
            ui: {
              floatingWindows: {
                /** Declares visible content or removes the window without manual handle bookkeeping. */
                set: function(id, content) {
                    if (content !== null && (!content || typeof content !== 'object' || Array.isArray(content))) {
                        throw new Error('Floating window content must be an object or null');
                    }
                    return windowCommand('set', Object.assign({}, content, {id:id, visible:content !== null}));
                },
                capabilities: function(options) { return windowCommand('capabilities', options); },
                requestPermission: function() { return windowCommand('requestPermission', {}); },
                open: function(options) { return windowCommand('open', options); },
                update: function(id, options, state) { var request = {id:id, options:options}; if (state !== undefined) request.state = state; return windowCommand('update', request); },
                show: function(id) { return windowCommand('show', {id:id}); },
                hide: function(id) { return windowCommand('hide', {id:id}); },
                close: function(id) { return windowCommand('close', {id:id}); },
                list: function() { return windowCommand('list', {}); },
                record: function(id, options) {
                    return windowCommand('record', Object.assign({}, options, {id:id}));
                },
                recordingLevel: function(id) { return windowCommand('recordingLevel', {id:id}); },
                recordingHasSpeech: function(id) { return windowCommand('recordingHasSpeech', {id:id}); },
                finishRecording: function(id) { return windowCommand('finishRecording', {id:id}); },
                cancelRecording: function(id) { return windowCommand('cancelRecording', {id:id}); },
                setFullscreen: function(id, fullscreen) { return windowCommand('setFullscreen', {id:id, fullscreen:fullscreen}); },
                /** Docks the owned surface while keeping the live content. */
                setBottomHalf: function(id) { return windowCommand('setBottomHalf', {id:id}); },
                /** Shrinks the live window into a movable bubble. */
                setBubble: function(id) { return windowCommand('setBubble', {id:id}); },
                captureCameraFrame: function(id) { return windowCommand('captureCameraFrame', {id:id}); }
              }
            },
            registerToolboxUiModule: registerScreen('toolboxUiModules', 'ToolPkg.registerToolboxUiModule'),
            registerUiRoute: registerScreen('uiRoutes', 'ToolPkg.registerUiRoute'),
            registerChatComposerSlot: registerScreen('chatComposerSlots', 'ToolPkg.registerChatComposerSlot'),
            /** Captures validated navigation metadata, opaque route input, and durable optional callbacks. */
            registerNavigationEntry: function(definition) {
                if (!definition || typeof definition !== 'object' || Array.isArray(definition)) {
                    throw new Error('registerNavigationEntry requires an object');
                }
                validateNavigationSurface(definition.surface);
                if (definition.surface === 'workspace_file') {
                    var extensions = definition.params && definition.params.extensions;
                    if (!Array.isArray(extensions) || !extensions.length ||
                        extensions.some(function(ext) { return typeof ext !== 'string' || !/^[a-z0-9]+(?:[._+-][a-z0-9]+)*$/.test(ext); }) ||
                        new Set(extensions).size !== extensions.length) {
                        throw new Error('workspace_file requires unique lowercase params.extensions without leading dots');
                    }
                }
                if (definition.surface === 'chat_attachments' || isEmbeddedUiSurface(definition.surface)) {
                    if (definition.action !== undefined && definition.action !== null) {
                        throw new Error('registerNavigationEntry.action is unsupported for ' + definition.surface);
                    }
                    if (typeof definition.route !== 'string' || !definition.route.trim()) {
                        throw new Error('registerNavigationEntry.route is required for ' + definition.surface);
                    }
                }
                if (isEmbeddedUiSurface(definition.surface)) validateEmbeddedRoute(definition);
                if (Object.prototype.hasOwnProperty.call(definition, 'params')) {
                    validateJson(definition.params, [], 'registerNavigationEntry.params');
                }
                var normalized = copyObject(definition, '');
                if (definition && typeof definition.action === 'function') {
                    var ref = resolveDurableFunctionRef(
                        definition.action, definition, 'ToolPkg.registerNavigationEntry'
                    );
                    normalized.action = { function: ref.name };
                    if (ref.source) {
                        normalized.action.functionSource = ref.source;
                    }
                }
                capture.navigationEntries.push(normalizeSpec(normalized));
            },
            registerDesktopWidget: append('desktopWidgets'),
            registerAppLifecycleHook: registerFunction('appLifecycleHooks', 'registerAppLifecycleHook'),
            registerMessageProcessingPlugin: registerFunction('messageProcessingPlugins', 'registerMessageProcessingPlugin'),
            registerXmlRenderPlugin: registerFunction('xmlRenderPlugins', 'registerXmlRenderPlugin'),
            registerInputMenuTogglePlugin: registerFunction('inputMenuTogglePlugins', 'registerInputMenuTogglePlugin'),
            registerChatInputHook: registerFunction('chatInputHooks', 'registerChatInputHook'),
            registerChatViewHook: registerFunction('chatViewHooks', 'registerChatViewHook'),
            registerChatMessageHook: registerFunction('chatMessageHooks', 'registerChatMessageHook'),
            registerMessageTransformHook: registerFunction('messageTransformHooks', 'registerMessageTransformHook'),
            registerMessageStreamTransform: registerFunction('messageStreamTransforms', 'registerMessageStreamTransform'),
            /** Captures exactly one exported creation handler for this authenticated package owner. */
            registerChatLifecycleHook: function(definition) {
                var owner = resolveCurrentToolPkgTarget();
                if (!owner) throw new Error('registerChatLifecycleHook owner is unavailable');
                if (!definition || typeof definition.id !== 'string' || !definition.id.trim()) {
                    throw new Error('registerChatLifecycleHook.id is required');
                }
                if (capture.chatLifecycleHooks.length !== 0) {
                    throw new Error('Duplicate chat lifecycle hook owner: ' + owner);
                }
                var normalized = normalizeFunctionField(definition, 'function', 'registerChatLifecycleHook');
                capture.chatLifecycleHooks.push(normalizeSpec(normalized));
            },
            registerChatMessageMenuItem: toolPkgApi.method()
                .between('1.0.1', '2.0.0')
                .since('2.0.0')
                // Adapts both API families to the shared registration payload.
                .implement(function(definition) {
                    capture.chatMessageMenuItems.push(
                        normalizeSpec(
                            normalizeChatMessageMenuItemDefinition(
                                definition,
                                'registerChatMessageMenuItem'
                            )
                        )
                    );
                }),
            registerChatRuntimeHook: toolPkgApi.method()
                .between('1.0.1', '2.0.0')
                .since('2.0.0')
                .implement(registerFunction('chatRuntimeHooks', 'registerChatRuntimeHook')),
            registerChatResponseHook: registerFunction('chatResponseHooks', 'registerChatResponseHook'),
            registerHostEventHook: registerFunction('hostEventHooks', 'registerHostEventHook'),
            registerToolLifecycleHook: registerFunction('toolLifecycleHooks', 'registerToolLifecycleHook'),
            registerToolPermissionHook: registerFunction('toolPermissionHooks', 'registerToolPermissionHook'),
            registerPromptInputHook: registerFunction('promptInputHooks', 'registerPromptInputHook'),
            registerPromptHistoryHook: registerFunction('promptHistoryHooks', 'registerPromptHistoryHook'),
            registerPromptEstimateHistoryHook: registerFunction('promptEstimateHistoryHooks', 'registerPromptEstimateHistoryHook'),
            registerSystemPromptComposeHook: registerFunction('systemPromptComposeHooks', 'registerSystemPromptComposeHook'),
            registerToolPromptComposeHook: registerFunction('toolPromptComposeHooks', 'registerToolPromptComposeHook'),
            registerPromptFinalizeHook: registerFunction('promptFinalizeHooks', 'registerPromptFinalizeHook'),
            registerPromptEstimateFinalizeHook: registerFunction('promptEstimateFinalizeHooks', 'registerPromptEstimateFinalizeHook'),
            registerSummaryGenerateHook: registerFunction('summaryGenerateHooks', 'registerSummaryGenerateHook'),
            registerCoreCommand: registerFunction('coreCommands', 'registerCoreCommand'),
            readResource: readToolPkgResource,
            readResourceFromPackage: readToolPkgResourceFromPackage,
            getConfigDir: getToolPkgConfigDir,
            getLocalDataDir: getToolPkgLocalDataDir,
            getSpaceDataDir: getToolPkgSpaceDataDir,
            wasm: root.__operitCreateToolPkgWasmApi(resolveCurrentToolPkgTarget, registrationOnly),
            registerAiProvider: function(definition) {
                capture.aiProviders.push(normalizeSpec(normalizeAiProviderDefinition(definition, 'registerAiProvider')));
            },
            registerManifestExtension: registerFunction('manifestExtensions', 'registerManifestExtension')
        });

        installGlobal('ToolPkg', api);
    })();
    "#
    .replace("__OPERIT_TOOLPKG_MODULE_EXPORTS__", include_str!("ModuleExports.js"))
    .replace("__OPERIT_TOOLPKG_WASM_API__", include_str!("ToolPkgWasmApi.js"))
    .replace("__OPERIT_TOOLPKG_REGISTRATION_ONLY__", registrationOnly)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::buildToolPkgRegistrationBridgeScript;
    use crate::toolpkg::ToolPkgApiRuntimeScript::buildToolPkgApiRuntimeScript;
    use operit_host_api::HostJavaScriptRuntime;

    /// Captures durable text handlers without exposing manual display invalidation.
    #[test]
    fn captures_message_transform_registration() {
        let mut context = crate::javascript_test::runtime();
        context.evaluateHostJavaScriptVoid("test", r#"
            globalThis.__operitExpose = function(name, value) { globalThis[name] = value; };
        "#).unwrap();
        context.evaluateHostJavaScriptVoid("test", &buildToolPkgApiRuntimeScript()).unwrap();
        context.evaluateHostJavaScriptVoid("test", &buildToolPkgRegistrationBridgeScript(false)).unwrap();
        context.evaluateHostJavaScriptVoid("test", r#"
            function transformText(event) { return event.eventPayload.text.replace(/secret/g, ''); }
            globalThis.__operitGetActiveModuleExports = function() { return { transformText: transformText }; };
            ToolPkg.registerMessageTransformHook({ id: 'redact', function: transformText });
            ToolPkg.registerMessageStreamTransform({ id: 'native', function: transformText });
        "#).unwrap();
        let capture = context.evaluateHostJavaScriptString("test",
            "JSON.stringify(globalThis.__operitToolPkgRegistrationCapture.messageTransformHooks.map(JSON.parse))").unwrap();
        let hooks: serde_json::Value = serde_json::from_str(&capture).unwrap();
        assert_eq!(hooks[0]["id"], "redact");
        assert_eq!(hooks[0]["function"], "transformText");
        let capture = context.evaluateHostJavaScriptString("test",
            "JSON.stringify(globalThis.__operitToolPkgRegistrationCapture.messageStreamTransforms.map(JSON.parse))").unwrap();
        let hooks: serde_json::Value = serde_json::from_str(&capture).unwrap();
        assert_eq!(hooks[0]["id"], "native");
        assert_eq!(hooks[0]["function"], "transformText");
        assert_eq!(context.evaluateHostJavaScriptString("test", "typeof ToolPkg.invalidateMessageTransforms").unwrap(), "undefined");
        assert!(context.evaluateHostJavaScriptVoid("test",
            "ToolPkg.registerMessageTransformHook({ id: 'invalid', function: 42 })").is_err());
    }

    /// Verifies runtime marketplace markers can be evaluated repeatedly without capture side effects.
    #[test]
    fn runtime_marketplace_marker_is_repeatable_noop() {
        let mut context = crate::javascript_test::runtime();

        {
            context
                .evaluateHostJavaScriptVoid(
                    "test",
                    r#"
                    globalThis.__operitExpose = function(name, value) {
                        globalThis[name] = value;
                    };
                    "#,
                )
                .expect("runtime expose should evaluate");
            context
                .evaluateHostJavaScriptVoid("test", &buildToolPkgApiRuntimeScript())
                .expect("toolpkg api runtime should evaluate");
            context
                .evaluateHostJavaScriptVoid("test", &buildToolPkgRegistrationBridgeScript(false))
                .expect("runtime bridge should evaluate");
            context
                .evaluateHostJavaScriptVoid("test", "ToolPkg._m([], 0); ToolPkg._m([], 0);")
                .expect("runtime marker calls should not throw");
            let capturedOrigin = context
                .evaluateHostJavaScriptString(
                    "test",
                    "String(globalThis.__operitToolPkgRegistrationCapture.marketOrigin)",
                )
                .expect("runtime capture should be readable");

            assert_eq!(capturedOrigin, "null");
        }
    }

    /// Verifies Core command registrations retain their metadata and durable callback reference.
    #[test]
    fn captures_core_command_registration() {
        let mut context = crate::javascript_test::runtime();

        {
            context
                .evaluateHostJavaScriptVoid(
                    "test",
                    r#"
                    globalThis.__operitExpose = function(name, value) {
                        globalThis[name] = value;
                    };
                    "#,
                )
                .expect("runtime expose should evaluate");
            context
                .evaluateHostJavaScriptVoid("test", &buildToolPkgApiRuntimeScript())
                .expect("toolpkg api runtime should evaluate");
            context
                .evaluateHostJavaScriptVoid("test", &buildToolPkgRegistrationBridgeScript(false))
                .expect("runtime bridge should evaluate");
            context
                .evaluateHostJavaScriptVoid(
                    "test",
                    r#"
                    function runHello(event) {
                        return { stdout: event.eventPayload.commandName };
                    }
                    globalThis.__operitGetActiveModuleExports = function() {
                        return { runHello: runHello };
                    };
                    ToolPkg.registerCoreCommand({
                        id: 'hello_command',
                        name: 'hello',
                        title: { en: 'Hello' },
                        description: { en: 'Greets the user' },
                        usage: '/hello <name>',
                        args: [
                            { name: 'target', required: true, options: ['world'] }
                        ],
                        function: runHello
                    });
                    "#,
                )
                .expect("Core command registration should evaluate");
            let command_name = context
                .evaluateHostJavaScriptString("test",
                    "JSON.parse(globalThis.__operitToolPkgRegistrationCapture.coreCommands[0]).name",
                )
                .expect("captured command should be readable");
            let function_name = context
                .evaluateHostJavaScriptString("test",
                    "JSON.parse(globalThis.__operitToolPkgRegistrationCapture.coreCommands[0]).function",
                )
                .expect("captured function should be readable");
            let args_json = context
                .evaluateHostJavaScriptString("test",
                    "JSON.stringify(JSON.parse(globalThis.__operitToolPkgRegistrationCapture.coreCommands[0]).args)",
                )
                .expect("captured command args should be readable");

            assert_eq!(command_name, "hello");
            assert_eq!(function_name, "runHello");
            let args: serde_json::Value = serde_json::from_str(&args_json)
                .expect("captured args should be a JSON array");
            assert_eq!(args[0]["name"], "target");
            assert_eq!(args[0]["required"], true);
            assert_eq!(args[0]["options"][0], "world");
        }
    }

    /// Verifies the unexported-handler error names the constraint and explains the fix.
    #[test]
    fn unexported_core_command_handler_error_guides_export() {
        let mut context = crate::javascript_test::runtime();
        context
            .evaluateHostJavaScriptVoid(
                "test",
                r#"
                globalThis.__operitExpose = function(name, value) {
                    globalThis[name] = value;
                };
                "#,
            )
            .expect("runtime expose should evaluate");
        context
            .evaluateHostJavaScriptVoid("test", &buildToolPkgApiRuntimeScript())
            .expect("toolpkg api runtime should evaluate");
        context
            .evaluateHostJavaScriptVoid("test", &buildToolPkgRegistrationBridgeScript(false))
            .expect("runtime bridge should evaluate");
        let error = context
            .evaluateHostJavaScriptVoid(
                "test",
                r#"
                function localHandler(event) { return { stdout: 'hi' }; }
                globalThis.__operitGetActiveModuleExports = function() { return {}; };
                ToolPkg.registerCoreCommand({
                    id: 'bad',
                    name: 'bad',
                    function: localHandler
                });
                "#,
            )
            .expect_err("unexported handler should fail registration");
        let message = format!("{error}");
        assert!(
            message.contains("exported ToolPkg function reference"),
            "error should name the constraint: {message}"
        );
        assert!(
            message.contains("export the handler"),
            "error should explain the fix: {message}"
        );
    }
}
