#!/usr/bin/env node
/**
 * Standalone (no backend) scan verification in a real browser (Firefox over WebDriver BiDi; no npm
 * dependencies), as the Android app runs it:
 *
 * - serves `web/` with a generated `js/build-endpoints.js` (no backend, VLM = the mock below) and a
 *   mock llama-server whose reply has the faults seen on the device: a POI on the title banner, a
 *   guessed lattice over the 施設概要 table, a duplicate and label positions off by ~2 %;
 * - preloads a Capacitor stand-in (`isNativePlatform() === true`, `CapacitorHttp` over `fetch`), so
 *   the app takes its native code paths (no backend → standalone scan, native HTTP transport);
 * - loads the photo through the Transpose code (`loadPhotoFile`, EXIF applied once), sets the two
 *   anchors, runs `runMapScan`, then taps POIs with touch input and checks that each tap sets B,
 *   draws the dashed green connector, the cyan halo and white core, and the `Route: …` status.
 *
 * Usage: npm run verify:standalone [-- --photo tests/fixtures/gyoda_park_board.jpg --screenshot out.png]
 * Options: --bidi ws://127.0.0.1:9224/session (attach to a running Firefox) --firefox firefox --port 3091
 */

import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { mkdtempSync, readFileSync, writeFileSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { extname, join, normalize, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { renderBuildEndpointsModule } from "./endpoint-env.mjs";

const ROOT = fileURLToPath(new URL("..", import.meta.url));
const WEB_DIR = join(ROOT, "web");
const DEFAULT_OPTIONS = {
  photo: "tests/fixtures/gyoda_park_board.jpg",
  screenshot: join(tmpdir(), "trailgraph-standalone-scan.png"),
  bidi: "",
  firefox: "firefox",
  port: "3091",
};
const FIREFOX_DEBUG_PORT = 9224;
const VIEWPORT = { width: 390, height: 844 };
const MOCK_VLM_PATH = "/mock-vlm/v1/chat/completions";
const ANCHORS_UV = [
  { uv: [0.234, 0.417], gps: [35.7215, 139.9905] },
  { uv: [0.898, 0.5], gps: [35.719, 139.9975] },
];
/** Board areas no POI may sit on (UV): the title banner and the 施設概要 table. */
const FORBIDDEN_AREAS = [
  { name: "title banner", minU: 0.25, minV: 0.0, maxU: 1.0, maxV: 0.16 },
  { name: "施設概要 table", minU: 0.43, minV: 0.62, maxU: 0.77, maxV: 0.9 },
];

/** Reply of a weak VLM on the Gyoda board, on the requested 0–1000 grid. */
function buildMockVlmReply() {
  const lattice = ["メイン広場", "芝生広場", "催物広場", "ワンパク広場"].flatMap((name, row) => [
    { name, category: "park", x: 500, y: 660 + row * 30 },
    { name: name + "(西)", category: "park", x: 700, y: 660 + row * 30 },
  ]);
  return {
    map_bbox: [20, 60, 990, 840],
    pois: [
      { name: "県立行田公園 案内図", name_en: "Gyoda Park guide map", category: "park", x: 625, y: 99 },
      { name: "芝生広場", name_en: "Lawn", category: "park", x: 208, y: 436 },
      { name: "催物広場", name_en: "Event Plaza", category: "park", x: 151, y: 600 },
      { name: "レストコーナー", name_en: "Rest Corner", category: "landmark", x: 353, y: 385 },
      { name: "東メイン広場", name_en: "East Main Plaza", category: "park", x: 476, y: 498 },
      { name: "東メイン広場", name_en: "East Main Plaza", category: "park", x: 480, y: 500 },
      { name: "駐車場", name_en: "Parking", category: "landmark", x: 117, y: 136 },
      { name: "日本庭園", name_en: "Japanese Garden", category: "park", x: 890, y: 436 },
      { name: "駐車場", name_en: "Parking", category: "landmark", x: 920, y: 592 },
      { name: "ワンパク広場", name_en: "Play Plaza", category: "park", x: 269, y: 650 },
      ...lattice,
    ],
    paths: [],
  };
}

function parseOptions(argv) {
  const options = { ...DEFAULT_OPTIONS };
  for (let argumentIndex = 0; argumentIndex < argv.length; argumentIndex += 1) {
    const flag = argv[argumentIndex];
    if (!flag.startsWith("--")) continue;
    const key = flag.slice(2);
    if (!(key in options)) throw new Error("Unknown option " + flag);
    options[key] = argv[argumentIndex + 1];
    argumentIndex += 1;
  }
  return options;
}

const delay = (milliseconds) => new Promise((done) => setTimeout(done, milliseconds));
const CONTENT_TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json",
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".svg": "image/svg+xml",
};

/** Static `web/` + generated endpoints module + the photo + the mock llama-server. */
function startServer(port, photoPath) {
  const vlmRequests = [];
  const server = createServer((request, response) => {
    const url = new URL(request.url, "http://localhost");
    if (request.method === "POST" && url.pathname === MOCK_VLM_PATH) {
      let body = "";
      request.on("data", (chunk) => (body += chunk));
      request.on("end", () => {
        const parsed = JSON.parse(body || "{}");
        const imagePart = parsed.messages?.[0]?.content?.find((part) => part.type === "image_url");
        vlmRequests.push({ bytes: body.length, hasImage: Boolean(imagePart), prompt: parsed.messages?.[0]?.content?.[0]?.text || "" });
        response.writeHead(200, { "Content-Type": "application/json" });
        response.end(JSON.stringify({ choices: [{ message: { role: "assistant", content: "```json\n" + JSON.stringify(buildMockVlmReply()) + "\n```" } }] }));
      });
      return;
    }
    if (url.pathname === "/js/build-endpoints.js") {
      response.writeHead(200, { "Content-Type": CONTENT_TYPES[".js"], "Cache-Control": "no-store" });
      response.end(renderBuildEndpointsModule({ backendUrl: "", vlmUrl: "http://127.0.0.1:" + port + MOCK_VLM_PATH, vlmModel: "mock-gemma" }));
      return;
    }
    if (url.pathname === "/verify-photo") {
      response.writeHead(200, { "Content-Type": CONTENT_TYPES[extname(photoPath).toLowerCase()] || "application/octet-stream" });
      response.end(readFileSync(photoPath));
      return;
    }
    const relativePath = normalize(decodeURIComponent(url.pathname === "/" ? "/index.html" : url.pathname)).replace(/^([/\\])+/, "");
    const filePath = join(WEB_DIR, relativePath);
    if (!filePath.startsWith(WEB_DIR) || !existsSync(filePath)) {
      response.writeHead(404);
      response.end();
      return;
    }
    response.writeHead(200, { "Content-Type": CONTENT_TYPES[extname(filePath)] || "application/octet-stream", "Cache-Control": "no-store" });
    response.end(readFileSync(filePath));
  });
  return new Promise((ready) => server.listen(Number(port), "127.0.0.1", () => ready({ server, vlmRequests })));
}

class BidiSession {
  constructor(socket) {
    this.socket = socket;
    this.nextCommandId = 1;
    this.pending = new Map();
    this.context = null;
    socket.addEventListener("message", (event) => {
      const message = JSON.parse(event.data);
      const entry = this.pending.get(message.id);
      if (!entry) return;
      this.pending.delete(message.id);
      if (message.type === "error") entry.rejectCommand(new Error(message.error + ": " + message.message));
      else entry.resolveCommand(message.result);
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

  async callInPage(pageFunction, argument = null) {
    const expression =
      "(" + pageFunction.toString() + ")(" + JSON.stringify(argument) + ").then((value) => JSON.stringify(value))";
    const response = await this.send("script.evaluate", {
      expression,
      target: { context: this.context },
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

/** Capacitor stand-in installed before the app's modules run. */
function installNativeBridgeStandIn() {
  window.Capacitor = {
    isNativePlatform: () => true,
    getPlatform: () => "android",
    Plugins: {
      CapacitorHttp: {
        request: async (request) => {
          const reply = await fetch(request.url, { method: request.method, headers: request.headers, body: request.data });
          return { status: reply.status, data: await reply.text(), headers: {} };
        },
      },
    },
  };
}

async function runStandaloneScanInPage({ anchors }) {
  const wait = (milliseconds) => new Promise((done) => setTimeout(done, milliseconds));
  for (let attempt = 0; attempt < 200 && !(window.L && document.querySelector("#main-map.leaflet-container")); attempt += 1) await wait(100);
  const { appState } = await import("/js/state.js");
  const { loadPhotoFile, runMapScan } = await import("/js/map-scanner.js");
  const photoBlob = await (await fetch("/verify-photo")).blob();
  await loadPhotoFile(new File([photoBlob], "board.jpg", { type: photoBlob.type || "image/jpeg" }));
  const calibrationImage = document.getElementById("calib-photo-img");
  for (let attempt = 0; attempt < 100 && !(calibrationImage.naturalWidth && calibrationImage.src.startsWith("data:")); attempt += 1) await wait(100);
  calibrationImage.classList.remove("hidden");
  const imageWidth = calibrationImage.naturalWidth;
  const imageHeight = calibrationImage.naturalHeight;
  appState.photoPinPixels = anchors.map((anchor) => [anchor.uv[0] * imageWidth, anchor.uv[1] * imageHeight]);
  appState.pinGps = anchors.map((anchor) => anchor.gps.slice());
  appState.vlmStages = { pois: true, paths: true };
  const startedAt = performance.now();
  await runMapScan();
  for (let attempt = 0; attempt < 50 && !appState.poiTapTargets.length; attempt += 1) await wait(100);
  const graph = appState.standaloneGraph;
  return {
    imageWidth,
    imageHeight,
    scanMs: Math.round(performance.now() - startedAt),
    scanMessage: document.getElementById("scan-msg").textContent,
    statusLine: document.getElementById("status-line").textContent,
    report: appState.standaloneReport,
    pois: graph
      ? graph.pois.map((poi) => ({ id: poi.id, name: poi.name, placement: poi.placement, snapped: poi.snapped, uploadPixel: [poi.px_x, poi.px_y] }))
      : [],
    tapTargets: appState.poiTapTargets.length,
    drawnPathLines: appState.routeLayer ? appState.routeLayer.getLayers().filter((layer) => layer instanceof L.Polyline && !(layer instanceof L.CircleMarker)).length : 0,
  };
}

/** Viewport position of a POI dot after centering it. */
async function locatePoiInPage({ nodeId }) {
  const wait = (milliseconds) => new Promise((done) => setTimeout(done, milliseconds));
  const { appState } = await import("/js/state.js");
  const { map } = await import("/js/map-view.js");
  const target = appState.poiTapTargets.find((entry) => entry.nodeId === nodeId);
  map.setView(target.latLng, 17, { animate: false });
  await wait(400);
  const containerPoint = map.latLngToContainerPoint(target.latLng);
  const containerBox = map.getContainer().getBoundingClientRect();
  return { x: Math.round(containerBox.left + containerPoint.x), y: Math.round(containerBox.top + containerPoint.y) };
}

async function readRouteInPage({ nodeId }) {
  const wait = (milliseconds) => new Promise((done) => setTimeout(done, milliseconds));
  const { appState } = await import("/js/state.js");
  for (let attempt = 0; attempt < 50 && !(appState.selectedGoalId === nodeId && appState.activeCypherRouteLayer); attempt += 1) await wait(100);
  const layers = appState.activeCypherRouteLayer ? appState.activeCypherRouteLayer.getLayers() : [];
  const polylines = layers.filter((layer) => layer instanceof L.Polyline);
  return {
    selectedGoalId: appState.selectedGoalId,
    connector: polylines.some((line) => line.options.color === "#10B981" && line.options.dashArray),
    halo: polylines.some((line) => line.options.className === "cypher-route-glow-halo"),
    core: polylines.some((line) => line.options.className === "cypher-route-glow-core" && line.options.color === "#ffffff"),
    endBadge: Boolean(document.querySelector(".route-endpoint-end")),
    startBadge: Boolean(document.querySelector(".route-endpoint-start")),
    statusLine: document.getElementById("status-line").textContent,
    toast: document.getElementById("toast") ? document.getElementById("toast").textContent : "",
    popupOpen: Boolean(document.querySelector(".leaflet-popup")),
  };
}

async function openSession(options) {
  let firefoxProcess = null;
  let bidiUrl = options.bidi;
  if (!bidiUrl) {
    const profileDirectory = mkdtempSync(join(tmpdir(), "trailgraph-standalone-"));
    writeFileSync(join(profileDirectory, "user.js"), 'user_pref("dom.w3c_touch_events.enabled", 1);\nuser_pref("ui.primaryPointerCapabilities", 2);\n');
    firefoxProcess = spawn(
      options.firefox,
      ["--headless", "--no-remote", "--profile", profileDirectory, "--remote-debugging-port", String(FIREFOX_DEBUG_PORT)],
      { stdio: "ignore" },
    );
    bidiUrl = "ws://127.0.0.1:" + FIREFOX_DEBUG_PORT + "/session";
  }
  const session = await BidiSession.connect(bidiUrl);
  await session.send("session.new", { capabilities: {} });
  session.context = (await session.send("browsingContext.getTree", {})).contexts[0].context;
  await session.send("browsingContext.setViewport", { context: session.context, viewport: VIEWPORT, devicePixelRatio: 2 });
  await session.send("script.addPreloadScript", { functionDeclaration: installNativeBridgeStandIn.toString() });
  return { session, firefoxProcess };
}

async function main() {
  const options = parseOptions(process.argv.slice(2));
  const photoPath = resolve(ROOT, options.photo);
  const { server, vlmRequests } = await startServer(options.port, photoPath);
  const { session, firefoxProcess } = await openSession(options);
  const failures = [];
  const check = (condition, message) => {
    console.log((condition ? "  ok   " : "  FAIL ") + message);
    if (!condition) failures.push(message);
  };
  try {
    await session.send("browsingContext.navigate", { context: session.context, url: "http://127.0.0.1:" + options.port + "/", wait: "complete" });
    const scan = await session.callInPage(runStandaloneScanInPage, { anchors: ANCHORS_UV });
    console.log("Standalone scan of " + options.photo + " (" + scan.imageWidth + "×" + scan.imageHeight + ", " + scan.scanMs + " ms):");
    console.log("  scan message: " + scan.scanMessage);
    console.log("  status line:  " + scan.statusLine);
    console.log("  report: " + JSON.stringify(scan.report));
    check(vlmRequests.length === 1 && vlmRequests[0].hasImage, "one VLM request with the photo through the native HTTP stand-in");
    check(/施設概要/.test(vlmRequests[0] ? vlmRequests[0].prompt : ""), "prompt tells the VLM to skip the facility table");
    check(scan.report && scan.report.parkRegion, "park map region detected on the device");
    check(scan.drawnPathLines >= 40, scan.drawnPathLines + " path lines drawn (walkway network, not a few VLM traces)");
    check(scan.report && scan.report.connectedShare >= 0.6, Math.round((scan.report ? scan.report.connectedShare : 0) * 100) + "% of the walkway length in one network");
    const uploadScale = Math.min(1, 2048 / Math.max(scan.imageWidth, scan.imageHeight));
    const uploadWidth = Math.round(scan.imageWidth * uploadScale);
    const uploadHeight = Math.round(scan.imageHeight * uploadScale);
    const poisInForbiddenAreas = scan.pois.filter((poi) => {
      const [u, v] = [poi.uploadPixel[0] / uploadWidth, poi.uploadPixel[1] / uploadHeight];
      return FORBIDDEN_AREAS.some((area) => u >= area.minU && u <= area.maxU && v >= area.minV && v <= area.maxV);
    });
    check(poisInForbiddenAreas.length === 0, "no POI on the title banner or the 施設概要 table (" + scan.pois.length + " POIs kept)");
    check(scan.tapTargets === scan.pois.length && scan.pois.length >= 6, scan.tapTargets + " POI tap targets");
    const routablePois = scan.pois.filter((poi) => poi.snapped);
    for (const poi of routablePois.slice(0, 4)) {
      const point = await session.callInPage(locatePoiInPage, { nodeId: poi.id });
      await session.send("input.performActions", {
        context: session.context,
        actions: [
          {
            type: "pointer",
            id: "finger0",
            parameters: { pointerType: "touch" },
            actions: [
              { type: "pointerMove", x: point.x, y: point.y, duration: 0 },
              { type: "pointerDown", button: 0 },
              { type: "pause", duration: 60 },
              { type: "pointerUp", button: 0 },
            ],
          },
        ],
      });
      await session.send("input.releaseActions", { context: session.context });
      const route = await session.callInPage(readRouteInPage, { nodeId: poi.id });
      console.log("Tap " + poi.name + " (" + poi.placement + "): " + route.statusLine);
      check(route.selectedGoalId === poi.id, "tap selects " + poi.name + " as B");
      check(route.connector && route.halo && route.core, "dashed green connector, cyan halo and white core drawn");
      check(route.endBadge && !route.startBadge, "B badge drawn, no A pin (the green dot is the origin)");
      check(/^Route: .+ → .+ · \d+ m/.test(route.statusLine), "status pill shows the route and its length");
      check(!route.popupOpen, "no popup blocks the next tap");
    }
    const screenshot = await session.send("browsingContext.captureScreenshot", { context: session.context });
    writeFileSync(options.screenshot, Buffer.from(screenshot.data, "base64"));
    console.log("Screenshot: " + options.screenshot);
  } finally {
    try {
      await session.send("session.end", {});
    } catch {
      /* browser already closing */
    }
    session.socket.close();
    if (firefoxProcess) firefoxProcess.kill();
    server.close();
  }
  console.log(failures.length ? "FAIL (" + failures.length + ")" : "PASS");
  process.exitCode = failures.length ? 1 : 0;
}

main().catch((error) => {
  console.error(error.message || error);
  process.exitCode = 2;
});
