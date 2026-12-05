// No test may reach the network. Every test file of the cloud service loads
// this module (directly, or through fakes.mjs); a test in live.test.mjs fails
// when one does not. In that process fetch refuses any address off this
// computer, so a service built without its stand-in addresses (an old build, a
// missing parameter) fails here instead of calling Stripe, Google or a model
// provider. The live database test (remote-live.test.mjs) narrows it to
// exactly the database's host, and only when it is asked to run.

/** The addresses on this computer that the tests' stand-ins listen on. */
export const LOCAL_HOSTS = ['127.0.0.1', 'localhost', '[::1]', '::1'];

let allowed = new Set(LOCAL_HOSTS);
const realFetch = globalThis.fetch;
const guarded = (input, init) => {
  const host = new URL(String(input instanceof Request ? input.url : input)).hostname;
  if (!allowed.has(host)) return Promise.reject(new Error(`no network in tests: ${host}`));
  return realFetch(input, init);
};
guarded.networkGuard = true;
globalThis.fetch = guarded;

/** From now on, fetch reaches exactly `hosts` and nothing else (the live database test). */
export function onlyHosts(hosts) {
  allowed = new Set(hosts);
}
