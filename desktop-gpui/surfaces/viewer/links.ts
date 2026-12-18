// A document page has no access to the application's favicon transport.
// Keep a generic mark. Clicking a link asks GPUI to open its verified URL.
export function siteLink(href: string) {
  try {
    const url = new URL(href);
    if ((url.protocol === 'https:' || url.protocol === 'http:') && !url.username && !url.password) {
      return { href: url.href, mark: 'web' };
    }
  } catch {
    // A missing URL remains ordinary text.
  }
  return null;
}
