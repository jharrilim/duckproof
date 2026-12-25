// @ts-check
import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';

// GitHub Pages serves the site under the repository's name. The deploy workflow passes the
// origin and path that `actions/configure-pages` reports, so renaming the repository needs no
// change here; the defaults are for building locally.
const site = process.env.SITE_ORIGIN || 'https://jharrilim.github.io';
const base = process.env.SITE_BASE || '/duckproof';
const repo = 'https://github.com/jharrilim/duckproof';
// The image link previews show; its source is og/card.html.
const ogImage = new URL(`${base.replace(/\/$/, '')}/og.png`, site).href;
const ogImageAlt =
	"duckproof: find the Python that will crash. An editor shows a bug in NLTK, where min is given nothing to compare.";

export default defineConfig({
	site,
	base,
	integrations: [
		starlight({
			title: 'duckproof',
			description: "Find the Python that will crash, annotated or not.",
			logo: { src: './src/assets/logo.svg' },
			favicon: '/favicon.svg',
			social: [{ icon: 'github', label: 'GitHub', href: repo }],
			editLink: { baseUrl: `${repo}/edit/main/site/` },
			customCss: ['./src/styles/docs.css'],
			head: [
				{ tag: 'meta', attrs: { property: 'og:image', content: ogImage } },
				{ tag: 'meta', attrs: { property: 'og:image:width', content: '1200' } },
				{ tag: 'meta', attrs: { property: 'og:image:height', content: '630' } },
				{ tag: 'meta', attrs: { property: 'og:image:alt', content: ogImageAlt } },
				{ tag: 'meta', attrs: { name: 'twitter:image', content: ogImage } },
				{ tag: 'link', attrs: { rel: 'preconnect', href: 'https://fonts.googleapis.com' } },
				{ tag: 'link', attrs: { rel: 'preconnect', href: 'https://fonts.gstatic.com', crossorigin: true } },
				{
					tag: 'link',
					attrs: {
						rel: 'stylesheet',
						href: 'https://fonts.googleapis.com/css2?family=Geist:wght@400;500;600;700&family=Geist+Mono:wght@400;500;600&display=swap',
					},
				},
			],
			expressiveCode: {
				themes: ['github-dark-default', 'github-light'],
				styleOverrides: { borderRadius: '10px', codeFontFamily: 'var(--sl-font-mono)' },
			},
			sidebar: [
				{ label: 'Overview', slug: 'docs' },
				{ label: 'What it finds', slug: 'docs/what-it-finds' },
				{ label: 'Install', slug: 'docs/install' },
				{ label: 'Usage', slug: 'docs/usage' },
				{ label: 'Errors and lints', slug: 'docs/errors-and-warnings' },
				{ label: 'Signatures', slug: 'docs/signatures' },
				{
					label: 'How it works',
					items: [
						{ label: 'Control flow', slug: 'docs/checks/control-flow' },
						{ label: 'Calls and methods', slug: 'docs/checks/calls' },
						{ label: 'Type annotations', slug: 'docs/checks/annotations' },
						{ label: 'Collections', slug: 'docs/checks/collections' },
						{ label: 'Scopes and aliases', slug: 'docs/checks/scopes' },
						{ label: 'Names and imports', slug: 'docs/checks/names' },
						{ label: 'try and with', slug: 'docs/checks/try-and-with' },
						{ label: 'Python 2', slug: 'docs/checks/python-2' },
						{ label: 'What is not modelled', slug: 'docs/checks/not-modelled' },
					],
				},
				{
					label: 'Reference',
					items: [
						{ label: 'Command line', slug: 'docs/reference/cli' },
						{ label: 'Diagnostics', slug: 'docs/reference/diagnostics' },
						{ label: 'Settings', slug: 'docs/reference/settings' },
						{ label: 'Ignore comments', slug: 'docs/reference/ignores' },
						{ label: 'Signature format', slug: 'docs/reference/signatures' },
					],
				},
				{
					label: 'Coverage',
					items: [
						{ label: 'Overview', slug: 'docs/coverage' },
						{ label: 'Language features', slug: 'docs/coverage/language' },
						{ label: 'Inference and checks', slug: 'docs/coverage/checking' },
					],
				},
				{
					label: 'Contributing',
					items: [
						{ label: 'Architecture', slug: 'docs/contributing/architecture' },
						{ label: 'Layout', slug: 'docs/contributing/layout' },
						{ label: 'Testing', slug: 'docs/contributing/testing' },
						{ label: 'Yardsticks', slug: 'docs/contributing/yardsticks' },
						{ label: 'Known hazards', slug: 'docs/contributing/hazards' },
						{ label: 'Beside ruff and pyright', slug: 'docs/contributing/comparison' },
						{ label: 'Bugs in releases', slug: 'docs/contributing/released-bugs' },
						{ label: 'Performance', slug: 'docs/contributing/performance' },
						{ label: 'Releasing', slug: 'docs/contributing/releasing' },
						{ label: 'Lazy joins (tried)', slug: 'docs/contributing/lazy-joins' },
						{ label: 'What to work on next', slug: 'docs/contributing/next' },
						{
							label: 'History of rounds',
							items: [
								{ label: 'Unbound names, None, stubs', slug: 'docs/contributing/history/unbound-none-stubs' },
								{ label: 'Swapped arguments', slug: 'docs/contributing/history/swapped-and-unmodelled' },
								{ label: 'Mistakes passed over', slug: 'docs/contributing/history/passed-over' },
								{ label: 'The 68', slug: 'docs/contributing/history/the-68' },
								{ label: 'A query to its render', slug: 'docs/contributing/history/render' },
								{ label: "peewee's models", slug: 'docs/contributing/history/models' },
								{ label: 'Wrong arguments', slug: 'docs/contributing/history/wrong-arguments' },
							],
						},
					],
				},
			],
		}),
	],
});
