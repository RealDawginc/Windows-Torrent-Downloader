import { defineConfig } from "vite";

export default defineConfig({
  clearScreen: false, // keeps Rust errors on screen
  server: {
    port: 1430, // Tauri expects this one; WGL uses 1420
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**"] },
  },
});
