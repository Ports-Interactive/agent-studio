// Production releases include push. A local QA page must remain inert even
// if it is served using a copy of a release bundle.
declare const __STUDIO_PUSH__: boolean;

export function allowed(url: URL): boolean {
  return (
    __STUDIO_PUSH__ &&
    globalThis.isSecureContext &&
    url.protocol === 'https:' &&
    !url.pathname.startsWith('/v1/') &&
    !/(^|\.)localhost\.?$|^127\.|^0\.|^\[::(?:1|ffff:7f[\da-f]{2}:[\da-f]+)?\]$/i.test(
      url.hostname,
    ) &&
    !url.searchParams.has('qa') &&
    !url.searchParams.has('demo')
  );
}
