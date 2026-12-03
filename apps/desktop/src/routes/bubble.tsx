/*
 * /bubble: the content of the non-activating speech bubble panel. Transparent
 * page, bubble anchored bottom centre, driven entirely by native events.
 */
import { useEffect, useRef, useState } from 'react';
import { bridge } from '@/bridge';
import type { BubbleSnapshot } from '@/bridge/types';
import { SpeechBubble } from '@/components/speech-bubble';

export function BubbleRoute() {
  const [snapshot, setSnapshot] = useState<BubbleSnapshot>({ state: 'hidden' });
  const level = useRef(0);

  useEffect(() => {
    document.documentElement.style.background = 'transparent';
    document.body.style.background = 'transparent';
    const offBubble = bridge.on('bubble', setSnapshot);
    const offLevel = bridge.on('level', (l) => {
      level.current = l;
    });
    void bridge.dictation.snapshot().then(setSnapshot);
    return () => {
      offBubble();
      offLevel();
    };
  }, []);

  return (
    <div className="fixed inset-0 flex items-end justify-center pb-3">
      <SpeechBubble
        snapshot={snapshot}
        getLevel={() => level.current}
        onStop={() => void bridge.dictation.stop()}
        onCancel={() => void bridge.dictation.cancel()}
        onUndo={() => void bridge.dictation.undo()}
        onCopy={() => void bridge.dictation.copyLast()}
        onAction={() => void bridge.dictation.action()}
      />
    </div>
  );
}
