/*
 * Code session events as terminal text. The Terminal maps ANSI colors onto
 * FlowShip tokens (green to moss, yellow to sepia, blue to slate, red to a mark
 * highlight, grays to ink tones), and every colored line also starts with a
 * textual marker, so color never carries meaning alone:
 *
 *   #  session notes (slate)          >  a tool Code used on its own (slate)
 *   ?  waiting for your OK (sepia)     +  allowed or succeeded (moss)
 *   !  denied, stopped or failed       $  the exact command
 */
import type { CodeEvent, RiskLevel, StructuredTask } from '@/bridge/types';

const ESC = '\u001b[';
const wrap = (open: string, close: string) => (s: string) => `${ESC}${open}m${s}${ESC}${close}m`;

export const ansi = {
  strong: wrap('1', '22'),
  faint: wrap('90', '39'),
  muted: wrap('38;5;244', '39'),
  slate: wrap('34', '39'),
  moss: wrap('32', '39'),
  sepia: wrap('33', '39'),
  alarm: wrap('31', '39'),
};

export interface ToolRequest {
  id: string;
  tool: string;
  summary: string;
  command?: string;
  path?: string;
  diff?: string;
  risk: RiskLevel;
}

export type Decision = 'allow-once' | 'always-allow' | 'deny';

const PREVIEW_LINES = 8;

/** Output under a tool line: indented, quiet, and cut after a few lines. */
function preview(output: string): string {
  const lines = output.replace(/\r\n/g, '\n').replace(/\n+$/, '').split('\n');
  if (lines.length === 1 && lines[0] === '') return '';
  const shown = lines.slice(0, PREVIEW_LINES).map((line) => `    ${ansi.muted(line)}`);
  const rest = lines.length - PREVIEW_LINES;
  if (rest > 0) shown.push(`    ${ansi.faint(`... ${rest} more ${rest === 1 ? 'line' : 'lines'}`)}`);
  return `${shown.join('\n')}\n`;
}

const countLines = (text: string) => text.replace(/\n+$/, '').split('\n').length;

export function sessionStart(task: StructuredTask | string, dir: string, provider: string): string {
  const lines = [`${ansi.slate('#')} ${ansi.slate(`New session in ${dir}, sent to ${provider} with your key`)}`];
  if (typeof task === 'string') {
    for (const line of task.trim().split('\n')) lines.push(`${ansi.faint('>')} ${line}`);
  } else {
    lines.push(`${ansi.faint('>')} ${ansi.strong('Goal')} ${task.goal}`);
    if (task.context) lines.push(`${ansi.faint('>')} ${ansi.strong('Context')} ${task.context}`);
    for (const c of task.constraints) lines.push(`${ansi.faint('>')} ${ansi.strong('Constraint')} ${c}`);
    for (const d of task.doneWhen) lines.push(`${ansi.faint('>')} ${ansi.strong('Done when')} ${d}`);
  }
  return `${lines.join('\n')}\n\n`;
}

/** Reads (and any other look-only tool) run on their own; everything else asks. */
export function isAutomatic(request: Pick<ToolRequest, 'tool' | 'risk'>): boolean {
  return request.risk === 'read' || request.tool === 'read_file';
}

function target(request: ToolRequest): string {
  if (request.command) return `${ansi.faint('$')} ${request.command}`;
  if (request.path) return ansi.sepia(request.path);
  return request.summary;
}

export function requestLine(request: ToolRequest): string {
  if (isAutomatic(request)) return `${ansi.slate('>')} ${ansi.slate(request.tool)} ${target(request)}  ${ansi.faint('(reading is automatic)')}\n`;
  const about = request.command || request.path ? `  ${ansi.muted(request.summary)}` : '';
  return `${ansi.sepia('?')} ${ansi.slate(request.tool)} ${target(request)}${about}\n  ${ansi.faint('waiting for your OK below')}\n`;
}

export function decisionLine(request: ToolRequest, decision: Decision, auto = false): string {
  if (decision === 'deny') return `${ansi.sepia('!')} ${ansi.sepia('denied by you:')} ${request.tool}\n`;
  if (auto) return `${ansi.moss('+')} ${ansi.moss('allowed:')} ${request.tool} ${ansi.faint('(you chose Always allow for this session)')}\n`;
  return `${ansi.moss('+')} ${ansi.moss(decision === 'always-allow' ? 'allowed for this session:' : 'allowed once:')} ${request.tool}\n`;
}

export function resultLine(event: Extract<CodeEvent, { kind: 'tool-result' }>, request: ToolRequest | undefined, decision: Decision | null): string {
  // A denial is already on screen as its own line.
  if (!event.ok && decision === 'deny') return '';
  const tool = request?.tool ?? 'tool';
  if (!event.ok) {
    const [first = '', ...rest] = event.output.split('\n');
    return `${ansi.alarm(`! ${tool} failed:`)} ${first}\n${rest.length ? preview(rest.join('\n')) : ''}`;
  }
  if (request?.tool === 'read_file' || (request && isAutomatic(request))) {
    const what = request.path ?? request.summary;
    const n = countLines(event.output);
    return `${ansi.moss('+')} ${ansi.moss('read')} ${what} ${ansi.faint(`(${n} ${n === 1 ? 'line' : 'lines'})`)}\n${preview(event.output)}`;
  }
  if (request?.command) return `${ansi.moss('+')} ${ansi.moss('ran')} ${request.command}\n${preview(event.output)}`;
  const [first = '', ...rest] = event.output.split('\n');
  return `${ansi.moss('+')} ${ansi.moss(first || 'done')}\n${rest.length ? preview(rest.join('\n')) : ''}`;
}

export function assistantLine(text: string): string {
  return `${text.replace(/\n+$/, '')}\n`;
}

/** Token counts; the cache fields come only when the provider read or wrote its prompt cache. */
export interface TokenUsage {
  inputTokens: number;
  outputTokens: number;
  cacheReadTokens?: number;
  cacheWriteTokens?: number;
}

export function usageText(usage: TokenUsage): string {
  const cached = usage.cacheReadTokens ? ` (${usage.cacheReadTokens.toLocaleString()} read from the cache, which costs much less)` : '';
  return `${usage.inputTokens.toLocaleString()} tokens in${cached}, ${usage.outputTokens.toLocaleString()} tokens out`;
}

export function doneLine(usage?: TokenUsage): string {
  return `\n${ansi.slate('#')} ${ansi.slate(usage ? `Done. ${usageText(usage)}.` : 'Done.')}\n`;
}

export function errorLine(message: string): string {
  return `${ansi.alarm('! error:')} ${message}\n`;
}

export function stoppedLine(): string {
  return `\n${ansi.sepia('!')} ${ansi.sepia('Stopped by you.')} ${ansi.faint('Nothing else runs in this session.')}\n`;
}
