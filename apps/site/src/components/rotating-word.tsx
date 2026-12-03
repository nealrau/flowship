/*
 * RotatingWord: the one word in a line of copy that rotates through a short
 * list, as in the hero's "Your open source, free ..." (Wispr Flow, Dictation,
 * Agent, Coding, looping).
 *
 * Idea from "Word Carousel Text" by animbits on 21st.dev
 * (https://21st.dev/@animbits/components/text-word-carousel, no license
 * listed, so the idea only and no code copied): an inline word that cycles
 * with a vertical slide and fade. Changed: plain CSS transitions instead of
 * motion/react; the old word leaves while the new one arrives rather than one
 * after the other; every word shares one grid cell, so the box keeps the
 * widest word's width and the line never moves.
 *
 * Each word holds about 2 s, then a 350 ms ease-out slide swaps it (see
 * .site-rotor in site.css). It keeps rotating while the pointer is over the
 * hero. Under reduced motion it still rotates, with a short cross-fade instead
 * of the slide, because changing text is not movement. Only the visitor's
 * Motion switch, turned off, stops it on `words[rest]`: the switch is this
 * text's pause control. It also waits while it is off screen or the tab is
 * hidden. The words are decorative copy, so the caller hides them from
 * assistive technology and gives screen readers one static sentence instead
 * (no live region).
 */
import { useEffect, useRef, useState } from 'react';
import { useMotionChoice } from '@site/lib/motion';
import { cn } from '@ui/lib/utils';

/** A word stays this long once it has arrived; the swap itself takes SWAP_MS (as in site.css). */
const HOLD_MS = 2000;
const SWAP_MS = 350;

/** Checked at each swap rather than observed, so a missed observer callback can never freeze the word. */
function onScreen(el: HTMLElement | null): boolean {
  if (!el || document.hidden) return false;
  const r = el.getBoundingClientRect();
  return r.width > 0 && r.bottom > 0 && r.top < window.innerHeight;
}

export function RotatingWord({
  words,
  rest,
  className,
}: {
  words: readonly string[];
  /** The word shown, still, when the visitor turns the Motion switch off. */
  rest: number;
  className?: string;
}) {
  const stopped = useMotionChoice() === 'off';
  const ref = useRef<HTMLSpanElement>(null);
  const [index, setIndex] = useState(0);
  const [prev, setPrev] = useState<number | null>(null);
  // Bumped when a swap is skipped (off screen, hidden tab), so the timer re-arms.
  const [tick, setTick] = useState(0);

  // Motion switched off: rest on the chosen word, and carry on from it when it is switched back on.
  useEffect(() => {
    if (!stopped) return;
    setIndex(rest);
    setPrev(null);
  }, [stopped, rest]);

  // One swap per timer; a skipped swap waits one more hold and tries again.
  useEffect(() => {
    if (stopped || words.length < 2) return;
    const timer = window.setTimeout(() => {
      if (onScreen(ref.current)) {
        setPrev(index);
        setIndex((index + 1) % words.length);
      } else {
        setTick((t) => t + 1);
      }
    }, SWAP_MS + HOLD_MS);
    return () => window.clearTimeout(timer);
  }, [stopped, index, tick, words.length]);

  const shown = stopped ? rest : index;
  return (
    <span ref={ref} className={cn('site-rotor', className)}>
      {words.map((word, k) => (
        <span key={word} data-state={k === shown ? 'current' : !stopped && k === prev ? 'leaving' : 'waiting'}>
          {word}
        </span>
      ))}
    </span>
  );
}
