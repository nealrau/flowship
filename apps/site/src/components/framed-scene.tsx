/*
 * A section scene drawn by the art package's PixelScene, either in its own
 * stepped ink frame with a hard shadow, or bare inside a window body. The
 * frame is 512 + 2 px wide at most, so on 1x, 2x, and 3x screens the scene
 * lands on exactly 2 CSS px per art pixel; on phones PixelScene's fit="fill"
 * fills the column (the art doc's advice for narrow screens). PixelScene
 * handles theme, stepped playback, pausing off screen, the OS reduced-motion
 * setting, and the alt text.
 *
 * PixelScene does not know the site's Motion switch yet, so while the switch
 * is off (and the OS has not already asked for reduced motion, which
 * PixelScene handles) the same scene is drawn by SceneView, which shows the
 * still frame. Once PixelScene honors html[data-motion="off"] this swap can go.
 */
import { PixelScene } from '@art/PixelScene.tsx';
import type { SceneId } from '@art/scenes/index.ts';
import { useMedia } from '@site/lib/media';
import { useMotion } from '@site/lib/motion';
import { SceneView } from '@site/components/scene-view';
import { cn } from '@ui/lib/utils';

export function SceneArt({ id }: { id: SceneId }) {
  const narrow = useMedia('(max-width: 639px)');
  const motion = useMotion();
  const osReduced = useMedia('(prefers-reduced-motion: reduce)');
  if (!motion && !osReduced) return <SceneView id={id} />;
  return <PixelScene scene={id} fit={narrow ? 'fill' : 'pixel'} />;
}

export function FramedScene({ id, className }: { id: SceneId; className?: string }) {
  return (
    <div className={cn('px-shadow w-full max-w-[514px]', className)}>
      <div className="px-frame p-px [--frame-fill:var(--ink)]">
        <SceneArt id={id} />
      </div>
    </div>
  );
}
