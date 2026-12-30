// @ts-check
import { copyFileSync, mkdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import starlight from '@astrojs/starlight';
import { defineConfig } from 'astro/config';
import { name, origin, repo, summary } from './src/site.mjs';

const path = (/** @type {string} */ relative) => fileURLToPath(new URL(relative, import.meta.url));

// The logo is edited in one place only. A fresh checkout has no public folder yet.
mkdirSync(path('./public'), { recursive: true });
copyFileSync(path('../assets/logo.svg'), path('./public/favicon.svg'));

/**
 * Sends /docs to /docs/, as GitHub Pages does. Astro shows an error page for it instead.
 * @param {{ middlewares: any }} server
 */
function addSlash({ middlewares }) {
  const handle = (/** @type {any} */ request, /** @type {any} */ response, /** @type {any} */ next) => {
    const [pathname, query] = request.url.split('?');
    const isPage = request.headers.accept?.includes('text/html') && /^\/[^@_].*[^/]$/.test(pathname);
    if (!isPage || /\.\w+$/.test(pathname)) return next();
    response.writeHead(302, { Location: `${pathname}/${query ? `?${query}` : ''}` }).end();
  };
  // Before everything else, or Astro answers first.
  return () => middlewares.stack.unshift({ route: '', handle });
}

// GitHub Pages serves a project under the name of its repository. The Web workflow sets this.
const base = process.env.SITE_BASE ?? '/';
// The card that chats and social sites show for a link. The pages outside the docs name it too.
const card = `${origin}${base.replace(/\/?$/, '/')}social.png`;

export default defineConfig({
  site: origin,
  base,
  trailingSlash: 'always',
  devToolbar: { enabled: false },
  integrations: [
    starlight({
      title: name,
      description: summary,
      favicon: '/favicon.svg',
      head: [
        { tag: 'meta', attrs: { property: 'og:image', content: card } },
        { tag: 'meta', attrs: { property: 'og:image:width', content: '1200' } },
        { tag: 'meta', attrs: { property: 'og:image:height', content: '630' } },
      ],
      disable404Route: true,
      editLink: { baseUrl: `${repo}/edit/main/web/` },
      customCss: [
        '@fontsource-variable/schibsted-grotesk',
        './src/styles/tokens.css',
        './src/styles/docs.css',
      ],
      components: {
        SiteTitle: './src/components/Brand.astro',
        SocialIcons: './src/components/NavLinks.astro',
        ThemeSelect: './src/components/ThemeToggle.astro',
      },
      sidebar: [
        { label: 'Start', items: [{ slug: 'docs' }, { slug: 'docs/install' }] },
        {
          label: 'Use',
          items: [
            { slug: 'docs/files' },
            { slug: 'docs/video' },
            { slug: 'docs/pictures' },
            { slug: 'docs/shortcuts' },
          ],
        },
        { label: 'How to', items: [{ slug: 'docs/trim-video' }, { slug: 'docs/jpeg-xl-avif' }] },
        {
          label: 'Look up',
          items: [{ slug: 'docs/formats' }, { slug: 'docs/limits' }, { slug: 'docs/questions' }, { slug: 'docs/privacy' }, { slug: 'docs/signing' }],
        },
        { label: 'Develop', items: [{ slug: 'docs/build' }] },
      ],
    }),
  ],
  vite: {
    // The pages read the logo and the registries of the app, which are outside this folder.
    server: { fs: { allow: ['..'] } },
    plugins: [{ name: 'add-slash', configureServer: addSlash }],
  },
});
