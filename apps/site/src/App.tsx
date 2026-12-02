import '@site/fonts';
import { SoundProvider } from '@site/lib/sound';
import { useMotionAttribute } from '@site/lib/motion';
import { Nav } from '@site/sections/nav';
import { Hero } from '@site/sections/hero';
import { Modes } from '@site/sections/modes';
import { Local } from '@site/sections/local';
import { Specs } from '@site/sections/specs';
import { OpenSource } from '@site/sections/open-source';
import { Download } from '@site/sections/download';
import { Footer } from '@site/sections/footer';

export function App() {
  // Mirrors the Motion switch onto <html data-motion> while the site is mounted.
  useMotionAttribute();
  return (
    <SoundProvider>
      <div className="site-root">
        <Nav />
        <main id="main" tabIndex={-1} className="outline-none">
          <Hero />
          <Modes />
          <Local />
          <Specs />
          <OpenSource />
          <Download />
        </main>
        <Footer />
      </div>
    </SoundProvider>
  );
}
