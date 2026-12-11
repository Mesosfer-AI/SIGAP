/// <reference types="vite/client" />

interface ImportMetaEnv {
  readonly VITE_POSKO_PUBLIC_KEY?: string;
  readonly VITE_POSKO_URL?: string;
}

declare module "*.mjs?url" {
  const src: string;
  export default src;
}
