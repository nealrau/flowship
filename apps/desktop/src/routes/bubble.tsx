/*
 * /bubble: the content of the non-activating speech bubble panel. Transparent
 * page, bubble anchored bottom centre, driven entirely by native events.
 * The bubble pixels in when it appears and out when it leaves
 * (components/popup-motion.tsx); the window itself never moves or resizes.
 */
import { useEffect, useRef, useState } from 'react';
import { bridge, isNative } from '@/bridge';
import type { HitRect } from '@/bridge/areas/triggers';
import { BubbleBoundary } from '@/components/bubble-boundary';
import type { BubbleSnapshot } from '@/bridge/types';
import { SpeechBubble } from '@/components/speech-bubble';
import { PopupLayer, usePopupMotion, type PopupPhase } from '@/components/popup-motion';
import { TranscriptBox, useLiveTranscript } from '@/components/transcript-box';

const HIDDEN: BubbleSnapshot = { state: 'hidden' };

/**
 * What the bubble shows: the live snapshot, or while it leaves, the last one
 * that was on screen (the live one is already hidden), and nothing once gone.
 */
export function bubbleOnScreen(phase: PopupPhase, snapshot: BubbleSnapshot, held: BubbleSnapshot): BubbleSnapshot {
  if (phase === 'hidden') return HIDDEN;
  return snapshot.state === 'hidden' ? held : snapshot;
}

/**
 * The snapshot kept for the leave: the last one that showed something, and
 * nothing once the popup is gone, so the page does not keep the last words
 * (a copied text, say) in memory after the leave.
 */
export function nextHeld(held: BubbleSnapshot, change: { snapshot: BubbleSnapshot } | { phase: PopupPhase }): BubbleSnapshot {
  if ('phase' in change) return change.phase === 'hidden' ? HIDDEN : held;
  return change.snapshot.state === 'hidden' ? held : change.snapshot;
}

/** The final text, said once when it is in (never the live words): the last stage of a finished dictation. */
export function finalText(snapshot: BubbleSnapshot): string | undefined {
  if (snapshot.state !== 'inserted' && snapshot.state !== 'copied') return undefined;
  return snapshot.transcript?.[snapshot.transcript.length - 1]?.text;
}

/** The buttons' rectangles in the popup window, for the panel to take clicks only there. */
export function buttonRects(root: ParentNode | null): HitRect[] {
  if (!root) return [];
  return Array.from(root.querySelectorAll('button')).map((b) => {
    const r = b.getBoundingClientRect();
    return { x: Math.floor(r.left), y: Math.floor(r.top), width: Math.ceil(r.width), height: Math.ceil(r.height) };
  });
}

export function BubbleRoute() {
  const [snapshot, setSnapshot] = useState<BubbleSnapshot>(HIDDEN);
  const [held, setHeld] = useState<BubbleSnapshot>(HIDDEN);
  const [session, setSession] = useState(0);
  const level = useRef(0);
  const popup = useRef<HTMLDivElement | null>(null);
  const sentHits = useRef('');
  const phase = usePopupMotion(snapshot.state !== 'hidden');

  useEffect(() => {
    document.documentElement.style.background = 'transparent';
    document.body.style.background = 'transparent';
    const apply = (next: BubbleSnapshot) => {
      setSnapshot(next);
      setHeld((held) => nextHeld(held, { snapshot: next }));
    };
    // The app sends this popup its own snapshot, with the transcript; the browser preview sends "bubble".
    const offBubble = isNative ? bridge.on('bubble-popup', apply) : bridge.on('bubble', apply);
    const offLevel = bridge.on('level', (l) => {
      level.current = l;
    });
    void bridge.dictation.snapshot().then(apply);
    return () => {
      offBubble();
      offLevel();
    };
  }, []);

  useEffect(() => {
    setHeld((held) => nextHeld(held, { phase }));
    // A popup that failed starts fresh next time.
    if (phase === 'hidden') setSession((s) => s + 1);
  }, [phase]);

  const shown = bubbleOnScreen(phase, snapshot, held);
  // The words live only here, and only while the popup is on screen.
  const live = useLiveTranscript(shown, phase);

  // The panel takes clicks only over the popup's buttons: tell the app where they are after each change.
  useEffect(() => {
    const rects = phase === 'shown' || phase === 'enter' ? buttonRects(popup.current) : [];
    const key = JSON.stringify(rects);
    if (key === sentHits.current) return;
    sentHits.current = key;
    void bridge.triggers.bubbleHits(rects).catch(() => undefined);
  });

  const handlers = {
    getLevel: () => level.current,
    onStop: () => void bridge.dictation.stop(),
    onCancel: () => void bridge.dictation.cancel(),
    onUndo: () => void bridge.dictation.undo(),
    onCopy: () => void bridge.dictation.copyLast(),
    onAction: () => void bridge.dictation.action(),
  };
  const compact = <SpeechBubble snapshot={{ ...shown, live: false }} {...handlers} />;

  return (
    <div className="fixed inset-0 flex items-end justify-center pb-3">
      <BubbleBoundary key={`route-${session}`} fallback={<PopupLayer phase={phase}>{compact}</PopupLayer>}>
        <PopupLayer phase={phase}>
          <div ref={popup} className="contents">
            <BubbleBoundary key={`box-${session}`} fallback={compact}>
              <SpeechBubble
                snapshot={shown}
                renderTranscript={(text) => <TranscriptBox transcript={live.transcript} now={live.now} text={text} liveWords={shown.liveWords ?? false} announce={finalText(shown)} onLines={live.onLines} />}
                {...handlers}
              />
            </BubbleBoundary>
          </div>
        </PopupLayer>
      </BubbleBoundary>
    </div>
  );
}
