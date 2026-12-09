import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

export default defineConfig({
  plugins: [svelte()],
  base: '/',
  build: {
    outDir: 'dist'
  },
  server: {
    // 127.0.0.1 only: the daemon listens on 127.0.0.1 too, and the page opens at
    // http://127.0.0.1:5175.
    host: '127.0.0.1',
    port: 5175,
    strictPort: true,
    proxy: {
      // In development, the page reads the API of the daemon through the proxy.
      '/api': 'http://127.0.0.1:7412'
    }
  }
});
