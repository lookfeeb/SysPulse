import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import path from "node:path";

const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  plugins: [
    react(),
    {
      name: "check-tauri-dashboard-styles",
      apply: "build",
      // Tauri adds a nonce for inline style tags. WebView2 then ignores
      // 'unsafe-inline' and blocks Ant Design's runtime style sheets.
      transformIndexHtml: {
        order: "post",
        handler(html, ctx) {
          if (ctx.path === "/index.html" && /<style[\s>]/i.test(html)) {
            throw new Error("主窗口内联 <style> 会导致打包后 Ant Design 样式被拦截，请改用外部 CSS。");
          }
        },
      },
    },
  ],
  resolve: {
    alias: { "@": path.resolve(__dirname, "./src") },
  },
  clearScreen: false,
  server: {
    port: 6541,
    strictPort: true,
    host: host || false,
    hmr: host
      ? { protocol: "ws", host, port: 6542 }
      : undefined,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
  build: {
    target: "chrome105",
    minify: "esbuild",
    sourcemap: false,
    rollupOptions: {
      input: {
        main: path.resolve(__dirname, "index.html"),
        overlay: path.resolve(__dirname, "overlay/index.html"),
      },
    },
  },
});
