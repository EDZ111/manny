import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { fileURLToPath } from "node:url";

// The stylesheet and mascot live in the repo's assets/, shared with `manny ui --export`.
const repo = fileURLToPath(new URL("../../..", import.meta.url));

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: { port: 5173, strictPort: true, fs: { allow: [repo] } },
  build: { outDir: "dist", emptyOutDir: true },
});
