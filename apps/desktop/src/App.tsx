import { useRoute } from '@/lib/router';
import { isNative } from '@/bridge';
import { Gallery } from '@/routes/gallery';
import { BubbleRoute } from '@/routes/bubble';
import { Playground } from '@/routes/playground';
import { MainWindow } from '@/routes/main';
import { Onboarding } from '@/routes/onboarding';
import { PreviewMenu } from '@/components/preview-menu';
import { AgentOverlay } from '@/components/agent-overlay';
import { ApprovalsRoute } from '@/routes/approvals';
import { NotchRoute } from '@/routes/notch';
import { NotchPreview } from '@/routes/notch-preview';
import { FadePreview } from '@/routes/fade-preview';
import { FlowPreview } from '@/routes/flow-preview';
import { lazy, Suspense } from 'react';
import { useDeviceMotion } from '@/lib/use-device';

// The lesson board is its own window, and its code is loaded only there.
const LessonRoute = lazy(() => import('@/routes/lesson').then((m) => ({ default: m.LessonRoute })));

// The marketing site is only part of the local preview (pnpm dev). Production
// builds of the native app drop this import entirely.
const ModelsPreview = import.meta.env.DEV ? lazy(() => import('@/routes/models-preview').then((m) => ({ default: m.ModelsPreview }))) : null;
const SiteApp = import.meta.env.DEV ? lazy(() => import('@site/App').then((m) => ({ default: m.App }))) : null;

/*
 * One dev server, every surface. In the native app, windows load hash routes
 * (#/, #/bubble, #/notch, #/onboarding). In the browser preview (pnpm dev), the
 * marketing site is at /, the app at /app, the gallery at /gallery, and the
 * notch surface at /notch (live, on the mock bridge) and /notch-preview (every state), and the Agent-mode
 * entrance at /fade-preview (frozen at ?t= ms), Flow's action animations at /flow-preview,
 * and a lesson at /lesson (?demo=ions, pythagoras, revolution or eclipse).
 */
export function App() {
  const route = useRoute();
  // The performance choice sets how much this window animates (idea 10).
  useDeviceMotion();
  if (route.startsWith('/bubble')) return <BubbleRoute />;
  if (route.startsWith('/overlay')) return <AgentOverlay />;
  if (route.startsWith('/approvals')) return <ApprovalsRoute />;
  // Every state of the notch surface side by side, for screenshots and measuring (browser preview).
  if (route.startsWith('/notch-preview')) return <NotchPreview />;
  // The Agent-mode entrance frozen at ?t= ms, with a strip of 8 frames (browser preview).
  if (route.startsWith('/fade-preview')) return <FadePreview />;
  // Every one of Flow's action animations side by side (browser preview).
  if (route.startsWith('/flow-preview')) return <FlowPreview />;
  // Every lesson model, light and dark (browser preview).
  if (ModelsPreview && route.startsWith('/models-preview')) return <Suspense fallback={null}><ModelsPreview /></Suspense>;
  if (route.startsWith('/notch')) return <NotchRoute />;
  // A lesson: Flow teaching on its board (docs/lessons.md).
  if (route.startsWith('/lesson')) {
    return (
      <Suspense fallback={null}>
        <LessonRoute />
      </Suspense>
    );
  }

  let page;
  if (route.startsWith('/gallery')) page = <Gallery />;
  else if (route.startsWith('/onboarding')) page = <Onboarding />;
  else if (route.startsWith('/playground')) page = <Playground />;
  else if (route.startsWith('/app') || isNative) page = <MainWindow />;
  else page = SiteApp ? (
    <Suspense fallback={null}>
      <SiteApp />
    </Suspense>
  ) : (
    <MainWindow />
  );

  return (
    <>
      {page}
      {!isNative && <PreviewMenu route={route} />}
    </>
  );
}
