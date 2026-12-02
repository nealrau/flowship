/*
 * Deterministic fallback that turns rambling speech into a structured agentic
 * task (goal, context, constraints, done-when). The native engine first tries
 * a language model; this keeps Code mode useful when none is available, and it
 * is what the browser preview uses.
 */
import type { StructuredTask } from '@/bridge/types';

const FILLERS = /\b(um+|uh+|erm+|hmm+|you know|i guess|kind of|sort of|basically|like)\b[,]?\s*/gi;
const CONSTRAINT = /\b(don't|do not|never|without|must|should not|shouldn't|only|keep|avoid|make sure|no more than|at most|careful)\b/i;
const DONE = /\b(done when|when it|so that|until|should pass|tests? pass|is green|works when|acceptance)\b/i;
const GOAL = /\b(i want|i need|we need|can you|could you|please|let's|lets|add|fix|build|make|create|refactor|write|update|remove|rename|implement)\b/i;

function sentences(text: string): string[] {
  return text
    .replace(FILLERS, '')
    .split(/(?<=[.!?])\s+|\s*\b(?:and then|also|oh and|plus)\b\s*/i)
    .map((s) => s.trim().replace(/^[,;:\s]+|[,;:\s]+$/g, ''))
    .filter((s) => s.length > 2);
}

function tidy(s: string): string {
  const t = s.replace(/^(so|okay|ok|right|well)[,\s]+/i, '').replace(/^(i want you to|can you|could you|please)\s+/i, '');
  const cap = t.charAt(0).toUpperCase() + t.slice(1);
  return /[.!?]$/.test(cap) ? cap : `${cap}.`;
}

export function shapeSpokenTask(spoken: string): StructuredTask {
  const parts = sentences(spoken);
  const goalIndex = Math.max(0, parts.findIndex((p) => GOAL.test(p)));
  const goal = parts[goalIndex] ? tidy(parts[goalIndex]) : '';
  const constraints: string[] = [];
  const doneWhen: string[] = [];
  const context: string[] = [];
  parts.forEach((p, i) => {
    if (i === goalIndex) return;
    if (DONE.test(p)) doneWhen.push(tidy(p.replace(/^.*?\b(done when|when)\b\s*/i, '')));
    else if (CONSTRAINT.test(p)) constraints.push(tidy(p));
    else context.push(tidy(p));
  });
  if (doneWhen.length === 0 && goal) doneWhen.push('The change works and existing tests still pass.');
  return { goal, context: context.join(' '), constraints, doneWhen };
}

export function taskToPrompt(task: StructuredTask): string {
  const lines = [`Goal: ${task.goal}`];
  if (task.context) lines.push('', `Context: ${task.context}`);
  if (task.constraints.length) lines.push('', 'Constraints:', ...task.constraints.map((c) => `- ${c}`));
  if (task.doneWhen.length) lines.push('', 'Done when:', ...task.doneWhen.map((d) => `- ${d}`));
  return lines.join('\n');
}
