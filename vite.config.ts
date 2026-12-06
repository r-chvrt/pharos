import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
  },
  build: {
    rollupOptions: {
      // Two pages: the app (index.html) and the standalone Docker preview.
      input: {
        main: "index.html",
        docker: "docker.html",
      },
    },
  },
});
