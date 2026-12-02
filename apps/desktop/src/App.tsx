import { useRoute } from '@/lib/router';
import { isNative } from '@/bridge';
import { Gallery } from '@/routes/gallery';
import { BubbleRoute } from '@/routes/bubble';
import { Playground } from '@/routes/playground';
import { MainWindow } from '@/routes/main';
import { Onboarding } from '@/routes/onboarding';
import { PreviewMenu } from '@/components/preview-menu';
import { AgentOverlay } from '@/components/agent-overlay';
import { lazy, Suspense } from 'react';

// The marketing site is only part of the local preview (pnpm dev). Production
// builds of the native app drop this import entirely.
const SiteApp = import.meta.env.DEV ? lazy(() => import('@site/App').then((m) => ({ default: m.App }))) : null;

/*
 * One dev server, every surface. In the native app, windows load hash routes
 * (#/, #/bubble, #/onboarding). In the browser preview (pnpm dev), the
 * marketing site is at /, the app at /app, the gallery at /gallery.
 */
export function App() {
  const route = useRoute();
  if (route.startsWith('/bubble')) return <BubbleRoute />;
  if (route.startsWith('/overlay')) return <AgentOverlay />;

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
