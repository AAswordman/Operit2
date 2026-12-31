import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { test } from "node:test";

const require = createRequire(import.meta.url);
const { terminal } = require("../dist/tools.js");
const { receiveSessionRequest } = require("../dist/sessions.js");

// Compiled production tool; the host terminal is replaced with a deterministic
// stream, so these command strings are never executed.
test("terminal starts are logged without echoing the command text", async (t) => {
    const command = "printf FAKE_COMMAND_MARKER\nprintf 'Skipping inaccessible workspace path'";
    const logs = [];
    const intermediate = [];
    const calls = [];
    const original = new Map();
    const globals = {
        getChatId: () => "test-chat",
        sendIntermediateResult: (value) => intermediate.push(value),
        ToolPkg: { ipc: { call: async (_channel, request) => receiveSessionRequest(request) } },
        Tools: {
            System: {
                terminal: {
                    info: async () => ({defaultProfileId: "test-profile", profiles: [{id: "test-profile", available: true}]}),
                    async *runStream(request) {
                        calls.push(request);
                        yield {type: "start", sessionId: "test-session"};
                        yield {type: "chunk", sessionId: "test-session", chunk: "actual output\n"};
                        yield {type: "completed", result: {sessionId: "test-session", output: "actual output\n", exitCode: 0}};
                    },
                    close: async (sessionId) => {
                        calls.push({close: sessionId});
                        return {success: true};
                    },
                },
            },
        },
    };
    for (const [key, value] of Object.entries(globals)) {
        original.set(key, Object.getOwnPropertyDescriptor(globalThis, key));
        Object.defineProperty(globalThis, key, {value, configurable: true});
    }
    t.after(() => {
        for (const [key, descriptor] of original) {
            if (descriptor) Object.defineProperty(globalThis, key, descriptor);
            else delete globalThis[key];
        }
    });
    t.mock.method(console, "log", (...args) => logs.push(args.join(" ")));

    const result = await terminal({command, cwd: "/test/workspace"});
    assert.equal(calls.length, 2);
    assert.equal(calls[0].command, command);
    assert.equal(calls[0].cwd, "/test/workspace");
    assert.deepEqual(calls[1], {close: "test-session"});
    assert.deepEqual(intermediate, [{sessionId: "test-session"}, "actual output\n"]);
    assert.deepEqual(result, {sessionId: "test-session", exitCode: 0});
    assert.equal(logs.length, 1);
    assert.match(logs[0], /执行终端命令/);
    assert.doesNotMatch(logs[0], /FAKE_COMMAND_MARKER|Skipping inaccessible workspace path|\n/);
});
