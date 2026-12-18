import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

// The page must run every script and stylesheet from web/ (web/vendor/README.md): F-Droid does not
// accept an app that loads code from a CDN at run time, and the map screen should open offline.
const webDir = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const indexHtml = readFileSync(join(webDir, "index.html"), "utf8");

function listReferencedAssets(html) {
  const scriptSources = [...html.matchAll(/<script\b[^>]*\bsrc="([^"]+)"/g)].map((match) => match[1]);
  const stylesheetLinks = [...html.matchAll(/<link\b[^>]*\brel="stylesheet"[^>]*>/g)].map(
    (match) => /\bhref="([^"]+)"/.exec(match[0])[1],
  );
  return [...scriptSources, ...stylesheetLinks];
}

describe("index.html bundled assets", () => {
  it("loads no script or stylesheet from another host", () => {
    const remoteAssets = listReferencedAssets(indexHtml).filter((assetPath) => /^(https?:)?\/\//i.test(assetPath));
    assert.deepEqual(remoteAssets, []);
  });

  it("references only files that exist under web/", () => {
    const missingAssets = listReferencedAssets(indexHtml).filter((assetPath) => !existsSync(join(webDir, assetPath)));
    assert.deepEqual(missingAssets, []);
  });

  it("has no inline Tailwind Play CDN configuration left", () => {
    assert.doesNotMatch(indexHtml, /tailwind\.config\s*=/);
  });

  it("loads Leaflet before leaflet-rotate and both before the app module", () => {
    const leafletIndex = indexHtml.indexOf('src="vendor/leaflet/leaflet.js"');
    const rotateIndex = indexHtml.indexOf('src="vendor/leaflet-rotate/leaflet-rotate-src.js"');
    const mainIndex = indexHtml.indexOf('src="js/main.js"');
    assert.ok(leafletIndex > 0 && leafletIndex < rotateIndex && rotateIndex < mainIndex);
  });

  it("keeps every font file named in fonts.css", () => {
    const fontsDir = join(webDir, "vendor", "fonts");
    const fontsCss = readFileSync(join(fontsDir, "fonts.css"), "utf8");
    const fontFiles = [...fontsCss.matchAll(/url\("?\.\/([^")]+)"?\)/g)].map((match) => match[1]);
    assert.ok(fontFiles.length > 0);
    assert.deepEqual(fontFiles.filter((fontFile) => !existsSync(join(fontsDir, fontFile))), []);
  });
});
