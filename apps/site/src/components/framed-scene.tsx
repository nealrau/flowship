/*
 * A section scene in a stepped ink frame with a hard shadow, drawn by the art
 * package's PixelScene. The frame is 512 + 2 px wide at most, so on 1x, 2x,
 * and 3x screens the scene lands on exactly 2 CSS px per art pixel; on phones
 * PixelScene's fit="fill" fills the column (the art doc's advice for narrow
 * screens). PixelScene handles theme, stepped playback, pausing off screen,
 * reduced motion, and the alt text.
 */
import { PixelScene } from '@art/PixelScene.tsx';
import type { SceneId } from '@art/scenes/index.ts';
import { useMedia } from '@site/lib/media';
import { cn } from '@ui/lib/utils';

export function FramedScene({ id, className }: { id: SceneId; className?: string }) {
  const narrow = useMedia('(max-width: 639px)');
  return (
    <div className={cn('px-shadow w-full max-w-[514px]', className)}>
      <div className="px-frame p-px [--frame-fill:var(--ink)]">
        <PixelScene scene={id} fit={narrow ? 'fill' : 'pixel'} />
      </div>
    </div>
  );
}
