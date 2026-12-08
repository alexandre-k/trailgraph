#!/usr/bin/env node
/**
 * Touch interaction verification in a real browser (Firefox, WebDriver BiDi; no npm dependencies).
 *
 * Opens a saved, transposed map from History, picks a destination (so the B badge and route
 * exist) and checks:
 *
 * 1. Mid-gesture alignment: during zoom animations (every animation frame) and during a real
 *    two-finger touch pinch-out, rotate and pinch-in+rotate (measured while the fingers are still
 *    down), how far the SVG POI dots, the live-GPS puck and the B badge are drawn from the spot
 *    the photo shows for the same place. The photo position is read from its computed, in-flight
 *    CSS transform. Fails above `--tolerance` px.
 * 2. POI taps: single-finger touch taps on the dot, 12/20/26 px off, with 6 and 10 px of finger
 *    roll (must select), a 15 px drag (must not), between two POIs 24–48 px apart (nearest wins),
 *    and on empty map (must move the pin in manual-unlocked mode). Runs in Live GPS and in
 *    manual-unlocked mode and fails on any wrong selection or any user-pin move by a POI tap.
 *
 * Firefox must report a coarse (touch-first) pointer for the 8 px click tolerance: when this
 * script starts Firefox it writes `ui.primaryPointerCapabilities = 1` into a fresh profile; with
 * --bidi, start Firefox with that pref yourself.
 *
 * Usage (server running, map saved with an image and POIs):
 *   node scripts/verify-map-interactions.mjs --url http://127.0.0.1:3033/ --map-id <map_id>
 * Options: --bidi ws://127.0.0.1:9223/session  --firefox firefox  --tolerance 3
 */

import { spawn } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const DEFAULT_OPTIONS = { url: "http://127.0.0.1:3033/", mapId: "", bidi: "", firefox: "firefox", tolerance: "3" };
const FIREFOX_DEBUG_PORT = 9224;
const VIEWPORT = { width: 390, height: 844 };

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

  /** One input chunk per finger; fingers stay down between chunks until a pointerUp. */
  performFingerActions(fingerActionLists) {
    return this.send("input.performActions", {
      context: this.context,
      actions: fingerActionLists.map((fingerActions, fingerIndex) => ({
        type: "pointer",
        id: "finger" + fingerIndex,
        parameters: { pointerType: "touch" },
        actions: fingerActions,
      })),
    });
  }
}

/* ---------- page functions: serialized with toString() and run inside the app ---------- */

async function waitForAppInPage() {
  const wait = (milliseconds) => new Promise((done) => setTimeout(done, milliseconds));
  for (let attempt = 0; attempt < 200; attempt += 1) {
    if (window.L && document.querySelector("#main-map.leaflet-container") && document.getElementById("btn-history")) {
      await wait(500);
      return { ready: true };
    }
    await wait(100);
  }
  throw new Error("the app did not start");
}

