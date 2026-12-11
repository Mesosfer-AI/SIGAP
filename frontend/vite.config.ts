import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { VitePWA } from "vite-plugin-pwa";

const BFF_PROXY = {
  "/bff": "http://127.0.0.1:8080",
  "/packs": "http://127.0.0.1:8080",
};

export default defineConfig({
  plugins: [
    react(),
    tailwindcss(),
    VitePWA({
      registerType: "autoUpdate",
      includeAssets: [
        "icons/sigap-icon.svg",
        "icons/pwa-192x192.png",
        "icons/pwa-512x512.png",
      ],
      devOptions: {
        enabled: true,
        suppressWarnings: true,
      },
      manifest: {
        id: "/",
        scope: "/",
        name: "SIGAP-Rute: Navigasi Evakuasi Bencana",
        short_name: "SIGAP-Rute",
        lang: "id",
        description:
          "Navigasi evakuasi dinamis offline-first berbasis data resmi MAGMA Indonesia (PVMBG).",
        start_url: "/",
        display: "standalone",
        background_color: "#F5F3EE",
        theme_color: "#141413",
        icons: [
          {
            src: "/icons/pwa-192x192.png",
            sizes: "192x192",
            type: "image/png",
            purpose: "any",
          },
          {
            src: "/icons/pwa-512x512.png",
            sizes: "512x512",
            type: "image/png",
            purpose: "any",
          },
          {
            src: "/icons/pwa-512x512.png",
            sizes: "512x512",
            type: "image/png",
            purpose: "maskable",
          },
          {
            src: "/icons/sigap-icon.svg",
            sizes: "any",
            type: "image/svg+xml",
            purpose: "any",
          },
        ],
      },
      workbox: {
        maximumFileSizeToCacheInBytes: 6 * 1024 * 1024,
        globPatterns: ["**/*.{js,mjs,css,html,svg,png,woff2,webmanifest}"],
        runtimeCaching: [
          {
            urlPattern: ({ url }) =>
              /^\/bff\/v1\/(hazards|regions|areas)/.test(url.pathname),
            handler: "NetworkFirst",
            options: {
              cacheName: "sigap-bff-api",
              networkTimeoutSeconds: 3,
              expiration: {
                maxEntries: 64,
                maxAgeSeconds: 86400,
              },
            },
          },
        ],
      },
    }),
  ],
  worker: {
    format: "es",
  },
  server: {
    proxy: BFF_PROXY,
  },
  preview: {
    proxy: BFF_PROXY,
  },
});
