#!/usr/bin/env node
/**
 * Build production web bundle into dist/ after validating all JS modules. External endpoints come
 * from TRAILGRAPH_BACKEND_URL / TRAILGRAPH_VLM_URL / TRAILGRAPH_VLM_MODEL (scripts/endpoint-env.mjs).
 */
import { cp, mkdir, readdir, rm, stat, writeFile } from "node:fs/promises";
import { spawnSync } from "node:child_process";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import {
  BUILD_ENDPOINTS_MODULE_PATH,
  describeBuildEndpoints,
  renderBuildEndpointsModule,
  resolveBuildEndpoints,
} from "./endpoint-env.mjs";

const rootDir = fileURLToPath(new URL("..", import.meta.url));
const webDir = join(rootDir, "web");
const distDir = join(rootDir, "dist");
const checkScript = join(rootDir, "scripts", "check-js.mjs");

let buildEndpoints;
try {
  buildEndpoints = resolveBuildEndpoints();
} catch (endpointError) {
  console.error(endpointError.message);
  process.exit(1);
}

const checkResult = spawnSync(process.execPath, [checkScript], {
  stdio: "inherit",
});
if (checkResult.status !== 0) {
  process.exit(checkResult.status || 1);
}

await rm(distDir, { recursive: true, force: true });
await mkdir(distDir, { recursive: true });

await cp(webDir, distDir, {
  recursive: true,
  filter: (sourcePath) => {
    const relPath = relative(webDir, sourcePath).replace(/\\/g, "/");
    return relPath !== "js/test" && !relPath.startsWith("js/test/");
  },
});

await writeFile(join(distDir, BUILD_ENDPOINTS_MODULE_PATH), renderBuildEndpointsModule(buildEndpoints), "utf8");
console.log(describeBuildEndpoints(buildEndpoints));

async function collectFiles(directory, output = []) {
  for (const entry of await readdir(directory)) {
    const fullPath = join(directory, entry);
    const info = await stat(fullPath);
    if (info.isDirectory()) {
      await collectFiles(fullPath, output);
    } else {
      output.push(relative(distDir, fullPath).replace(/\\/g, "/"));
    }
  }
  return output;
}

const bundleFiles = (await collectFiles(distDir)).sort();
const manifest = {
  built_at: new Date().toISOString(),
  file_count: bundleFiles.length,
  files: bundleFiles,
};
await writeFile(
  join(distDir, "build-manifest.json"),
  JSON.stringify(manifest, null, 2) + "\n",
  "utf8",
);
console.log(`Built dist/ (${bundleFiles.length} assets + build-manifest.json)`);