/** Open the map, choose the last POI as destination and install the alignment probe. */
async function prepareMapInPage({ mapId, locationMode }) {
  const wait = (milliseconds) => new Promise((done) => setTimeout(done, milliseconds));
  const { appState } = await import("/js/state.js");
  const { map, puck } = await import("/js/map-view.js");
  document.getElementById("btn-history").click();
  let openButton = null;
  for (let attempt = 0; attempt < 100 && !openButton; attempt += 1) {
    openButton = document.querySelector('[data-history-action="open"][data-map-id="' + CSS.escape(mapId) + '"]');
    if (!openButton) await wait(100);
  }
  if (!openButton) throw new Error("map " + mapId + " is not listed in History");
  openButton.click();
  for (let attempt = 0; attempt < 150; attempt += 1) {
    const image = appState.photoOverlay && appState.photoOverlay.getElement();
    if (image && image.complete && image.naturalWidth && appState.poiTapTargets.length) break;
    await wait(100);
  }
  const response = await fetch("/api/maps/" + encodeURIComponent(mapId) + "/cypher", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      query: "MATCH (p:POI {map_id: $map_id}) RETURN p.id AS id, p.lat AS lat, p.lon AS lon, p.px_x AS pixelX, p.px_y AS pixelY",
    }),
  });
  const pois = (await response.json()).rows || [];
  if (!pois.length) throw new Error("map " + mapId + " has no POIs");
  window.dispatchEvent(new CustomEvent("trailgraph:destination-selected", { detail: { nodeId: pois[pois.length - 1].id } }));
  for (let attempt = 0; attempt < 100 && !document.querySelector(".route-endpoint-end"); attempt += 1) await wait(100);
  if (locationMode === "manual_unlocked") {
    for (let attempt = 0; attempt < 3 && appState.locationMode !== "manual_unlocked"; attempt += 1) {
      document.getElementById("btn-thumb-lock").click();
      await wait(200);
    }
  }
  await wait(600);

  const transform = appState.activeMapDetail.transform;
  const latLngToPhotoPixel = (lat, lon) => {
    const [scaleReal, scaleImaginary] = transform.scale_rotate;
    const worldReal = lon * transform.longitude_scale - transform.translation[0];
    const worldImaginary = lat - transform.translation[1];
    const scaleNormSquared = scaleReal * scaleReal + scaleImaginary * scaleImaginary;
    const pixelReal = (worldReal * scaleReal + worldImaginary * scaleImaginary) / scaleNormSquared;
    const pixelImaginary = (worldImaginary * scaleReal - worldReal * scaleImaginary) / scaleNormSquared;
    return [pixelReal, -pixelImaginary];
  };
  window.__interactionProbe = {
    pois,
    measureAlignment() {
      const image = appState.photoOverlay.getElement();
      let photoProbe = window.__interactionPhotoProbe;
      if (!photoProbe || photoProbe.parentNode !== image.parentNode) {
        photoProbe = document.createElement("div");
        photoProbe.style.cssText =
          "position:absolute;left:0;top:0;pointer-events:none;transform-origin:0 0;width:" +
          image.style.width + ";height:" + image.style.height;
        image.parentNode.appendChild(photoProbe);
        window.__interactionPhotoProbe = photoProbe;
      }
      photoProbe.style.transform = getComputedStyle(image).transform;
      photoProbe.innerHTML = "";
      const photoScreenPoint = ([pixelX, pixelY]) => {
        const dot = document.createElement("div");
        dot.style.cssText = "position:absolute;width:0;height:0;left:" + pixelX + "px;top:" + pixelY + "px";
        photoProbe.appendChild(dot);
        const box = dot.getBoundingClientRect();
        return { x: box.left, y: box.top };
      };
      const centerOf = (element) => {
        const box = element.getBoundingClientRect();
        return { x: box.left + box.width / 2, y: box.top + box.height / 2 };
      };
      const gapPx = (first, second) => Math.hypot(first.x - second.x, first.y - second.y);
      let poiDotGapPx = 0;
      for (const target of appState.poiTapTargets) {
        const poi = pois.find((row) => row.id === target.nodeId);
        if (!poi || !target.dotMarker._path) continue;
        poiDotGapPx = Math.max(poiDotGapPx, gapPx(photoScreenPoint([poi.pixelX, poi.pixelY]), centerOf(target.dotMarker._path)));
      }
      const markerGapPx = (marker) => {
        if (!marker || !marker.getElement()) return 0;
        const latLng = marker.getLatLng();
        return gapPx(photoScreenPoint(latLngToPhotoPixel(latLng.lat, latLng.lng)), centerOf(marker.getElement()));
      };
      let endMarker = null;
      map.eachLayer((layer) => {
        if (layer instanceof L.Marker && layer.getElement() && layer.getElement().querySelector(".route-endpoint-end")) endMarker = layer;
      });
      return {
        zoom: Number(map.getZoom().toFixed(3)),
        bearing: Number(map.getBearing().toFixed(1)),
        poiDotGapPx,
        puckGapPx: markerGapPx(puck),
        endMarkerGapPx: markerGapPx(endMarker),
      };
    },
  };
  return { pois: pois.length, locationMode: appState.locationMode, clickTolerance: map.options.clickTolerance };
}

async function measureAlignmentInPage() {
  await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
  return window.__interactionProbe.measureAlignment();
}

async function sampleZoomAnimationInPage({ zoomDelta }) {
  const { map } = await import("/js/map-view.js");
  const samples = [];
  const startedMs = performance.now();
  map.setZoomAround(map.getSize().divideBy(2).add([60, -90]), map.getZoom() + zoomDelta);
  await new Promise((done) => {
    const sampleFrame = () => {
      samples.push(window.__interactionProbe.measureAlignment());
      if (performance.now() - startedMs < 450) requestAnimationFrame(sampleFrame);
      else done();
    };
    requestAnimationFrame(sampleFrame);
  });
  return samples;
}

async function setViewInPage({ zoom, bearing }) {
  const { map } = await import("/js/map-view.js");
  if (bearing != null) map.setBearing(bearing);
  if (zoom != null) map.setZoom(zoom, { animate: false });
  map.closePopup();
  await new Promise((done) => setTimeout(done, 400));
  return true;
}

