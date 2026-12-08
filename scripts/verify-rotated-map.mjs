#!/usr/bin/env node
/**
 * Rotated-map verification in a real browser (Firefox, WebDriver BiDi; no npm dependencies).
 *
 * Opens a saved, transposed map from History with its photo visible, turns the map to each
 * bearing and checks two things:
 *
 * 1. Alignment: every POI and a spread of path junctions carries both its photo pixel
 *    (`px_x`, `px_y`) and its lat/lon. For each one it measures on screen
 *    - where that pixel of the photo is drawn (a probe element that copies the photo's
 *      exact CSS transform, inside the same rotating pane),
 *    - where the app's own SVG POI marker is drawn, or a probe vector marker for a junction,
 *    - where a DOM marker in leaflet-rotate's non-rotating pane is drawn,
 *    and fails when any two differ by more than `--tolerance` pixels.
 * 2. Tile seams: with overlays hidden and the map background painted magenta, it counts
 *    magenta pixels in the screenshot. Every one is background showing between tiles.
 *
 * Screenshots (photo + paths + POIs, and tiles only) are written for every bearing.
 *
 * Usage (server running, map saved with an image):
 *   node scripts/verify-rotated-map.mjs --url http://127.0.0.1:3033/ --map-id <map_id>
 * Options:
 *   --bidi ws://127.0.0.1:9223/session  attach to a Firefox started with --remote-debugging-port
 *   --firefox <path>                    Firefox to start when --bidi is not given (default: firefox)
 *   --bearings 0,45,135,225,315         --tolerance 1.5   --dpr 2   --out ./rotated-map-report
 */

import { spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const DEFAULT_OPTIONS = {
  url: "http://127.0.0.1:3033/",
  mapId: "",
  bidi: "",
  firefox: "firefox",
  bearings: "0,45,135,225,315",
  tolerance: "1.5",
  dpr: "2",
  out: "rotated-map-report",
  width: "390",
  height: "844",
};
const FIREFOX_DEBUG_PORT = 9223;

function parseOptions(argv) {
  const options = { ...DEFAULT_OPTIONS };
  for (let argumentIndex = 0; argumentIndex < argv.length; argumentIndex += 1) {
    const flag = argv[argumentIndex];
    if (!flag.startsWith("--")) continue;
    const key = flag.slice(2).replace(/-([a-z])/g, (_, letter) => letter.toUpperCase());
    if (!(key in options)) throw new Error("Unknown option " + flag);
    options[key] = argv[argumentIndex + 1];
    argumentIndex += 1;
  }
  return options;
}

const delay = (milliseconds) => new Promise((done) => setTimeout(done, milliseconds));

class BidiSession {
  constructor(socket) {
    this.socket = socket;
    this.nextCommandId = 1;
    this.pending = new Map();
    socket.addEventListener("message", (event) => {
      const message = JSON.parse(event.data);
      if (message.id == null || !this.pending.has(message.id)) return;
      const { resolveCommand, rejectCommand } = this.pending.get(message.id);
      this.pending.delete(message.id);
      if (message.type === "error") rejectCommand(new Error(message.error + ": " + message.message));
      else resolveCommand(message.result);
    });
  }

  static async connect(url, attempts = 60) {
    let lastError = null;
    for (let attempt = 0; attempt < attempts; attempt += 1) {
      try {
        const socket = new WebSocket(url);
        await new Promise((opened, failed) => {
          socket.addEventListener("open", opened, { once: true });
          socket.addEventListener("error", () => failed(new Error("cannot reach " + url)), { once: true });
        });
        return new BidiSession(socket);
      } catch (error) {
        lastError = error;
        await delay(500);
      }
    }
    throw lastError;
  }

  send(method, params = {}) {
    const id = this.nextCommandId++;
    this.socket.send(JSON.stringify({ id, method, params }));
    return new Promise((resolveCommand, rejectCommand) => this.pending.set(id, { resolveCommand, rejectCommand }));
  }

  /** Run an async page function and return its JSON result. */
  async callInPage(context, pageFunction, argument) {
    const expression =
      "(" + pageFunction.toString() + ")(" + JSON.stringify(argument) + ").then((value) => JSON.stringify(value))";
    const response = await this.send("script.evaluate", {
      expression,
      target: { context },
      awaitPromise: true,
      resultOwnership: "none",
    });
    if (response.type === "exception") {
      throw new Error("page error: " + JSON.stringify(response.exceptionDetails.text || response.exceptionDetails));
    }
    return JSON.parse(response.result.value);
  }
}

/* ---------- page functions: serialized with toString() and run inside the app ---------- */

async function openSavedMapInPage({ mapId }) {
  const wait = (milliseconds) => new Promise((done) => setTimeout(done, milliseconds));
  const { appState } = await import("/js/state.js");
  document.getElementById("btn-history").click();
  let openButton = null;
  for (let attempt = 0; attempt < 100 && !openButton; attempt += 1) {
    openButton = document.querySelector(
      '[data-history-action="open"][data-map-id="' + CSS.escape(mapId) + '"]',
    );
    if (!openButton) await wait(100);
  }
  if (!openButton) throw new Error("map " + mapId + " is not listed in History");
  openButton.click();
  for (let attempt = 0; attempt < 150; attempt += 1) {
    const image = appState.photoOverlay && appState.photoOverlay.getElement();
    if (image && image.complete && image.naturalWidth > 0 && appState.routeLayer) break;
    await wait(100);
  }
  const image = appState.photoOverlay && appState.photoOverlay.getElement();
  if (!image || !image.complete || !image.naturalWidth) throw new Error("photo overlay did not load");
  return { photoClass: image.className, imageWidth: image.naturalWidth, imageHeight: image.naturalHeight };
}

async function waitForAppInPage() {
  const wait = (milliseconds) => new Promise((done) => setTimeout(done, milliseconds));
  for (let attempt = 0; attempt < 200; attempt += 1) {
    if (window.L && document.querySelector("#main-map.leaflet-container") && document.getElementById("btn-history")) {
      await wait(500);
      return { ready: true };
    }
    await wait(100);
  }
  throw new Error("the app did not start (Leaflet or #main-map missing)");
}

async function measureAlignmentInPage({ mapId, bearing }) {
  const wait = (milliseconds) => new Promise((done) => setTimeout(done, milliseconds));
  const { map } = await import("/js/map-view.js");
  const { appState } = await import("/js/state.js");

  const runCypher = async (query) => {
    const response = await fetch("/api/maps/" + encodeURIComponent(mapId) + "/cypher", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ query }),
    });
    return (await response.json()).rows || [];
  };
  const pois = await runCypher(
    "MATCH (p:POI {map_id: $map_id}) RETURN p.name AS name, p.lat AS lat, p.lon AS lon, p.px_x AS pixelX, p.px_y AS pixelY",
  );
  const allJunctions = await runCypher(
    "MATCH (j:Junction {map_id: $map_id}) RETURN j.id AS name, j.lat AS lat, j.lon AS lon, j.px_x AS pixelX, j.px_y AS pixelY",
  );
  const junctionStep = Math.max(1, Math.floor(allJunctions.length / 40));
  const junctions = allJunctions.filter((_, junctionIndex) => junctionIndex % junctionStep === 0);
  const points = [
    ...pois.map((point) => ({ ...point, kind: "poi" })),
    ...junctions.map((point) => ({ ...point, kind: "junction" })),
  ].filter((point) => [point.lat, point.lon, point.pixelX, point.pixelY].every(Number.isFinite));

  map.setBearing(bearing);
  await wait(400);

  const centerOf = (element) => {
    const box = element.getBoundingClientRect();
    return { x: box.left + box.width / 2, y: box.top + box.height / 2 };
  };
  const distance = (first, second) => Math.hypot(first.x - second.x, first.y - second.y);

  // Photo pixels: a probe with the photo's own transform, in the photo's own pane.
  const image = appState.photoOverlay.getElement();
  const photoProbe = document.createElement("div");
  photoProbe.style.cssText =
    "position:absolute;left:0;top:0;pointer-events:none;transform-origin:0 0;" +
    "width:" + image.style.width + ";height:" + image.style.height + ";transform:" + image.style.transform;
  const photoDots = points.map((point) => {
    const dot = document.createElement("div");
    dot.style.cssText = "position:absolute;width:0;height:0;left:" + point.pixelX + "px;top:" + point.pixelY + "px";
    photoProbe.appendChild(dot);
    return dot;
  });
  image.parentNode.appendChild(photoProbe);

  // The app's own POI circle markers (SVG, rotating overlay pane), keyed by position.
  const appPoiMarkers = [];
  appState.routeLayer.eachLayer((layer) => {
    if (layer instanceof L.CircleMarker && layer._path) appPoiMarkers.push(layer);
  });
  const findAppMarker = (point) =>
    appPoiMarkers.find((layer) => {
      const latLng = layer.getLatLng();
      return Math.abs(latLng.lat - point.lat) < 1e-9 && Math.abs(latLng.lng - point.lon) < 1e-9;
    });

  // Probe vector markers (rotating pane) and DOM markers (leaflet-rotate's non-rotating pane).
  const probeLayers = L.layerGroup().addTo(map);
  const vectorProbes = points.map((point) =>
    L.circleMarker([point.lat, point.lon], { radius: 2, weight: 0, fillOpacity: 0 }).addTo(probeLayers),
  );
  const markerProbes = points.map((point) =>
    L.marker([point.lat, point.lon], {
      icon: L.divIcon({ className: "", iconSize: [2, 2], iconAnchor: [1, 1], html: "" }),
      interactive: false,
    }).addTo(probeLayers),
  );
  await wait(100);

  const rows = points.map((point, pointIndex) => {
    const appMarker = point.kind === "poi" ? findAppMarker(point) : null;
    const photoPoint = centerOf(photoDots[pointIndex]);
    const vectorPoint = centerOf((appMarker || vectorProbes[pointIndex])._path);
    const markerPoint = centerOf(markerProbes[pointIndex].getElement());
    return {
      kind: point.kind,
      name: point.name,
      usedAppMarker: Boolean(appMarker),
      photoToVectorPx: distance(photoPoint, vectorPoint),
      photoToMarkerPx: distance(photoPoint, markerPoint),
      vectorToMarkerPx: distance(vectorPoint, markerPoint),
    };
  });
  map.removeLayer(probeLayers);
  photoProbe.remove();

  const worst = (field) => rows.reduce((maximum, row) => Math.max(maximum, row[field]), 0);
  return {
    bearing: map.getBearing(),
    poiCount: rows.filter((row) => row.kind === "poi").length,
    appPoiMarkersMatched: rows.filter((row) => row.usedAppMarker).length,
    junctionCount: rows.filter((row) => row.kind === "junction").length,
    maxPhotoToVectorPx: worst("photoToVectorPx"),
    maxPhotoToMarkerPx: worst("photoToMarkerPx"),
    maxVectorToMarkerPx: worst("vectorToMarkerPx"),
    worstPoint: rows.slice().sort((left, right) => right.photoToVectorPx - left.photoToVectorPx)[0] || null,
  };
}

