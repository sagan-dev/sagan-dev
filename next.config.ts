import type { NextConfig } from "next";

const ContentSecurityPolicy = `
  default-src 'self';
  script-src 'self' 'unsafe-inline' 'unsafe-eval'
    https://www.googletagmanager.com
    https://www.google-analytics.com
    https://cal.sagan.dev
    https://t.contentsquare.net
    https://challenges.cloudflare.com
    https://static.cloudflareinsights.com;
  script-src-elem 'self' 'unsafe-inline' 'unsafe-eval'
    https://www.googletagmanager.com
    https://www.google-analytics.com
    https://cal.sagan.dev
    https://t.contentsquare.net
    https://challenges.cloudflare.com
    https://static.cloudflareinsights.com;
  style-src 'self' 'unsafe-inline';
  img-src 'self' data: https://www.google-analytics.com https://www.googletagmanager.com https://ui-avatars.com https://media.licdn.com;
  connect-src 'self'
    https://www.google-analytics.com
    https://region1.google-analytics.com
    https://analytics.google.com
    https://cal.sagan.dev
    https://*.contentsquare.net
    https://challenges.cloudflare.com
    https://api.sagan.eu
    https://api.sagan.dev
    https://cloudflareinsights.com;
  frame-src https://challenges.cloudflare.com https://cal.sagan.dev;
  worker-src 'self' blob:;
  font-src 'self' data:;
  object-src 'none';
  base-uri 'self';
`.replace(/\n/g, " ").trim();

const securityHeaders = [
  { key: "X-Frame-Options", value: "SAMEORIGIN" },
  { key: "X-Content-Type-Options", value: "nosniff" },
  { key: "Referrer-Policy", value: "strict-origin-when-cross-origin" },
  { key: "Permissions-Policy", value: "camera=(), microphone=(), geolocation=()" },
  { key: "Content-Security-Policy", value: ContentSecurityPolicy },
];

const nextConfig: NextConfig = {
  images: {
    remotePatterns: [
      {
        protocol: "https",
        hostname: "ui-avatars.com",
      },
      {
        protocol: "https",
        hostname: "media.licdn.com",
      },
    ],
  },
  // Standup app pages: static HTML in public/apps/standup, served on clean URLs.
  // The home page is EN ("") and PL ("/pl") only; support and privacy are translated into the
  // full STANDUP_LANGS set (keep it in sync with src/app/sitemap.ts and the generated page set).
  async rewrites() {
    const STANDUP_LANGS = [
      "pl", "ar", "ca", "cs", "da", "de", "el", "es", "es-mx", "fi", "fr", "fr-ca", "he", "hi", "hr",
      "hu", "id", "it", "ja", "ko", "ms", "nb", "nl", "pt-br", "pt-pt", "ro", "ru", "sk", "sv", "th",
      "tr", "uk", "vi", "zh-hans", "zh-hant",
    ];
    const prefixes = ["", ...STANDUP_LANGS.map((l) => `/${l}`)];
    const pages = [
      "", "/pl",
      ...prefixes.flatMap((prefix) => ["/privacy", "/support"].map((sub) => `${prefix}${sub}`)),
    ];
    // ePodpis: Polish-only static pages in public/apps/epodpis.
    const epodpisPages = ["", "/privacy", "/terms", "/support"];
    // 418 Teapot: English-only static pages in public/apps/teapot. Also served at the root of
    // teapot.sagan.dev; the pages use absolute /apps/teapot/... links, which work on both hosts.
    const teapotPages = ["", "/privacy", "/support"];
    return {
      // Host-based rules must run before the app routes, otherwise "/" would render the home page.
      beforeFiles: teapotPages.map((page) => ({
        source: page || "/",
        has: [{ type: "host" as const, value: "teapot.sagan.dev" }],
        destination: `/apps/teapot${page}/index.html`,
      })),
      afterFiles: [
        ...pages.map((page) => ({
          source: `/apps/standup${page}`,
          destination: `/apps/standup${page}/index.html`,
        })),
        ...epodpisPages.map((page) => ({
          source: `/apps/epodpis${page}`,
          destination: `/apps/epodpis${page}/index.html`,
        })),
        ...teapotPages.map((page) => ({
          source: `/apps/teapot${page}`,
          destination: `/apps/teapot${page}/index.html`,
        })),
      ],
      fallback: [],
    };
  },
  async headers() {
    return [
      {
        source: "/(.*)",
        headers: securityHeaders,
      },
    ];
  },
};

export default nextConfig;
