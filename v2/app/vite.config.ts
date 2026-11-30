import { defineConfig } from "vite";
import { readFileSync } from "node:fs";

// The gate's hash has ONE home while the current app exists: js/gate.js, which
// tools/set_password.py rewrites. It is read from there at build time.
const hash = /var\s+HASH\s*=\s*"([0-9a-f]{64})"/.exec(readFileSync(new URL("../../js/gate.js", import.meta.url), "utf8"))?.[1];
if (!hash) throw new Error("no HASH in js/gate.js");

// Two builds from one source (build.mjs runs both):
//   hosted   — ES modules, the pack fetched over HTTP
//   portable — one classic script, nothing fetched: a folder that opens from disk
export default defineConfig(({ mode }) => {
  const portable = mode === "portable";
  return {
    base: "./",
    define: { __PORTABLE__: JSON.stringify(portable), __GATE_HASH__: JSON.stringify(hash) },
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