async function waitForTilesInPage() {
  const wait = (milliseconds) => new Promise((done) => setTimeout(done, milliseconds));
  for (let attempt = 0; attempt < 150; attempt += 1) {
    const tiles = Array.from(document.querySelectorAll("#main-map img.leaflet-tile"));
    const pending = tiles.filter(
      (tile) => !tile.classList.contains("leaflet-tile-loaded") || Number(getComputedStyle(tile).opacity) < 1,
    );
    if (tiles.length && !pending.length) return { tiles: tiles.length };
    await wait(100);
  }
  throw new Error("map tiles did not finish loading");
}

async function setSeamProbeInPage({ enabled }) {
  const styleId = "seam-probe-style";
  const existing = document.getElementById(styleId);
  if (existing) existing.remove();
  if (enabled) {
    const style = document.createElement("style");
    style.id = styleId;
    style.textContent =
      "body * { visibility: hidden !important; }" +
      "#main-map, #main-map .leaflet-tile-pane, #main-map .leaflet-tile-pane * { visibility: visible !important; }" +
      "#main-map, #main-map.leaflet-container { background: #ff00ff !important; }";
    document.head.appendChild(style);
  }
  return { enabled };
}

async function countSeamPixelsInPage({ pngBase64 }) {
  const response = await fetch("data:image/png;base64," + pngBase64);
  const bitmap = await createImageBitmap(await response.blob());
  const canvas = document.createElement("canvas");
  canvas.width = bitmap.width;
  canvas.height = bitmap.height;
  const context = canvas.getContext("2d");
  context.drawImage(bitmap, 0, 0);
  const mapBox = document.getElementById("main-map").getBoundingClientRect();
  const scale = bitmap.width / window.innerWidth;
  const left = Math.max(0, Math.round(mapBox.left * scale));
  const top = Math.max(0, Math.round(mapBox.top * scale));
  const width = Math.min(bitmap.width - left, Math.round(mapBox.width * scale));
  const height = Math.min(bitmap.height - top, Math.round(mapBox.height * scale));
  const pixels = context.getImageData(left, top, width, height).data;
  let seamPixels = 0;
  for (let offset = 0; offset < pixels.length; offset += 4) {
    const red = pixels[offset];
    const green = pixels[offset + 1];
    const blue = pixels[offset + 2];
    // Background bleeding through a tile edge: strongly magenta-tinted.
    if (red - green > 40 && blue - green > 40) seamPixels += 1;
  }
  return { seamPixels, sampledPixels: width * height };
}

/* ---------------------------------------- runner ---------------------------------------- */

