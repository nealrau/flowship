/*
 * Scenes inside the page's frames and windows.
 *
 * FramedScene: a section scene drawn by the art package's PixelScene in its
 * own stepped ink frame with a hard shadow, at most 512 + 2 px wide so 1x,
 * 2x, and 3x screens land on exactly 2 CSS px per art pixel; on phones
 * PixelScene's fit="fill" fills the column. PixelScene handles the theme,
 * stepped playback, pausing off screen, the Motion switch and reduced
 * motion, and the alt text.
 *
 * WindowScene: the scene inside a mode panel's window, drawn by SceneView
 * with a gentle parallax: its depth layers drift at 15 percent of the art's
 * own depths, so even the farthest layer moves only a few art pixels while
 * the window crosses the screen, in whole art pixels, and rests with the
 * Motion switch off or reduced motion. (PixelScene's parallax runs at full
 * depth, which suits a full-bleed banner more than a 320 px window.)
 */
import { PixelScene } from '@art/PixelScene.tsx';
import type { SceneId } from '@art/scenes/index.ts';
import { useMedia } from '@site/lib/media';
import { SceneView } from '@site/components/scene-view';
import { cn } from '@ui/lib/utils';

export function WindowScene({ id }: { id: SceneId }) {
  return <SceneView id={id} parallax parallaxStrength={0.15} />;
}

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
