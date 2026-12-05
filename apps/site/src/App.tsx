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
import { Pricing } from '@site/sections/pricing';
import { Footer } from '@site/sections/footer';
import { Deco } from '@site/components/deco';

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
          {/* The compass rose by Specs: in its top band toward the right, or in the left margin beside its heading on wide screens. */}
          <div className="relative">
            <Specs />
            <Deco name="compass" depth={0.02} className="right-[18%] top-10 sm:block xl:right-[calc(50%+576px)] xl:top-28" />
          </div>
          <OpenSource />
          <Pricing />
          <Download />
        </main>
        <Footer />
      </div>
    </SoundProvider>
  );
}
