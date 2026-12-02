// The app's name lives in brand.json. This keeps the few places that cannot
// import it (the Tauri config) in sync, so a rename stays one commit.
import { readFileSync, existsSync } from 'node:fs';

const brand = JSON.parse(readFileSync(new URL('../brand.json', import.meta.url), 'utf8'));
const confPath = new URL('../apps/desktop/src-tauri/tauri.conf.json', import.meta.url);
if (!existsSync(confPath)) {
  console.log('tauri.conf.json not present yet; nothing to check.');
  process.exit(0);
}
const conf = JSON.parse(readFileSync(confPath, 'utf8'));
const errors = [];
if (conf.productName !== brand.name) errors.push(`productName ${conf.productName} != brand.name ${brand.name}`);
if (conf.identifier !== brand.bundleId) errors.push(`identifier ${conf.identifier} != brand.bundleId ${brand.bundleId}`);
if (errors.length) {
  console.error(errors.join('\n'));
  process.exit(1);
}
console.log(`Brand is consistent: ${brand.name} (${brand.bundleId}).`);
