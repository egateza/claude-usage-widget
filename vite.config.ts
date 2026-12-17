import { resolve } from "node:path";
import { defineConfig } from "vite";

const root = resolve(import.meta.dirname, "ui");

// Each widget window is its own page under ui/<name>/index.html.
export default defineConfig({
  root,
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  build: {
    outDir: resolve(import.meta.dirname, "dist"),
    emptyOutDir: true,
    target: "es2022",
    rollupOptions: {
      input: {
        panel: resolve(root, "panel/index.html"),
        pet: resolve(root, "pet/index.html"),
      },
    },
  },
});