/** Screen positions of visible POI dots, plus the current user-pin position (after the map settles). */
async function readTapTargetsInPage() {
  const wait = (milliseconds) => new Promise((done) => setTimeout(done, milliseconds));
  const { appState } = await import("/js/state.js");
  const { map, puck } = await import("/js/map-view.js");
  // Selecting a destination fits the route into view with an animation; aim only once it ends.
  for (let attempt = 0; attempt < 40; attempt += 1) {
    const isAnimating = map._animatingZoom || (map._panAnim && map._panAnim._inProgress) || map._flyToFrame;
    if (!isAnimating) break;
    await wait(50);
  }
  await wait(120);
  map.closePopup();
  appState.selectedGoalId = "";
  const containerBox = map.getContainer().getBoundingClientRect();
  const targets = [];
  const poiIds = new Set(window.__interactionProbe.pois.map((poi) => poi.id));
  for (const target of appState.poiTapTargets) {
    // Only real POIs: the route's start junction also gets a dot, but moves with the route.
    if (!target.dotMarker._path || !poiIds.has(target.nodeId)) continue;
    const box = target.dotMarker._path.getBoundingClientRect();
    const x = box.left + box.width / 2;
    const y = box.top + box.height / 2;
    if (x < containerBox.left + 40 || x > containerBox.right - 40 || y < 170 || y > 630) continue;
    if (targets.some((existing) => existing.id === target.nodeId)) continue;
    targets.push({ id: target.nodeId, x, y, lat: target.latLng.lat, lon: target.latLng.lng });
  }
  const puckLatLng = puck.getLatLng();
  return { targets, puck: [puckLatLng.lat, puckLatLng.lng] };
}

async function centerOnPairInPage({ firstId, secondId, zoom }) {
  const { appState } = await import("/js/state.js");
  const { map } = await import("/js/map-view.js");
  const { pois } = window.__interactionProbe;
  const first = pois.find((poi) => poi.id === firstId);
  const second = pois.find((poi) => poi.id === secondId);
  map.setView([(first.lat + second.lat) / 2, (first.lon + second.lon) / 2], zoom, { animate: false });
  map.closePopup();
  await new Promise((done) => setTimeout(done, 400));
  return { renderedTargetIds: appState.poiTapTargets.map((target) => target.nodeId) };
}

async function readTapResultInPage() {
  await new Promise((done) => setTimeout(done, 450));
  const { appState } = await import("/js/state.js");
  const { puck } = await import("/js/map-view.js");
  const puckLatLng = puck.getLatLng();
  return { selectedGoalId: appState.selectedGoalId, puck: [puckLatLng.lat, puckLatLng.lng] };
}

/* ---------------------------------------- checks ---------------------------------------- */

async function checkMidGestureAlignment(session, tolerancePx) {
  const results = [];
  const worstOf = (samples) =>
    samples.reduce(
      (worst, sample) => ({
        poiDotGapPx: Math.max(worst.poiDotGapPx, sample.poiDotGapPx),
        puckGapPx: Math.max(worst.puckGapPx, sample.puckGapPx),
        endMarkerGapPx: Math.max(worst.endMarkerGapPx, sample.endMarkerGapPx),
      }),
      { poiDotGapPx: 0, puckGapPx: 0, endMarkerGapPx: 0 },
    );
  for (const zoomDelta of [1, -1]) {
    const samples = await session.callInPage(sampleZoomAnimationInPage, { zoomDelta });
    results.push({ label: "zoom animation " + (zoomDelta > 0 ? "in" : "out"), frames: samples.length, ...worstOf(samples) });
    await delay(500);
  }

  const centerX = 195;
  const centerY = 420;
  let radiusPx = 60;
  let angleDegrees = 0;
  const fingerPositions = () =>
    [0, 180].map((offsetDegrees) => {
      const angleRadians = ((angleDegrees + offsetDegrees) * Math.PI) / 180;
      return [Math.round(centerX + radiusPx * Math.cos(angleRadians)), Math.round(centerY + radiusPx * Math.sin(angleRadians))];
    });
  const startPositions = fingerPositions();
  await session.performFingerActions(
    startPositions.map(([x, y]) => [{ type: "pointerMove", x, y }, { type: "pointerDown", button: 0 }]),
  );
  const phases = [
    { label: "touch pinch out (fingers down)", radiusStepPx: 12, angleStepDegrees: 0 },
    { label: "touch rotate (fingers down)", radiusStepPx: 0, angleStepDegrees: 9 },
    { label: "touch pinch in + rotate (fingers down)", radiusStepPx: -14, angleStepDegrees: -6 },
  ];
  for (const phase of phases) {
    const samples = [];
    for (let step = 0; step < 6; step += 1) {
      radiusPx += phase.radiusStepPx;
      angleDegrees += phase.angleStepDegrees;
      await session.performFingerActions(fingerPositions().map(([x, y]) => [{ type: "pointerMove", x, y, duration: 40 }]));
      samples.push(await session.callInPage(measureAlignmentInPage));
    }
    const lastSample = samples[samples.length - 1];
    results.push({ label: phase.label, frames: samples.length, zoom: lastSample.zoom, bearing: lastSample.bearing, ...worstOf(samples) });
  }
  await session.performFingerActions([[{ type: "pointerUp", button: 0 }], [{ type: "pointerUp", button: 0 }]]);
  await delay(800);
  results.push({ label: "after release", frames: 1, ...worstOf([await session.callInPage(measureAlignmentInPage)]) });

  let passed = true;
  for (const result of results) {
    const worstGapPx = Math.max(result.poiDotGapPx, result.puckGapPx, result.endMarkerGapPx);
    const resultPassed = worstGapPx <= tolerancePx;
    passed = passed && resultPassed;
    console.log(
      "  " + result.label.padEnd(40) + "POI dots " + result.poiDotGapPx.toFixed(2) + " px, puck " +
        result.puckGapPx.toFixed(2) + " px, B " + result.endMarkerGapPx.toFixed(2) + " px" +
        (result.bearing != null ? " (zoom " + result.zoom + ", bearing " + result.bearing + "°)" : "") +
        (resultPassed ? "  OK" : "  FAIL"),
    );
  }
  return passed;
}

