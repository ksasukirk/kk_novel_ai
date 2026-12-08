// 代码路径: kk_novel_ai/vite.config.js
import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";

export default defineConfig({
  plugins: [vue()],
  clearScreen: false,
  build: {
    outDir: "frontend-dist",
    rollupOptions: {
      output: {
        // 把稳定的运行时依赖拆出去，降低业务代码改动时的缓存失效范围。
        manualChunks: {
          vendor: ["vue", "vue-i18n", "d3-force"],
        },
      },
    },
  },
  server: {
    port: 5173,
    strictPort: true,
  },
});
