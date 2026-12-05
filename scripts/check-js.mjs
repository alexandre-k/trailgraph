#!/usr/bin/env node
/**
 * Regression guard: syntax-check every web JS module before runtime.
 * Catches entity-corruption / truncated push artifacts early.
 */
import { readdir, readFile, stat } from "node:fs/promises";
import { join, relative } from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const webJs = join(root, "web", "js");

async function collectJs(dir, out = []) {
  for (const name of await readdir(dir)) {
    const p = join(dir, name);
    const s = await stat(p);
    if (s.isDirectory()) await collectJs(p, out);
    else if (name.endsWith(".js")) out.push(p);
  }
  return out;
}

const files = await collectJs(webJs);
let failed = 0;

for (const file of files) {
  const rel = relative(root, file);
  const text = await readFile(file, "utf8");
  // Flag common push/XML corruption of escapeHtml-style replacements
  if (/\.replace\(\/\\?"\/g,\s*"""\)/.test(text) || /\.replace\(\/"\/g,\s*"""\)/.test(text)) {
    console.error("FAIL", rel, "— corrupted quote escape (\"\"\")");
    failed++;
    continue;
  }
  if (text.includes('.replace(/&/g, "&")')) {
    console.error("FAIL", rel, "— corrupted & → &amp; escape");
    failed++;
    continue;
  }
  const r = spawnSync(process.execPath, ["--check", file], { encoding: "utf8" });
  if (r.status !== 0) {
    console.error("FAIL", rel);
    process.stderr.write(r.stderr || r.stdout || "");
    failed++;
  } else {
    console.log("ok  ", rel);
  }
}

if (failed) {
  console.error(`\n${failed} file(s) failed syntax/corruption checks`);
  process.exit(1);
}
console.log(`\nAll ${files.length} modules OK`);