async function startFirefox(firefoxPath) {
  const profileDir = mkdtempSync(join(tmpdir(), "trailgraph-bidi-"));
  const firefox = spawn(
    firefoxPath,
    ["--headless", "--no-remote", "--profile", profileDir, "--remote-debugging-port", String(FIREFOX_DEBUG_PORT)],
    { stdio: "ignore" },
  );
  return { firefox, bidiUrl: "ws://127.0.0.1:" + FIREFOX_DEBUG_PORT + "/session" };
}

async function main() {
  const options = parseOptions(process.argv.slice(2));
  if (!options.mapId) throw new Error("--map-id is required (a saved map with an image)");
  const bearings = options.bearings.split(",").map(Number).filter(Number.isFinite);
  const tolerancePx = Number(options.tolerance);
  const outputDir = resolve(options.out);
  mkdirSync(outputDir, { recursive: true });

  let firefoxProcess = null;
  let bidiUrl = options.bidi;
  if (!bidiUrl) {
    const started = await startFirefox(options.firefox);
    firefoxProcess = started.firefox;
    bidiUrl = started.bidiUrl;
  }

  const session = await BidiSession.connect(bidiUrl);
  try {
    await session.send("session.new", { capabilities: { alwaysMatch: { acceptInsecureCerts: true } } });
    const tree = await session.send("browsingContext.getTree", {});
    const context = tree.contexts[0].context;
    await session.send("browsingContext.setViewport", {
      context,
      viewport: { width: Number(options.width), height: Number(options.height) },
      devicePixelRatio: Number(options.dpr),
    });
    console.log("opening " + options.url);
    // Do not wait on load events: the browser's start page may still be loading from the network.
    await session.send("browsingContext.navigate", { context, url: options.url, wait: "none" });
    let appReady = false;
    for (let attempt = 0; attempt < 20 && !appReady; attempt += 1) {
      await delay(1000);
      try {
        appReady = (await session.callInPage(context, waitForAppInPage, {})).ready;
      } catch (error) {
        if (attempt === 19) throw error; // the old document was still being replaced
      }
    }
    console.log("opening map " + options.mapId + " from History");
    const opened = await session.callInPage(context, openSavedMapInPage, { mapId: options.mapId });
    const report = { url: options.url, mapId: options.mapId, opened, tolerancePx, bearings: [] };

    for (const bearing of bearings) {
      const alignment = await session.callInPage(context, measureAlignmentInPage, { mapId: options.mapId, bearing });
      await session.callInPage(context, waitForTilesInPage, {});
      const overlayShot = await session.send("browsingContext.captureScreenshot", { context });
      writeFileSync(join(outputDir, "bearing-" + bearing + "-photo.png"), Buffer.from(overlayShot.data, "base64"));

      await session.callInPage(context, setSeamProbeInPage, { enabled: true });
      await delay(150);
      const tileShot = await session.send("browsingContext.captureScreenshot", { context });
      await session.callInPage(context, setSeamProbeInPage, { enabled: false });
      writeFileSync(join(outputDir, "bearing-" + bearing + "-tiles.png"), Buffer.from(tileShot.data, "base64"));
      const seams = await session.callInPage(context, countSeamPixelsInPage, { pngBase64: tileShot.data });

      const aligned =
        alignment.maxPhotoToVectorPx <= tolerancePx &&
        alignment.maxPhotoToMarkerPx <= tolerancePx &&
        alignment.maxVectorToMarkerPx <= tolerancePx;
      report.bearings.push({ ...alignment, ...seams, aligned, seamFree: seams.seamPixels === 0 });
      console.log(
        "bearing " + String(bearing).padStart(3) + "°  photo↔path " + alignment.maxPhotoToVectorPx.toFixed(2) +
          " px  photo↔marker " + alignment.maxPhotoToMarkerPx.toFixed(2) + " px  (" + alignment.poiCount +
          " POIs, " + alignment.junctionCount + " junctions)  seam pixels " + seams.seamPixels +
          (aligned && seams.seamPixels === 0 ? "  OK" : "  FAIL"),
      );
    }

    writeFileSync(join(outputDir, "report.json"), JSON.stringify(report, null, 2));
    console.log("report and screenshots: " + outputDir);
    const passed = report.bearings.every((entry) => entry.aligned && entry.seamFree);
    process.exitCode = passed ? 0 : 1;
  } finally {
    try {
      await session.send("session.end", {});
    } catch {
      /* browser already closing */
    }
    session.socket.close();
    if (firefoxProcess) firefoxProcess.kill();
  }
}

main().catch((error) => {
  console.error(error.message || error);
  process.exitCode = 2;
});
