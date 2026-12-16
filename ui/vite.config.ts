import { svelte } from '@sveltejs/vite-plugin-svelte'
import { defineConfig } from 'vite'

// Tauri loads the dev server on a fixed port and the built files from ui/dist. Tauri's devUrl
// uses 127.0.0.1, not localhost: another project's dev server on [::1]:5173 would otherwise
// answer instead (localhost resolves to IPv6 first), while ours listens on IPv4.
export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
    host: '127.0.0.1',
  },
  envPrefix: ['VITE_', 'TAURI_ENV_'],
  build: {
    // macOS 13+ ships Safari 16's WebKit (WKWebView).
    target: 'safari16',
    sourcemap: false,
  },
})
