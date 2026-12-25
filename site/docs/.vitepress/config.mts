import { defineConfig } from "vitepress";

export default defineConfig({
  title: "Dooit",
  description: "Documentation for Dooit",
  base: "/dooit/",
  lastUpdated: true,
  themeConfig: {
    repo: "dooit-org/dooit",
    docsDir: "site/docs",
    editLink: {
      pattern: "https://github.com/dooit-org/dooit/edit/main/site/docs/:path",
      text: "Edit this page on GitHub",
    },
    nav: [
      { text: "Home", link: "/" },
      { text: "Get Started", link: "/getting_started/installation" },
    ],
    sidebar: [
      {
        text: "Getting Started",
        items: [
          { text: "Introduction", link: "/getting_started/introduction" },
          { text: "Installation", link: "/getting_started/installation" },
          { text: "Basics", link: "/getting_started/basics" },
        ],
      },
      {
        text: "Configuration",
        collapsible: true,
        collapsed: false,
        items: [
          { text: "config.toml", link: "/configuration/toml" },
          { text: "config.lua", link: "/configuration/lua" },
        ],
      },
      {
        text: "Extra",
        collapsible: true,
        collapsed: false,
        items: [
          { text: "Migrating to v4", link: "/extra/migrating_to_v4" },
          { text: "Dooit Extras", link: "/extra/dooit_extras" },
          { text: "Moving from v2", link: "/extra/moving_from_v2" },
        ],
      },
    ],
    socialLinks: [
      { icon: "github", link: "https://github.com/dooit-org/dooit" },
      { icon: "discord", link: "https://discord.com/invite/WA2ER9MBWa" },
      { icon: "twitter", link: "https://twitter.com/kraanzu" },
    ],
    search: {
      provider: "local",
    },
  },
  head: [
    [
      'link',
      { rel: 'preconnect', href: 'https://fonts.googleapis.com' }
    ],
    [
      'link',
      { rel: 'preconnect', href: 'https://fonts.gstatic.com', crossorigin: '' }
    ],
    [
      'link',
      { href: 'https://fonts.googleapis.com/css2?family=IBM+Plex+Mono&display=swap', rel: 'stylesheet' }
    ],
  ],
});
