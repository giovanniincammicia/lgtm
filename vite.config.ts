import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  build: {
    // Never inline assets as data: URLs; the CSP serves everything from 'self'.
    assetsInlineLimit: 0,
    target: "safari16",
  },
});
