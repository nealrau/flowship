/*
 * The motion test on the overlay (`flowship --motion-test`, src-tauri
 * motion_test.rs): while it runs, every glide of Flow's cursor that follows a
 * plan from the app is timed frame by frame, and its report (frames, the
 * longest gap between two frames, where it ended against its target) goes
 * back to the app, which writes the table. Nothing is timed otherwise.
 */
import { bridge } from '@/bridge';
import type { MotionTestReport } from '@/bridge/areas/ghost';

let active = false;
let listening = false;

/** Listens for the app's begin and end, once per page. */
export function listenMotionTest(): void {
  if (listening) return;
  listening = true;
  bridge.on('motion-test', (phase) => {
    active = phase.phase === 'begin';
  });
}

/** What one glide's frames say: `stamps` are its frame times in milliseconds. */
export function glideReport(stamps: readonly number[], target: { x: number; y: number }, ended: { x: number; y: number }): MotionTestReport {
  let worst = 0;
  for (let i = 1; i < stamps.length; i++) worst = Math.max(worst, stamps[i]! - stamps[i - 1]!);
  const durationMs = stamps.length > 1 ? stamps[stamps.length - 1]! - stamps[0]! : 0;
  return { target: [target.x, target.y], ended: [ended.x, ended.y], frames: stamps.length, worstMs: worst, durationMs };
}

/** A planned glide ended: reported while the test runs, ignored otherwise. */
export function glideEnded(stamps: readonly number[], target: { x: number; y: number }, ended: { x: number; y: number }): void {
  if (!active) return;
  void bridge.ghost.motionTestReport(glideReport(stamps, target, ended)).catch(() => {});
}
