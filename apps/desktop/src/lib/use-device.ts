/*
 * React hooks for the device setup (ideas 10 and 11): what this computer is
 * and what each performance choice means on it, and the page's animation level
 * following the choice.
 */
import { useCallback, useEffect, useState } from 'react';
import { bridge } from '@/bridge';
import { applyAnimation, type DeviceChange, type DeviceInfo, type DevicePreference } from '@/bridge/areas/device';

export interface DeviceState {
  info: DeviceInfo | null;
  /** Saves the choice and applies it. Resolves with what moved. `download: false` saves it without starting downloads. */
  choose: (preference: DevicePreference, options?: { download?: boolean }) => Promise<DeviceChange>;
  /** Reads the computer again (the power source and the free disk space change). */
  refresh: () => Promise<void>;
  problem: string | null;
}

/** Reading the computer gives up after this long, so a screen never waits for ever (the app has its own, shorter limits). */
export const READ_TIMEOUT_MS = 12_000;

/** A promise that rejects when it takes longer than `ms`. */
export function withTimeout<T>(promise: Promise<T>, ms: number): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error('timed out')), ms);
    promise.then(
      (value) => {
        clearTimeout(timer);
        resolve(value);
      },
      (error: unknown) => {
        clearTimeout(timer);
        reject(error instanceof Error ? error : new Error(String(error)));
      },
    );
  });
}

export function useDevice(): DeviceState {
  const [info, setInfo] = useState<DeviceInfo | null>(null);
  const [problem, setProblem] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      setInfo(await withTimeout(bridge.device.info(), READ_TIMEOUT_MS));
      setProblem(null);
    } catch {
      setProblem('I could not read this computer.');
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const choose = useCallback(async (preference: DevicePreference, options?: { download?: boolean }) => {
    const change = await bridge.device.setPreference(preference, options);
    setInfo(change.info);
    return change;
  }, []);

  return { info, choose, refresh, problem };
}

/** Keeps this page's animation level in step with the performance choice. Mount once per window. */
export function useDeviceMotion(): void {
  useEffect(() => {
    let live = true;
    void bridge.device
      .info()
      .then((info) => live && applyAnimation(info.current.animation))
      .catch(() => undefined);
    const off = bridge.on('device-profile', (event) => applyAnimation(event.animation));
    return () => {
      live = false;
      off();
    };
  }, []);
}
