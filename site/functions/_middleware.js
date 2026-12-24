export async function onRequest({ request, next }) {
  const url = new URL(request.url);
  if (url.hostname === "www.trykelvin.app") {
    url.hostname = "trykelvin.app";
    return Response.redirect(url.toString(), 301);
  }
  return next();
}
