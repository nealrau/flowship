import { useRoute } from '@/lib/router';
import { isNative } from '@/bridge';
import { Gallery } from '@/routes/gallery';
import { BubbleRoute } from '@/routes/bubble';
import { Playground } from '@/routes/playground';
import { PreviewMenu } from '@/components/preview-menu';
import { App as SiteApp } from '@site/App';

/*
 * One dev server, every surface. In the native app, windows load hash routes
 * (#/, #/bubble, #/onboarding). In the browser preview (pnpm dev), the
 * marketing site is at /, the app at /app, the gallery at /gallery.
 */
export function App() {
  const route = useRoute();
  if (route.startsWith('/bubble')) return <BubbleRoute />;

  let page;
  if (route.startsWith('/gallery')) page = <Gallery />;
  else if (route.startsWith('/app') || isNative) page = <Playground />;
  else page = <SiteApp />;

  return (
    <>
      {page}
      {!isNative && <PreviewMenu route={route} />}
    </>
  );
}
