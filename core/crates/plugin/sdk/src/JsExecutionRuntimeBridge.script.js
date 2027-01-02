/** Installs the structured tool transport and its owning-call lifecycle. */
(function() {
    var root = globalThis;
    // Capture the ownership primitives before plugin code can replace them.
    var quote = JSON.stringify;
    var ownKeys = Reflect.ownKeys;
    var getPrototypeOf = Object.getPrototypeOf;
    var setPrototypeOf = Object.setPrototypeOf;
    var getDescriptor = Object.getOwnPropertyDescriptor;
    var createObject = Object.create;
    var isArray = Array.isArray;
    var isFiniteNumber = Number.isFinite;
    var objectPrototype = Object.prototype;
    var arrayPrototype = Array.prototype;
    var hasOwn = Function.prototype.call.bind(Object.prototype.hasOwnProperty);

    /** Converts tool identity and error fields to text. */
    function asString(value) {
        return value == null ? '' : String(value);
    }

    /** Snapshots plain data once without per-field output descriptor allocations. */
    function snapshotJsonObject(value) {
        if (value === null || typeof value !== 'object' || isArray(value)) throw new TypeError('Tool parameters must be a JSON object');
        var ancestors = [], nodes = 0;
        /** Builds into a private null-prototype target so assignments cannot invoke inherited setters. */
        function copy(entry, depth, field) {
            if (++nodes > 1000000 || depth > 128) throw new TypeError('Tool request exceeds structured depth/node limit');
            if (entry === null || typeof entry === 'string' || typeof entry === 'boolean') return entry;
            if (typeof entry === 'number' && isFiniteNumber(entry)) return entry;
            var array = isArray(entry);
            if (typeof entry !== 'object' || (!array && getPrototypeOf(entry) !== objectPrototype && getPrototypeOf(entry) !== null)) {
                var kind = typeof entry === 'number' ? 'non-finite number' : typeof entry === 'object' ? 'non-plain object' : typeof entry;
                throw new TypeError('Tool request contains a non-JSON value at ' + quote(field) + ' (' + kind + ')');
            }
            for (var ancestor = 0; ancestor < ancestors.length; ancestor++) {
                if (ancestors[ancestor] === entry) throw new TypeError('Tool request contains a cyclic value');
            }
            // The traversal stack is private too; inherited Array setters must
            // not intercept writes after a plugin changes Array.prototype.
            ancestors[ancestors.length] = entry;
            var result = array ? setPrototypeOf([], null) : createObject(null);
            var keys = ownKeys(entry), length = array ? entry.length : 0;
            if (array && keys.length !== length + 1) throw new TypeError('Tool request contains non-JSON array properties');
            for (var index = 0; index < keys.length; index++) {
                var key = keys[index];
                if (array && key === 'length') continue;
                if (typeof key !== 'string') throw new TypeError('Tool request contains a non-JSON key');
                var descriptor = getDescriptor(entry, key);
                if (!descriptor || !descriptor.enumerable || !hasOwn(descriptor, 'value')) throw new TypeError('Tool request contains a non-JSON property');
                if (array && ((key >>> 0) >= length || '' + (key >>> 0) !== key)) throw new TypeError('Tool request contains a non-JSON array hole or property');
                result[key] = copy(descriptor.value, depth + 1, key);
            }
            ancestors.length--;
            return setPrototypeOf(result, array ? arrayPrototype : objectPrototype);
        }
        setPrototypeOf(ancestors, null);
        return copy(value, 0, '$');
    }

    // Engines without native request capsules use the same strict snapshot as
    // the SDK. Capture the implementation before any plugin code can run.
    var captureToolParams = typeof root.__operitHostSnapshotJsonObject === 'function'
        ? root.__operitHostSnapshotJsonObject : snapshotJsonObject;

    /** Captures the request before it crosses the asynchronous host boundary. */
    function clonePlainObject(value) {
        if (value === undefined) return {};
        return captureToolParams(value);
    }

    /** Rejects callback streaming that the tool execution host does not implement. */
    function validateOptions(options) {
        if (options === undefined) return;
        if (!options || typeof options !== 'object' || Array.isArray(options)) {
            throw new TypeError('Tool options must be an object');
        }
        if (typeof options.onIntermediateResult === 'function') {
            throw new Error('Tool host does not support intermediate-result callbacks');
        }
    }

    /** Resolves the public tool-call overloads into one structured request. */
    function parseToolCallArguments(rawArgs) {
        if (rawArgs.length === 1 && typeof rawArgs[0] === 'object' && rawArgs[0] !== null) {
            validateOptions(rawArgs[0]);
            return {
                type: rawArgs[0].type === undefined ? 'default' : asString(rawArgs[0].type),
                name: asString(rawArgs[0].name),
                params: clonePlainObject(rawArgs[0].params)
            };
        }
        if (rawArgs.length === 1 && typeof rawArgs[0] === 'string') {
            return { type: 'default', name: rawArgs[0], params: {} };
        }
        if ((rawArgs.length === 2 || rawArgs.length === 3) && typeof rawArgs[0] === 'string' &&
            (typeof rawArgs[1] === 'object' || rawArgs[1] === undefined)) {
            validateOptions(rawArgs[2]);
            return { type: 'default', name: rawArgs[0], params: clonePlainObject(rawArgs[1]) };
        }
        if ((rawArgs.length === 3 || rawArgs.length === 4) &&
            typeof rawArgs[0] === 'string' && typeof rawArgs[1] === 'string') {
            validateOptions(rawArgs[3]);
            return { type: rawArgs[0], name: rawArgs[1], params: clonePlainObject(rawArgs[2]) };
        }
        throw new TypeError('Invalid toolCall arguments');
    }

    /** Reads a structured result envelope without parsing application strings. */
    function parseToolResult(result) {
        if (!result || typeof result !== 'object' || typeof result.success !== 'boolean') {
            throw new TypeError('Tool host returned an invalid result envelope');
        }
        if (!result.success) {
            var error = new Error(asString(result.message));
            if (result.data && typeof result.data.code === 'string' && typeof result.data.retryable === 'boolean') {
                error.code = result.data.code;
                error.retryable = result.data.retryable;
                error.data = result.data;
            }
            throw error;
        }
        return result.data;
    }

    /** Executes a structured host Promise and retains its owner through public continuations. */
    function invokeHostAsync(binding, args, convert) {
        return new Promise(function(resolve, reject) {
            var ownerCallId;
            var retained = false;
            /** Releases the exact reference acquired for this invocation. */
            function releaseReference() {
                if (retained) {
                    retained = false;
                    Promise.resolve().then(function() {
                        root.__operitReleaseCallReference(ownerCallId);
                    });
                }
            }
            try {
                ownerCallId = String(root.__operitCurrentCallId);
                root.__operitRetainCallReference(ownerCallId);
                retained = true;
                binding.apply(undefined, [ownerCallId].concat(args)).then(function(result) {
                    try {
                        root.__operitActivateCall(ownerCallId);
                        resolve(convert ? convert(result) : result);
                    } catch (error) {
                        reject(error);
                    } finally {
                        releaseReference();
                    }
                }, function(error) {
                    try {
                        root.__operitActivateCall(ownerCallId);
                        reject(error instanceof Error ? error : new Error(asString(error)));
                    } catch (activationError) {
                        reject(activationError);
                    } finally {
                        releaseReference();
                    }
                });
            } catch (error) {
                reject(error);
                releaseReference();
            }
        });
    }

    /** Resolves the public tool-call overloads into the required structured host binding. */
    function toolCall() {
        try {
            var parsed = parseToolCallArguments(arguments);
            if (typeof root.__operitNativeCallToolStructured !== 'function') {
                throw new Error('Required host binding __operitNativeCallToolStructured is unavailable');
            }
            return invokeHostAsync(root.__operitNativeCallToolStructured,
                [parsed.type, parsed.name, parsed.params, String(root.__operitCurrentCallId)], parseToolResult);
        } catch (error) {
            return Promise.reject(error);
        }
    }

    root.__operitExpose('__operitSnapshotJsonObject', snapshotJsonObject);

    // OkHttp3 owns a separate streaming transport. Ordinary tool calls keep their
    // final-result-only contract and never enter this callback registry.
    var httpStreamCallbacks = Object.create(null);
    var httpStreamErrors = Object.create(null);
    function httpStreamCallbackKey(callId, streamId) {
        return String(callId) + '\\u0000' + String(streamId);
    }
    function registerHttpStreamCallback(callId, streamId, callback) {
        if (typeof callback !== 'function') throw new TypeError('HTTP stream callback must be a function');
        var key = httpStreamCallbackKey(callId, streamId);
        var state = root.__operitGetCallState(String(callId));
        if (!state || state.completed) throw new Error('HTTP stream owner is no longer active');
        var registration = { callback: callback, cleanup: null };
        registration.cleanup = function() {
            if (httpStreamCallbacks[key] === registration) delete httpStreamCallbacks[key];
            delete httpStreamErrors[key];
        };
        httpStreamCallbacks[key] = registration;
        state.cleanupCallbacks.add(registration.cleanup);
    }
    function unregisterHttpStreamCallback(callId, streamId) {
        var key = httpStreamCallbackKey(callId, streamId);
        var registration = httpStreamCallbacks[key];
        if (registration) {
            var state = root.__operitGetCallState(String(callId));
            if (state && state.cleanupCallbacks) state.cleanupCallbacks.delete(registration.cleanup);
            registration.cleanup();
        }
        delete httpStreamErrors[key];
    }
    function takeHttpStreamError(callId, streamId) {
        var key = httpStreamCallbackKey(callId, streamId);
        var error = httpStreamErrors[key];
        delete httpStreamErrors[key];
        return error;
    }
    function dispatchHttpStreamEvent(callId, streamId, event) {
        var key = httpStreamCallbackKey(callId, streamId);
        var registration = httpStreamCallbacks[key];
        if (!registration || httpStreamErrors[key] !== undefined) return;
        var previousCallId = root.__operitCurrentCallId;
        if (!root.__operitActivateCall(String(callId))) return;
        try {
            registration.callback(event);
        } catch (error) {
            httpStreamErrors[key] = asString(error);
        } finally {
            root.__operitRestoreCallContext(root.__operitRestoreLiveCallId(previousCallId, String(callId)));
        }
    }
    root.__operitExpose('__operitRegisterHttpStreamCallback', registerHttpStreamCallback);
    root.__operitExpose('__operitUnregisterHttpStreamCallback', unregisterHttpStreamCallback);
    root.__operitExpose('__operitTakeHttpStreamError', takeHttpStreamError);
    root.__operitExpose('__operitDispatchHttpStreamEvent', dispatchHttpStreamEvent);

    var deviceInvocationSequence = 0;

    /** Executes an explicit-device request without placing routing metadata in tool parameters. */
    function deviceToolCall(nodeId, toolType, toolName, params, options, action) {
        try {
            validateOptions(options);
            options = options || {};
            var signal = options.signal;
            if (signal !== undefined && (!signal || typeof signal.aborted !== 'boolean' ||
                typeof signal.addEventListener !== 'function' || typeof signal.removeEventListener !== 'function')) {
                throw new TypeError('Device signal must be an AbortSignal');
            }
            if (signal && signal.aborted) throw new Error('Device tool call cancelled');
            var invocationId = String(root.__operitCurrentCallId) + ':' + Date.now().toString(36) +
                ':' + (++deviceInvocationSequence) + ':' + Math.random().toString(36).slice(2);
            var metadata = {nodeId: nodeId, invocationId: invocationId,
                action: action || 'execute', timeoutMs: options.timeoutMs === undefined ? 120000 : options.timeoutMs};
            if (typeof root.__operitNativeCallToolStructured !== 'function') {
                throw new Error('Required host binding __operitNativeCallToolStructured is unavailable');
            }
            return new Promise(function(resolve, reject) {
                var settled = false;
                var cancellations = options.__deviceCancellations;
                /** Releases signal and view cancellation registrations after settlement. */
                function cleanup() {
                    if (signal) signal.removeEventListener('abort', abort);
                    if (cancellations) {
                        var index = cancellations.indexOf(abort);
                        if (index !== -1) cancellations.splice(index, 1);
                    }
                }
                /** Cancels this exact device invocation and settles its public Promise. */
                function abort() {
                    if (settled) return;
                    settled = true;
                    cleanup();
                    var cancel = {nodeId: nodeId, invocationId: invocationId, action: 'cancel', timeoutMs: metadata.timeoutMs};
                    invokeHostAsync(root.__operitNativeCallToolStructured,
                        ['default', '__device_cancel', {}, String(root.__operitCurrentCallId), cancel], parseToolResult).catch(function() {});
                    reject(new Error('Device tool call cancelled'));
                }
                var pending = invokeHostAsync(root.__operitNativeCallToolStructured,
                    [toolType, toolName, clonePlainObject(params), String(root.__operitCurrentCallId), metadata], parseToolResult);
                if (cancellations) cancellations.push(abort);
                if (signal) {
                    signal.addEventListener('abort', abort, {once: true});
                    if (signal.aborted) abort();
                }
                pending.then(function(value) {
                    if (settled) {
                        // An opening can win the remote race after local cancellation.
                        if (action === 'transport' && params.op === 'open' && value && value.handle) {
                            invokeHostAsync(root.__operitNativeCallToolStructured,
                                ['default', '__device_transport', {op:'close',handle:value.handle}, String(root.__operitCurrentCallId),
                                    {nodeId:nodeId,invocationId:invocationId+':close',action:'transport',timeoutMs:metadata.timeoutMs}], parseToolResult).catch(function() {});
                        }
                        return;
                    }
                    settled = true; cleanup(); resolve(value);
                }, function(error) {
                    if (settled) return;
                    settled = true; cleanup(); reject(error);
                });
            });
        } catch (error) { return Promise.reject(error); }
    }

    root.__operitExpose('__operitDeviceToolCall', deviceToolCall);
    root.__operitExpose('__operitInvokeHostAsync', invokeHostAsync);
    root.__operitExpose('toolCall', toolCall);
})();
