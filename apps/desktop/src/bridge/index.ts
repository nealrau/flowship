import type { Bridge } from './types';
import { mockBridge } from './mock';
import { tauriBridge } from './tauri';

/** True inside the Tauri webview; false in a plain browser (pnpm dev). */
export const isNative = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

export const bridge: Bridge = isNative ? tauriBridge : mockBridge;
export type * from './types';
