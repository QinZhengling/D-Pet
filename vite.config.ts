import { resolve } from "node:path";
import { defineConfig } from "vite";

// 前端源码放在 src/ 下（含 index.html / panel.html），产物输出到项目根的 dist/
export default defineConfig({
  root: "src",
  base: "./",
  clearScreen: false,
  server: {
    port: 5183,
    strictPort: true,
  },
  build: {
    outDir: "../dist",
    emptyOutDir: true,
    target: "esnext",
    sourcemap: true,
    rollupOptions: {
      input: {
        // 两个窗口 = 两个入口页
        pet: resolve(__dirname, "src/index.html"),
        panel: resolve(__dirname, "src/panel.html"),
      },
    },
  },
});
