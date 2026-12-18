/*
 * Flow's hand on the board: one cursor that is a pencil while it writes, a
 * highlighter, an eraser, and Flow's own pointer when it points. It lives
 * inside the board, never takes a click, and its tip is exactly where the
 * ink ends. Between pieces it waits where it stopped, moving a little, so
 * the board never looks frozen.
 */
import { flowCursorLegend } from '@ui/icons/cursor';
import type { FlowActionSpriteName } from '@ui/icons/cursor-actions';
import { flowActionHotspot, flowActionPaths, FLOW_CURSOR_SIZE } from '@ui/icons/FlowCursor';
import type { Pt } from './geometry';
import { svg, type Tool } from './pen';

const SCALE = 2;
const SPRITE: Record<Tool, FlowActionSpriteName> = { pencil: 'pencil', highlighter: 'highlighter', eraser: 'eraser', pointer: 'hover' };

export class TeachingCursor {
  readonly el: HTMLDivElement;
  private readonly hand: HTMLDivElement;
  private tools = new Map<Tool, SVGSVGElement>();
  private tool: Tool | null = null;
  /** The tip, in board pixels. */
  at: Pt = { x: 0, y: 0 };
  private seen = false;

  constructor() {
    this.el = document.createElement('div');
    this.el.className = 'lesson-cursor';
    this.el.setAttribute('aria-hidden', 'true');
    this.hand = document.createElement('div');
    this.hand.className = 'lesson-hand';
    this.el.append(this.hand);
    this.hide();
  }

  to(p: Pt, tool: Tool): void {
    this.at = p;
    if (tool !== this.tool) this.hold(tool);
    if (!this.seen) this.show();
    const hot = flowActionHotspot(SPRITE[tool], SCALE);
    this.el.style.transform = `translate3d(${(p.x - hot.x - SCALE / 2).toFixed(2)}px, ${(p.y - hot.y - SCALE / 2).toFixed(2)}px, 0)`;
  }

  /** Waiting for more to draw: a small, slow sway (lesson.css). */
  idle(on: boolean): void {
    this.hand.classList.toggle('lesson-hand-idle', on);
  }

  show(): void {
    this.seen = true;
    this.el.style.visibility = 'visible';
  }

  hide(): void {
    this.seen = false;
    this.el.style.visibility = 'hidden';
    this.idle(false);
  }

  get visible(): boolean {
    return this.seen;
  }

  /** It is Flow's pointer now, held on something. */
  get pointing(): boolean {
    return this.tool === 'pointer';
  }

  private hold(tool: Tool): void {
    this.tool = tool;
    this.el.dataset.tool = tool;
    let el = this.tools.get(tool);
    if (!el) {
      const px = FLOW_CURSOR_SIZE * SCALE;
      el = svg('svg', { viewBox: `0 0 ${FLOW_CURSOR_SIZE} ${FLOW_CURSOR_SIZE}`, width: px, height: px, 'shape-rendering': 'crispEdges' });
      for (const [ink, d] of flowActionPaths(SPRITE[tool], 1)) {
        const { cssVar, token, followsTheme, light } = flowCursorLegend[ink];
        const path = svg('path', { d });
        path.style.fill = followsTheme ? `var(${cssVar}, var(${token}))` : `var(${cssVar}, ${light})`;
        el.append(path);
      }
      this.tools.set(tool, el);
    }
    this.hand.replaceChildren(el);
  }
}
