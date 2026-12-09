import { defineConfig } from 'vitest/config';
import { svelte } from '@sveltejs/vite-plugin-svelte';

export default defineConfig({
  plugins: [svelte()],
  resolve: {
    conditions: ['browser']
  },
  test: {
    environment: 'jsdom',
    include: ['src/**/*.test.ts'],
    // The setup mocks the package `mermaid` for each test: it cannot render in jsdom.
    setupFiles: ['src/testSetup.ts']
  }
});