async function tapAt(session, x, y, rollPx = 0) {
  const actions = [{ type: "pointerMove", x: Math.round(x), y: Math.round(y) }, { type: "pointerDown", button: 0 }];
  if (rollPx) {
    actions.push({ type: "pointerMove", x: Math.round(x + rollPx * 0.8), y: Math.round(y + rollPx * 0.6), duration: 60 });
  }
  actions.push({ type: "pointerUp", button: 0 });
  await session.performFingerActions([actions]);
}

function pinMoved(before, after) {
  return Math.abs(before[0] - after[0]) > 1e-9 || Math.abs(before[1] - after[1]) > 1e-9;
}

async function checkPoiTaps(session, locationMode) {
  let passed = true;
  await session.callInPage(setViewInPage, { zoom: 16, bearing: 0 });
  const tapCases = [
    { label: "on the dot", offsetX: 0, offsetY: 0 },
    { label: "12 px off", offsetX: 12, offsetY: 0 },
    { label: "20 px off", offsetX: 14, offsetY: 14 },
    { label: "26 px off", offsetX: 0, offsetY: -26 },
    { label: "6 px finger roll", offsetX: 0, offsetY: 0, rollPx: 6 },
    { label: "10 px finger roll", offsetX: 3, offsetY: 0, rollPx: 10 },
    { label: "15 px drag (no tap)", offsetX: 0, offsetY: 0, rollPx: 15, expectNoSelection: true },
  ];
  for (const tapCase of tapCases) {
    const outcomes = [];
    for (let targetIndex = 0; targetIndex < 4; targetIndex += 1) {
      const before = await session.callInPage(readTapTargetsInPage);
      const target = before.targets[targetIndex];
      if (!target) continue;
      await tapAt(session, target.x + tapCase.offsetX, target.y + tapCase.offsetY, tapCase.rollPx || 0);
      const after = await session.callInPage(readTapResultInPage);
      const selectedCorrectly = tapCase.expectNoSelection ? !after.selectedGoalId : after.selectedGoalId === target.id;
      const movedPin = pinMoved(before.puck, after.puck);
      passed = passed && selectedCorrectly && !movedPin;
      outcomes.push((selectedCorrectly ? "OK" : "MISS") + (movedPin ? "+pin-moved" : ""));
    }
    console.log("  " + tapCase.label.padEnd(22) + outcomes.join(" "));
  }

  let closePair = null;
  for (const zoom of [17, 16.5, 16, 15.5, 15, 14.5, 14, 13.5, 13]) {
    await session.callInPage(setViewInPage, { zoom });
    const { targets } = await session.callInPage(readTapTargetsInPage);
    closePair = null;
    for (const first of targets) {
      for (const second of targets) {
        if (first.id >= second.id) continue;
        const distancePx = Math.hypot(first.x - second.x, first.y - second.y);
        if (distancePx >= 24 && distancePx <= 48 && (!closePair || distancePx < closePair.distancePx)) {
          closePair = { firstId: first.id, secondId: second.id, distancePx, zoom };
        }
      }
    }
    if (closePair) break;
  }
  if (closePair) {
    for (const [fraction, expectedId] of [[0.35, closePair.firstId], [0.65, closePair.secondId]]) {
      const centered = await session.callInPage(centerOnPairInPage, closePair);
      const { targets } = await session.callInPage(readTapTargetsInPage);
      const first = targets.find((target) => target.id === closePair.firstId);
      const second = targets.find((target) => target.id === closePair.secondId);
      if (!first || !second) {
        passed = false;
        console.log("  close pair: a POI dot is not rendered after selecting its neighbour (rendered: " + centered.renderedTargetIds.join(", ") + ")  FAIL");
        break;
      }
      await tapAt(session, first.x + (second.x - first.x) * fraction, first.y + (second.y - first.y) * fraction);
      const after = await session.callInPage(readTapResultInPage);
      const selectedNearest = after.selectedGoalId === expectedId;
      passed = passed && selectedNearest;
      console.log(
        "  close pair " + closePair.distancePx.toFixed(0) + " px apart (zoom " + closePair.zoom + "), tap at " +
          Math.round(fraction * 100) + "%: " + (selectedNearest ? "OK nearest" : "FAIL got " + (after.selectedGoalId || "nothing")),
      );
    }
  } else {
    console.log("  close pair: no two POIs 24–48 px apart at any tested zoom (skipped)");
  }

  const before = await session.callInPage(readTapTargetsInPage);
  let emptySpot = null;
  for (let y = 200; y <= 620 && !emptySpot; y += 30) {
    for (let x = 60; x <= 330 && !emptySpot; x += 30) {
      if (before.targets.every((target) => Math.hypot(target.x - x, target.y - y) > 60)) emptySpot = { x, y };
    }
  }
  if (emptySpot) {
    await tapAt(session, emptySpot.x, emptySpot.y);
    const after = await session.callInPage(readTapResultInPage);
    const movedPin = pinMoved(before.puck, after.puck);
    const expectedMove = locationMode === "manual_unlocked";
    const emptyTapPassed = !after.selectedGoalId && movedPin === expectedMove;
    passed = passed && emptyTapPassed;
    console.log(
      "  tap on empty map: destination " + (after.selectedGoalId || "none") + ", user pin " +
        (movedPin ? "moved" : "unchanged") + (emptyTapPassed ? "  OK" : "  FAIL"),
    );
  }
  return passed;
}

