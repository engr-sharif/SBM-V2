import { defineConfig } from "vite";

// Two builds from one source (build.mjs runs both):
//   hosted   — ES modules, the pack fetched over HTTP
//   portable — one classic script, nothing fetched: a folder that opens from disk
export default defineConfig(({ mode }) => {
  const portable = mode === "portable";
  return {
    base: "./",
    define: { __PORTABLE__: JSON.stringify(portable) },
    build: {
      outDir: portable ? "dist/portable" : "dist/hosted",
      emptyOutDir: true,
      target: "es2022",
      modulePreload: false,
      assetsInlineLimit: 0,
      rollupOptions: portable
        ? { output: { format: "iife" as const, inlineDynamicImports: true, entryFileNames: "app.js", assetFileNames: "[name][extname]" } }
        : {},
    },
  };
});
