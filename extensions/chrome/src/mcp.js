// The extension as an MCP server (JSON-RPC 2.0): FlowShip is the client. Chrome's
// native messaging carries one JSON message per call, so there is no line
// framing here. Methods: initialize, notifications/initialized, ping,
// tools/list, tools/call. Everything else gets -32601.

export const PROTOCOL_VERSIONS = ['2025-11-25', '2025-06-18'];

const PARSE = -32700;
const INVALID_REQUEST = -32600;
const METHOD_NOT_FOUND = -32601;
const INVALID_PARAMS = -32602;
const INTERNAL = -32603;

const reply = (id, result) => ({ jsonrpc: '2.0', id, result });
const fail = (id, code, message) => ({ jsonrpc: '2.0', id: id === undefined ? null : id, error: { code, message } });

/** A tool result the model reads: one text block, plus data FlowShip can use. */
export function ok(text, data) {
  const result = { content: [{ type: 'text', text }] };
  if (data !== undefined) result.structuredContent = data;
  return result;
}

/** A tool result that reports a problem in words, with a stable code. */
export function problem(code, text) {
  return { content: [{ type: 'text', text }], structuredContent: { code }, isError: true };
}

/** Checks arguments against the small schema subset the tools use; returns a sentence or null. */
export function checkArguments(schema, args) {
  const props = (schema && schema.properties) || {};
  for (const key of (schema && schema.required) || []) {
    if (args[key] === undefined || args[key] === null) return `"${key}" is required.`;
  }
  for (const [key, value] of Object.entries(args)) {
    const spec = props[key];
    if (!spec) return `"${key}" is not a known argument. Known arguments: ${Object.keys(props).join(', ') || 'none'}.`;
    const type = spec.type;
    const good = type === 'integer' ? Number.isInteger(value) : type === 'number' ? typeof value === 'number' : type === 'array' ? Array.isArray(value) : typeof value === type;
    if (type && !good) return `"${key}" must be ${type === 'integer' ? 'a whole number' : `a ${type}`}.`;
    if (spec.enum && !spec.enum.includes(value)) return `"${key}" must be one of ${spec.enum.join(', ')}.`;
    if (type === 'string' && spec.maxLength && value.length > spec.maxLength) return `"${key}" must have at most ${spec.maxLength} characters.`;
    if (type === 'string' && spec.minLength && value.length < spec.minLength) return `"${key}" must not be empty.`;
    if (typeof value === 'number' && spec.minimum !== undefined && value < spec.minimum) return `"${key}" must be at least ${spec.minimum}.`;
    if (typeof value === 'number' && spec.maximum !== undefined && value > spec.maximum) return `"${key}" must be at most ${spec.maximum}.`;
  }
  return null;
}

/**
 * Makes the server. `tools` are `{name, title, description, inputSchema, annotations, run(args, ctx)}`;
 * `run` returns an MCP tool result (use `ok` and `problem`). `handle(message)` takes one parsed
 * JSON-RPC message and resolves to the reply, or to null when nothing is sent back.
 */
export function createServer({ name, title, version, tools, onNotification }) {
  const byName = new Map(tools.map((t) => [t.name, t]));
  let initialized = false;

  async function handle(message) {
    if (message === null || typeof message !== 'object' || Array.isArray(message)) return fail(null, INVALID_REQUEST, 'A JSON-RPC message must be an object.');
    const { id, method, params } = message;
    const isRequest = id !== undefined && id !== null;
    if (typeof method !== 'string') {
      // A reply to something this server never asked, or junk.
      return isRequest && ('result' in message || 'error' in message) ? null : fail(id, INVALID_REQUEST, 'Not a JSON-RPC request.');
    }
    if (!isRequest) {
      if (method === 'notifications/initialized') initialized = true;
      else if (onNotification) onNotification(method, params);
      return null;
    }
    if (params !== undefined && (params === null || typeof params !== 'object' || Array.isArray(params))) return fail(id, INVALID_PARAMS, 'params must be an object.');
    switch (method) {
      case 'initialize': {
        const asked = params && params.protocolVersion;
        if (typeof asked !== 'string') return fail(id, INVALID_PARAMS, 'initialize needs protocolVersion (a string).');
        const version2 = PROTOCOL_VERSIONS.includes(asked) ? asked : PROTOCOL_VERSIONS[0];
        return reply(id, {
          protocolVersion: version2,
          capabilities: { tools: { listChanged: false } },
          serverInfo: { name, title, version },
          instructions: 'This is the browser side of Flow. It works in Chrome tabs through the FlowShip app on this computer.',
        });
      }
      case 'ping':
        return reply(id, {});
      case 'tools/list':
        return reply(id, { tools: tools.map(({ name: n, title: t, description, inputSchema, annotations }) => ({ name: n, title: t, description, inputSchema, annotations })) });
      case 'tools/call': {
        const toolName = params && params.name;
        const tool = typeof toolName === 'string' ? byName.get(toolName) : undefined;
        if (!tool) return fail(id, INVALID_PARAMS, `Unknown tool: ${String(toolName)}.`);
        const args = params.arguments === undefined || params.arguments === null ? {} : params.arguments;
        if (typeof args !== 'object' || Array.isArray(args)) return fail(id, INVALID_PARAMS, 'params.arguments must be an object.');
        const wrong = checkArguments(tool.inputSchema, args);
        if (wrong) return reply(id, problem('invalid_params', wrong));
        try {
          return reply(id, await tool.run(args, { initialized }));
        } catch (e) {
          return reply(id, problem('internal_error', `The extension hit an error: ${e && e.message ? e.message : e}`));
        }
      }
      default:
        return fail(id, METHOD_NOT_FOUND, `Method not found: ${method}.`);
    }
  }

  /** Same as `handle` for text that may not be JSON. */
  async function handleText(text) {
    let message;
    try {
      message = JSON.parse(text);
    } catch {
      return fail(null, PARSE, 'Parse error.');
    }
    try {
      return await handle(message);
    } catch (e) {
      return fail(message && message.id, INTERNAL, String(e && e.message ? e.message : e));
    }
  }

  return { handle, handleText };
}
