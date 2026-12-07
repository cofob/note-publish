// Bundles the frontend into dist/assets (served at /assets by both backends).
import { rmSync, mkdirSync, copyFileSync } from "node:fs";

const out = "dist/assets";
rmSync("dist", { recursive: true, force: true });
mkdirSync(out, { recursive: true });

const result = await Bun.build({
  entrypoints: ["src/app.ts", "src/app.css"],
  outdir: out,
  splitting: true,
  minify: true,
  target: "browser",
  format: "esm",
  publicPath: "/assets/",
  naming: { entry: "[name].[ext]", chunk: "[name]-chunk-[hash].[ext]", asset: "[name]-[hash].[ext]" },
});
if (!result.success) {
  for (const log of result.logs) console.error(log);
  process.exit(1);
}
copyFileSync("src/favicon.svg", `${out}/favicon.svg`);
console.log(result.outputs.map((o) => o.path.replace(process.cwd() + "/", "")).join("\n"));
