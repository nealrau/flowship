import { useRoute } from '@/lib/router';
import { Gallery } from '@/routes/gallery';
import { BubbleRoute } from '@/routes/bubble';
import { Playground } from '@/routes/playground';

export function App() {
  const route = useRoute();
  if (route.startsWith('/gallery')) return <Gallery />;
  if (route.startsWith('/bubble')) return <BubbleRoute />;
  return <Playground />;
}
