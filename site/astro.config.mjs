import { defineConfig } from 'astro/config';
import { unified } from '@astrojs/markdown-remark';
import { base, origin } from './lib/paths.mjs';
import remarkLinks from './lib/remark-links.mjs';

export default defineConfig({
  site: origin,
  base,
  output: 'static',
  outDir: '../_site',
  trailingSlash: 'always',
  // Astro's default drops the space where a line of text ends before a link or <strong>.
  compressHTML: true,
  markdown: { processor: unified({ remarkPlugins: [remarkLinks] }) },
});
