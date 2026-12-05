/*
 * PixelAvatar: the account's picture as a 16 by 16 grid of big, chunky
 * pixels (idea 8, profiles). With a photo (image bytes, or a same-origin
 * object URL on the site) it decodes the image, crops it to the centered
 * square, averages it down to 16 by 16 and snaps it to a small palette
 * (pixel-avatar-math.ts). Without a photo, while one loads, or when it cannot
 * be read, it shows a pixel letter tile from the username's first letter.
 *
 * The canvas holds 16 by 16 pixels and is shown at a whole multiple of 16 CSS
 * pixels with `image-rendering: pixelated`, so every cell is a crisp square.
 * The colors come from the photo or the tile's fixed greys: the same in light
 * and dark themes. The photo stays in memory only.
 */
import { useEffect, useRef, useState } from 'react';
import { cn } from './cn';
import { AVATAR_GRID, avatarInitial, avatarSize, centerSquare, downsample, letterTile, quantize } from './pixel-avatar-math';

export interface PixelAvatarProps {
  /** The photo's bytes (the app gets them through the service with its session). */
  photo?: Uint8Array | null;
  /** Or a same-origin object URL of the photo (the site). */
  src?: string | null;
  /** The username without "@": its first letter makes the tile when there is no photo. */
  username?: string | null;
  /** CSS pixels, a whole multiple of 16 (rounded to one). 48 by default. */
  size?: number;
  className?: string;
  /** The accessible name. "@username" by default, or "Your account". */
  label?: string;
}

/** How large the photo is drawn before it is averaged down: 4 by 4 source pixels per cell. */
const SAMPLE = AVATAR_GRID * 4;

/** Loads an image address (a same-origin object URL) as an element, so no fetch is needed. */
async function loadImage(src: string): Promise<HTMLImageElement> {
  const image = new Image();
  image.decoding = 'async';
  image.src = src;
  await image.decode();
  return image;
}

/** Decodes a photo and turns it into the 16 by 16 grid. Throws when it cannot be read. */
async function photoGrid(source: Blob | HTMLImageElement): Promise<Uint8ClampedArray> {
  const bitmap = await createImageBitmap(source);
  try {
    const canvas = document.createElement('canvas');
    canvas.width = SAMPLE;
    canvas.height = SAMPLE;
    const ctx = canvas.getContext('2d', { willReadFrequently: true });
    if (!ctx) throw new Error('no canvas');
    const { sx, sy, side } = centerSquare(bitmap.width, bitmap.height);
    ctx.imageSmoothingEnabled = true;
    ctx.drawImage(bitmap, sx, sy, side, side, 0, 0, SAMPLE, SAMPLE);
    const data = ctx.getImageData(0, 0, SAMPLE, SAMPLE).data;
    return quantize(downsample(data, SAMPLE, SAMPLE, AVATAR_GRID), 4);
  } finally {
    bitmap.close();
  }
}

export function PixelAvatar({ photo, src, username, size, className, label }: PixelAvatarProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [grid, setGrid] = useState<Uint8ClampedArray | null>(null);
  const px = avatarSize(size);
  const name = label ?? (username ? `@${username}` : 'Your account');
  const initial = avatarInitial(username);

  // The photo, decoded once per photo. Any failure keeps the letter tile.
  useEffect(() => {
    setGrid(null);
    if (!photo?.length && !src) return;
    let live = true;
    (async () => {
      try {
        const source = photo?.length ? new Blob([photo.slice().buffer as ArrayBuffer]) : await loadImage(src!);
        const next = await photoGrid(source);
        if (live) setGrid(next);
      } catch {
        /* the letter tile stays */
      }
    })();
    return () => {
      live = false;
    };
  }, [photo, src]);

  // Paint the grid (the photo's, or the tile's) onto the 16 by 16 canvas.
  useEffect(() => {
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext?.('2d');
    if (!ctx) return;
    const pixels = grid ?? letterTile(initial);
    const image = ctx.createImageData(AVATAR_GRID, AVATAR_GRID);
    image.data.set(pixels);
    ctx.putImageData(image, 0, 0);
  }, [grid, initial]);

  return (
    <canvas
      ref={canvasRef}
      role="img"
      aria-label={name}
      width={AVATAR_GRID}
      height={AVATAR_GRID}
      data-pixel-avatar={grid ? 'photo' : 'letter'}
      className={cn('block shrink-0', className)}
      style={{ width: px, height: px, imageRendering: 'pixelated', background: 'rgb(58 54 49)' }}
    />
  );
}
