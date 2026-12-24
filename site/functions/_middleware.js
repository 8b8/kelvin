export async function onRequest({ request, next }) {
  const url = new URL(request.url);
  const alias = url.hostname === "www.trykelvin.app" || url.hostname === "trykelvin.pages.dev";
  const docs = url.pathname === "/docs" || url.pathname === "/docs/";
  if (!alias && !docs) return next();
  if (alias) url.hostname = "trykelvin.app";
  if (docs) url.pathname = "/manual/";
  return Response.redirect(url.toString(), 301);
}
