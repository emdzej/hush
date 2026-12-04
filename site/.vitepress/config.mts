import { defineConfig } from 'vitepress'

const tagline = 'Copy here. Paste there. Tell no one.'

export default defineConfig({
  title: 'Hush',
  titleTemplate: ':title · Hush',
  description: tagline,
  lang: 'en',
  cleanUrls: true,
  head: [
    ['link', { rel: 'icon', type: 'image/svg+xml', href: '/favicon.svg' }],
    ['meta', { property: 'og:type', content: 'website' }],
    ['meta', { property: 'og:site_name', content: 'Hush' }],
    ['meta', { property: 'og:title', content: 'Hush' }],
    ['meta', { property: 'og:description', content: tagline }],
    ['meta', { property: 'og:url', content: 'https://hush.emdzej.pl' }],
  ],
  themeConfig: {
    nav: [
      { text: 'How it works', link: '/guide/' },
      { text: 'Security', link: '/guide/security' },
    ],
    sidebar: {
      '/guide/': [
        { text: 'How it works', link: '/guide/' },
        { text: 'Identity and devices', link: '/guide/identity' },
        { text: 'Clipboard', link: '/guide/clipboard' },
        { text: 'Passwords', link: '/guide/passwords' },
        { text: 'Security', link: '/guide/security' },
      ],
    },
    socialLinks: [{ icon: 'github', link: 'https://github.com/emdzej/hush' }],
    outline: [2, 3],
  },
})
