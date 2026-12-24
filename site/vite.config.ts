import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { defineConfig, loadEnv, type Plugin } from 'vite';
import { DOCS, docsChrome } from './docs-chrome.ts';
import { staticContent } from './static-content.ts';

const manualPages = (): { href: string; label: string; sub: string }[] => JSON.parse(readFileSync('src/content/manual.json', 'utf8'));

const TODAY = new Date().toISOString().slice(0, 10);

const escapeAttr = (s: string) =>
  s.replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;');

function copyMeta(): Plugin {
  return {
    name: 'kelvin-copy-meta',
    transformIndexHtml(html, ctx) {
      const { meta } = JSON.parse(readFileSync('src/content/copy.json', 'utf8'));
      const display = Object.keys(ctx.bundle ?? {}).find((f) => /schibsted-grotesk-latin-wght-normal.*\.woff2$/.test(f));
      return {
        html: html
          .replaceAll('{{title}}', escapeAttr(meta.title))
          .replaceAll('{{description}}', escapeAttr(meta.description))
          .replaceAll('{{og_description}}', escapeAttr(meta.og_description))
          .replaceAll('{{date}}', TODAY),
        tags: [
          ...(display ? [{ tag: 'link', attrs: { rel: 'preload', as: 'font', type: 'font/woff2', href: `/${display}`, crossorigin: '' }, injectTo: 'head' as const }] : []),
        ],
      };
    },
  };
}

function lastChanged(paths: string[]): string {
  const git = (args: string[]) => {
    try {
      return execFileSync('git', args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim();
    } catch {
      return '';
    }
  };
  if (git(['status', '--porcelain', '--', ...paths])) return TODAY;
  return git(['log', '-1', '--format=%cs', '--', ...paths]) || TODAY;
}

function crawlFiles(): Plugin {
  let env: Record<string, string> = {};
  return {
    name: 'kelvin-crawl-files',
    apply: 'build',
    configResolved(config) {
      env = loadEnv(config.mode, config.root, 'VITE_');
    },
    generateBundle() {
      for (const fileName of ['robots.txt', 'sitemap.xml', 'llms.txt', 'llms-full.txt']) {
        const source = readFileSync(`seo/${fileName}`, 'utf8')
          .replaceAll('{{MANUAL_LINKS}}', manualPages().map((d) => `- [${d.label}]({{SITE_URL}}${d.href}): ${d.sub}`).join('\n'))
          .replaceAll('{{MANUAL_URLS}}', manualPages().map((d) => `  <url>\n    <loc>{{SITE_URL}}${d.href}</loc>\n    <lastmod>{{LASTMOD ${d.href.slice(1)} src/styles/docs.css docs-chrome.ts}}</lastmod>\n  </url>`).join('\n'))
          .replace(/\{\{LASTMOD ([^}]+)\}\}/g, (_, paths: string) => lastChanged(paths.split(' ')))
          .replaceAll('{{SITE_URL}}', env.VITE_SITE_URL)
          .replaceAll('{{VERSION}}', env.VITE_KELVIN_VERSION)
          .replaceAll('{{DATE}}', TODAY);
        this.emitFile({ type: 'asset', fileName, source });
      }
    },
  };
}

const pages = Object.fromEntries(
  [['main', 'index.html'], ...DOCS.map((d) => [d.href.slice(1, -1), `${d.href.slice(1)}index.html`])]
    .filter(([, file]) => existsSync(file))
    .map(([name, file]) => [name, resolve(import.meta.dirname, file)]),
);

export default defineConfig({
  plugins: [copyMeta(), docsChrome(), staticContent(), crawlFiles()],
  build: { target: 'es2022', rollupOptions: { input: pages } },
});