/* ---------------------------------------- runner ---------------------------------------- */

async function openSession(options) {
  let firefoxProcess = null;
  let bidiUrl = options.bidi;
  if (!bidiUrl) {
    const profileDirectory = mkdtempSync(join(tmpdir(), "trailgraph-touch-"));
    writeFileSync(join(profileDirectory, "user.js"), 'user_pref("ui.primaryPointerCapabilities", 1);\n');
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
  return { session, firefoxProcess };
}

async function loadApp(session, options, locationMode) {
  await session.send("browsingContext.navigate", { context: session.context, url: options.url, wait: "none" });
  for (let attempt = 0; attempt < 20; attempt += 1) {
    await delay(1000);
    try {
      if ((await session.callInPage(waitForAppInPage)).ready) break;
    } catch (error) {
      if (attempt === 19) throw error;
    }
  }
  return session.callInPage(prepareMapInPage, { mapId: options.mapId, locationMode });
}

async function main() {
  const options = parseOptions(process.argv.slice(2));
  if (!options.mapId) throw new Error("--map-id is required (a saved map with an image and POIs)");
  const tolerancePx = Number(options.tolerance);
  const { session, firefoxProcess } = await openSession(options);
  let passed = true;
  try {
    const prepared = await loadApp(session, options, "live_gps");
    if (prepared.clickTolerance < 8) console.log("warning: the browser reports a fine pointer; tap checks use clickTolerance " + prepared.clickTolerance);
    console.log("Mid-gesture alignment (" + prepared.pois + " POIs):");
    passed = (await checkMidGestureAlignment(session, tolerancePx)) && passed;
    for (const locationMode of ["live_gps", "manual_unlocked"]) {
      const state = await loadApp(session, options, locationMode);
      console.log("POI taps, " + state.locationMode + " mode:");
      passed = (await checkPoiTaps(session, state.locationMode)) && passed;
    }
  } finally {
    try {
      await session.send("session.end", {});
    } catch {
      /* browser already closing */
    }
    session.socket.close();
    if (firefoxProcess) firefoxProcess.kill();
  }
  console.log(passed ? "PASS" : "FAIL");
  process.exitCode = passed ? 0 : 1;
}

main().catch((error) => {
  console.error(error.message || error);
  process.exitCode = 2;
});
