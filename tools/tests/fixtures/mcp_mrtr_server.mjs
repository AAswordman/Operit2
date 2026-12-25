// Run alongside @modelcontextprotocol/server 2.6.0, @modelcontextprotocol/node 2.1.3 and zod 4.
import { createServer } from 'node:http';
import { McpServer, createMcpHandler, inputRequired } from '@modelcontextprotocol/server';
import { toNodeHandler } from '@modelcontextprotocol/node';
import { z } from 'zod';

const version = '2026-07-28';

/// Serves modern requests only, using the official SDK's envelope and tool validation.
function factory() {
  const server = new McpServer(
    { name: 'operit-mrtr-integration', version: '1.0.0' },
    { supportedProtocolVersions: [version] },
  );
  server.registerTool('plan', { inputSchema: z.object({ city: z.string() }) }, ({ city }, ctx) => {
    const answers = ctx.mcpReq.inputResponses;
    if (!answers) {
      return inputRequired({
        inputRequests: {
          room: inputRequired.elicit({
            message: 'Choose a room',
            requestedSchema: z.object({ kind: z.enum(['single', 'double']) }),
          }),
          folders: inputRequired.listRoots(),
        },
        requestState: 'test:round-one',
      });
    }
    if (answers.room) {
      if (answers.room.action !== 'accept' || answers.room.content.kind !== 'double'
          || answers.folders.roots[0]?.uri !== 'file:///example') throw new Error('incorrect first response');
      return inputRequired({
        inputRequests: {
          summary: inputRequired.createMessage({
            messages: [{ role: 'user', content: { type: 'text', text: city } }],
            maxTokens: 48,
          }),
        },
        requestState: 'test:round-two',
      });
    }
    if (answers.summary?.content?.text !== 'visit ' + city || answers.folders) {
      throw new Error('incorrect second response');
    }
    return { content: [{ type: 'text', text: 'complete ' + city }] };
  });
  return server;
}

const handler = createMcpHandler(factory, { legacy: 'reject' });
const ids = new Set();
const serve = toNodeHandler({
  async fetch(request) {
    const body = await request.clone().json();
    if (request.headers.get('mcp-protocol-version') !== version ||
        body.params._meta['io.modelcontextprotocol/protocolVersion'] !== version ||
        request.headers.get('mcp-method') !== body.method) throw new Error('wrong protocol');
    if (body.method === 'server/discover') ids.clear();
    if (ids.has(body.id)) throw new Error('duplicate request id');
    ids.add(body.id);
    if (body.method === 'tools/call') {
      const { inputResponses, requestState, arguments: args } = body.params;
      const expected = inputResponses?.room ? 'test:round-one' : inputResponses?.summary ? 'test:round-two' : undefined;
      if (requestState !== expected || args.city !== 'Hangzhou' || request.headers.get('mcp-name') !== 'plan') {
        throw new Error('bad continuation');
      }
    }
    console.log(JSON.stringify({ method: body.method, id: body.id, version, inputs: Object.keys(body.params.inputResponses ?? {}) }));
    return handler.fetch(request);
  },
});
const http = createServer(serve);
http.listen(0, '127.0.0.1', () => console.log('http://127.0.0.1:' + http.address().port + '/mcp'));
