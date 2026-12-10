import { defineConfig, type DefaultTheme } from 'vitepress'

const site = 'https://hush.emdzej.pl'
const tagline = 'Copy here. Paste there. Tell no one.'
const taglinePl = 'Kopiuj tu. Wklej tam. Ani słowa.'

const sidebar = (p: string, t: Record<string, string>): DefaultTheme.SidebarItem[] => [
  { text: t.how, link: `${p}/guide/` },
  { text: t.start, link: `${p}/guide/getting-started` },
  { text: t.tour, link: `${p}/guide/tour` },
  { text: t.apps, link: `${p}/guide/apps` },
  { text: t.shots, link: `${p}/guide/screenshots` },
  { text: t.identity, link: `${p}/guide/identity` },
  { text: t.clipboard, link: `${p}/guide/clipboard` },
  { text: t.passwords, link: `${p}/guide/passwords` },
  { text: t.security, link: `${p}/guide/security` },
]

export default defineConfig({
  title: 'Hush',
  titleTemplate: ':title · Hush',
  description: tagline,
  lang: 'en',
  cleanUrls: true,
  appearance: 'dark',
  head: [
    ['link', { rel: 'icon', type: 'image/svg+xml', href: '/favicon.svg' }],
    ['link', { rel: 'icon', type: 'image/png', sizes: '32x32', href: '/favicon-32.png' }],
    ['link', { rel: 'apple-touch-icon', href: '/apple-touch-icon.png' }],
    ['meta', { name: 'theme-color', content: '#070b1f' }],
    ['meta', { property: 'og:type', content: 'website' }],
    ['meta', { property: 'og:site_name', content: 'Hush' }],
    ['meta', { property: 'og:title', content: 'Hush' }],
    ['meta', { property: 'og:description', content: tagline }],
    ['meta', { property: 'og:image', content: `${site}/og.png` }],
    ['meta', { property: 'og:url', content: site }],
    ['meta', { name: 'twitter:card', content: 'summary_large_image' }],
  ],
  themeConfig: {
    logo: { light: '/logo.svg', dark: '/logo-dark.svg', alt: 'Hush' },
    socialLinks: [{ icon: 'github', link: 'https://github.com/emdzej/hush' }],
    footer: { message: 'Free software under the GNU GPL v3 or later. <a href="/privacy">Privacy</a>' },
    outline: [2, 3],
  },
  locales: {
    root: {
      label: 'English',
      lang: 'en',
      themeConfig: {
        nav: [
          { text: 'How it works', link: '/guide/', activeMatch: '^/guide/' },
          { text: 'Security', link: '/guide/security' },
        ],
        sidebar: {
          '/guide/': sidebar('', {
            how: 'How it works', start: 'Getting started', tour: 'A tour of Hush', apps: 'Apps', shots: 'Screenshots', identity: 'Identity and devices', clipboard: 'Clipboard',
            passwords: 'Passwords', security: 'Security',
          }),
        },
      },
    },
    pl: {
      label: 'Polski',
      lang: 'pl',
      link: '/pl/',
      description: taglinePl,
      themeConfig: {
        nav: [
          { text: 'Jak to działa', link: '/pl/guide/', activeMatch: '^/pl/guide/' },
          { text: 'Bezpieczeństwo', link: '/pl/guide/security' },
        ],
        footer: { message: 'Wolne oprogramowanie na licencji GNU GPL w wersji 3 lub nowszej. <a href="/pl/privacy">Prywatność</a>' },
        sidebar: {
          '/pl/guide/': sidebar('/pl', {
            how: 'Jak to działa', start: 'Pierwsze kroki', tour: 'Wycieczka po Hush', apps: 'Aplikacje', shots: 'Zrzuty ekranu', identity: 'Tożsamość i urządzenia', clipboard: 'Schowek',
            passwords: 'Hasła', security: 'Bezpieczeństwo',
          }),
        },
        outlineTitle: 'Na tej stronie',
        returnToTopLabel: 'Do góry',
        sidebarMenuLabel: 'Menu',
        darkModeSwitchLabel: 'Motyw',
        langMenuLabel: 'Język',
        docFooter: { prev: 'Poprzednia', next: 'Następna' },
      },
    },
  },
})
