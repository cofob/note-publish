import { sveltekit } from "@sveltejs/kit/vite";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [sveltekit()],
  server: { proxy: { "^/(api|auth|login|logout|s/[^/]+/-/)": "http://127.0.0.1:8099" } },
});
