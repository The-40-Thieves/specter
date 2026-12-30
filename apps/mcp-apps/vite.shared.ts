import { defineConfig } from "vite";
import { viteSingleFile } from "vite-plugin-singlefile";

export function makeSingleFileConfig(input: string) {
  return defineConfig({
    plugins: [viteSingleFile()],
    build: {
      outDir: "dist",
      emptyOutDir: false,
      rollupOptions: { input },
    },
  });
}
