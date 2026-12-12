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
        "icons/sigap-rute.svg",
        "icons/sigap-rute-192.png",
        "icons/sigap-rute-512.png",
        "icons/sigap-rute-maskable.png",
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
        background_color: "#FBF4EB",
        theme_color: "#D9381E",
        icons: [
          {
            src: "/icons/sigap-rute-192.png",
            sizes: "192x192",
            type: "image/png",
            purpose: "any",
          },
          {
            src: "/icons/sigap-rute-512.png",
            sizes: "512x512",
            type: "image/png",
            purpose: "any",
          },
          {
            src: "/icons/sigap-rute-maskable.png",
            sizes: "512x512",
            type: "image/png",
            purpose: "maskable",
          },
          {
            src: "/icons/sigap-rute.svg",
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
  build: {
    rolldownOptions: {
      output: {
        // Use a new URL so older installations refetch modules cached with the wrong MIME type.
        assetFileNames: ({ names }) => names.some((name) => name.endsWith(".mjs"))
          ? "assets/modules/[name]-[hash][extname]"
          : "assets/[name]-[hash][extname]",
      },
    },
  },
  server: {
    proxy: BFF_PROXY,
  },
  preview: {
    proxy: BFF_PROXY,
  },
});
