// @ts-check
import { copyFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import starlight from '@astrojs/starlight';
import { defineConfig } from 'astro/config';
import { base, name, origin, repo, summary } from './src/site.mjs';

const path = (/** @type {string} */ relative) => fileURLToPath(new URL(relative, import.meta.url));

// The logo is edited in one place only.
copyFileSync(path('../assets/logo.svg'), path('./public/favicon.svg'));

export default defineConfig({
  site: origin,
  base,
  trailingSlash: 'always',
  integrations: [
    starlight({
      title: name,
      description: summary,
      logo: { src: '../assets/logo.svg', alt: '' },
      favicon: '/favicon.svg',
      social: [{ icon: 'github', label: 'GitHub', href: repo }],
      editLink: { baseUrl: `${repo}/edit/main/site/` },
      customCss: ['@fontsource-variable/instrument-sans', './src/styles/docs.css'],
      sidebar: [
        { label: 'Start', items: [{ slug: 'docs' }, { slug: 'docs/build' }] },
        {
          label: 'Use',
          items: [
            { slug: 'docs/files' },
            { slug: 'docs/video' },
            { slug: 'docs/pictures' },
            { slug: 'docs/shortcuts' },
          ],
        },
        {
          label: 'Look up',
          items: [{ slug: 'docs/formats' }, { slug: 'docs/limits' }, { slug: 'docs/questions' }],
        },
      ],
    }),
  ],
  // The pages read the logo and the registries of the app, which are outside this folder.
  vite: { server: { fs: { allow: ['..'] } } },
});
