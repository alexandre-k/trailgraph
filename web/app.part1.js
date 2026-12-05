/**
 * TrailGraph frontend (Leaflet).
 *
 * Responsibilities:
 *  - Main map: scenarios (park/ski/forest/subway/scan), route + network layers
 *  - Transpose Map modal: photo upload, pin calibration, GPS paste, scan API
 *  - Offline: sample-graph.json when /api/* is unreachable
 *
 * API base override: window.TG_API or localStorage.tg_api
 *
 * Loaded as app.part1.js + app.part2.js + app.part3.js (sequential classic scripts).
 */

const byId = (id) => document.getElementById(id);
const $ = byId;
const SCENARIO_STARTS = {
  park: [35.66905, 139.6985],
  ski: [36.698, 137.833],
  forest: [35.787, 139.0295],
  subway: [35.68925, 139.7001],
  scan: null,
};
const EDGE_TYPE_COLORS = {
  PATH_TO: "#D9531E",
  LIFT_TO: "#3B82F6",
  SKI_RUN: "#10B981",
  EXIT_TO: "#F27D52",
};
const PATH_KIND_COLORS = {
  road: "#94a3b8",
  trail: "#a78bfa",
  walkway: "#94a3b8",
  path: "#94a3b8",
  rail: "#64748b",
  ski_run: "#10B981",
  lift: "#3B82F6",
  exit: "#F27D52",
};
let activeScenario = "park",
  userPosition = SCENARIO_STARTS.park.slice(),
  liveGpsEnabled = false,
  geoWatchId = null,
  routeLayer = null;
let manualPositionSet = false;
let isOffline = false;
let cachedSampleGraph = null,
  lastScanResult = null,
  preferredGoalKind = null;
const API_BASE = window.TG_API || localStorage.tg_api || "";

// --- Leaflet map & base layers ---
const map = L.map("map", { zoomControl: false }).setView(userPosition, 17);
const satLayer = L.tileLayer(
  "https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}",
  { maxZoom: 19, attribution: "Esri World Imagery" },
);
const streetLayer = L.tileLayer(
  "https://{s}.basemaps.cartocdn.com/rastertiles/voyager/{z}/{x}/{y}.png",
  { maxZoom: 19, attribution: "&copy; OpenStreetMap &copy; CARTO" },
);
map.createPane("photo");
map.getPane("photo").style.zIndex = 250;
let photoOverlay = null,
  mapViewMode = "map",
  photoOpacity = 0.85;
function applyView() {
  [
    [satLayer, "sat"],
    [streetLayer, "map"],
  ].forEach(([tileLayer, mode]) =>
    mapViewMode === mode ? tileLayer.addTo(map) : tileLayer.remove(),
  );
  document
    .querySelectorAll("#view-switch button")
    .forEach((button) =>
      button.classList.toggle("on", button.dataset.view === mapViewMode),
    );
  if (photoOverlay) photoOverlay.setOpacity(photoOpacity);
}
document.querySelectorAll("#view-switch button").forEach((button) => {
  button.onclick = () => {
    mapViewMode = button.dataset.view;
    applyView();
  };
});
if ($("photo-opacity"))
  $("photo-opacity").oninput = (event) => {
    photoOpacity = event.target.value / 100;
    if ($("photo-opacity-val"))
      $("photo-opacity-val").textContent = event.target.value + "%";
    applyView();
  };
applyView();

const photoPinPixels = [null, null];
let activeSampleId = null,
  freePickEnabled = false,
  photoPinToggle = 0,
  mapPinToggle = 0,
  calibrationMap = null,
  calibrationMarkers = null;
const calibrationImage = $("calib-photo-img");
const readNumberField = (id) => {
  const element = $(id);
  return element ? parseFloat(element.value) : NaN;
};
const readGpsPin = (pinNumber) => {
  const coords = [
    readNumberField(`a${pinNumber}lat`),
    readNumberField(`a${pinNumber}lon`),
  ];
  return coords.every(isFinite) ? coords : null;
};

function restoreCalibrationState() {
  const saved = loadCalibrationState();
  if (!saved || !saved.dataUrl) return;
  if (saved.a1 && $("a1lat")) {
    $("a1lat").value = saved.a1[0];
    $("a1lon").value = saved.a1[1];
  }
  if (saved.a2 && $("a2lat")) {
    $("a2lat").value = saved.a2[0];
    $("a2lon").value = saved.a2[1];
  }
  if (saved.mpp && $("mpp")) $("mpp").value = saved.mpp;
  if (calibrationImage) {
    calibrationImage.onload = () => {
      if (saved.rawPins) {
        photoPinPixels[0] = saved.rawPins[0];
        photoPinPixels[1] = saved.rawPins[1];
        drawPhotoPins();
      }
    };
    calibrationImage.style.display = "block";
    calibrationImage.src = saved.dataUrl;
    if ($("photo-status")) {
      $("photo-status").textContent = "restored image";
      $("photo-status").classList.add("ok");
    }
  }
  if (saved.p1 && saved.g1 && saved.p2 && saved.g2) {
    showPhotoOverlay(
      saved.dataUrl,
      saved.w,
      saved.h,
      saved.p1,
      saved.g1,
      saved.p2,
      saved.g2,
    );
    SCENARIO_STARTS.scan = saved.g1;
    if ($("tab-scan")) $("tab-scan").style.display = "";
    activeScenario = "scan";
    setTimeout(() => {
      isOffline = false;
      loadRoute();
    }, 50);
  }
}

const puck = L.marker(userPosition, {
  icon: L.divIcon({
    className: "",
    html: '<div class="puck" title="You Are Here"></div>',
    iconSize: [16, 16],
  }),
  zIndexOffset: 1000,
}).addTo(map);

async function fetchJson(path, fetchOptions = {}) {
  try {
    const httpResponse = await fetch(API_BASE + path, {
      ...fetchOptions,
      signal: AbortSignal.timeout(fetchOptions.timeout || 15000),
    });
    if (!(httpResponse.headers.get("content-type") || "").includes("json"))
      return null;
    isOffline = false;
    return { ok: httpResponse.ok, json: await httpResponse.json() };
  } catch (error) {
    return null;
  }
}
const postJson = (path, body, timeout) =>
  fetchJson(path, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
    timeout,
  });

function complexMultiply(left, right) {
  return [
    left[0] * right[0] - left[1] * right[1],
    left[0] * right[1] + left[1] * right[0],
  ];
}
function complexDivide(numerator, denominator) {
  const denom =
    denominator[0] * denominator[0] + denominator[1] * denominator[1];
  return [
    (numerator[0] * denominator[0] + numerator[1] * denominator[1]) / denom,
    (numerator[1] * denominator[0] - numerator[0] * denominator[1]) / denom,
  ];
}
function createAffineTransform(pixel1, gps1, pixel2, gps2) {
  const cosLatitude = Math.cos(
    ((gps1[0] + gps2[0]) / 2) * (Math.PI / 180),
  );
  const complexPixel1 = [pixel1[0], -pixel1[1]];
  const complexPixel2 = [pixel2[0], -pixel2[1]];
  const complexGps1 = [gps1[1] * cosLatitude, gps1[0]];
  const complexGps2 = [gps2[1] * cosLatitude, gps2[0]];
  const scale = complexDivide(
    [complexGps2[0] - complexGps1[0], complexGps2[1] - complexGps1[1]],
    [complexPixel2[0] - complexPixel1[0], complexPixel2[1] - complexPixel1[1]],
  );
  const scaledOrigin = complexMultiply(scale, complexPixel1);
  const translation = [
    complexGps1[0] - scaledOrigin[0],
    complexGps1[1] - scaledOrigin[1],
  ];
  return (pixel) => {
    const mapped = complexMultiply(scale, [pixel[0], -pixel[1]]);
    return [
      mapped[1] + translation[1],
      (mapped[0] + translation[0]) / cosLatitude,
    ];
  };
}

function showPhotoOverlay(
  dataUrl,
  width,
  height,
  pixel1,
  gps1,
  pixel2,
  gps2,
) {
  if (photoOverlay) {
    map.removeLayer(photoOverlay);
    photoOverlay = null;
  }
  const toGps = createAffineTransform(pixel1, gps1, pixel2, gps2);
  const topLeft = toGps([0, 0]);
  const topRight = toGps([width, 0]);
  const bottomLeft = toGps([0, height]);
  photoOverlay = L.imageOverlay
    .rotated(dataUrl, topLeft, topRight, bottomLeft, {
      opacity: photoOpacity,
      pane: "photo",
    })
    .addTo(map);
  map.fitBounds(
    L.latLngBounds([topLeft, topRight, bottomLeft, toGps([width, height])]),
  );
}

function loadCalibrationState() {
  try {
    return JSON.parse(localStorage.getItem("tg_calib") || "null");
  } catch (error) {
    return null;
  }
}
function saveCalibrationState(state) {
  try {
    localStorage.setItem("tg_calib", JSON.stringify(state));
  } catch (error) {}
}

let selectedGoalId = "";
let selectedStartId = "";

async function loadRoute() {
  if ($("map-chip-text"))
    $("map-chip-text").textContent =
      activeScenario + (isOffline ? " · offline" : "");
  const stepFree = $("chk-step-free") && $("chk-step-free").checked;
  const fromParam = selectedStartId
    ? `&from=${encodeURIComponent(selectedStartId)}`
    : "";
  const toParam = selectedGoalId
    ? `&to=${encodeURIComponent(selectedGoalId)}`
    : "";
  const query = `/api/route?scenario=${encodeURIComponent(activeScenario)}&lat=${userPosition[0]}&lon=${userPosition[1]}${stepFree ? "&step_free=1" : ""}${fromParam}${toParam}`;
  let routeResponse = await fetchJson(query);
  if (!routeResponse) {
    isOffline = true;
    if (!cachedSampleGraph) {
      try {
        cachedSampleGraph = await fetch("sample-graph.json").then((response) =>
          response.json(),
        );
      } catch (error) {
        cachedSampleGraph = null;
      }
    }
    if (cachedSampleGraph) {
      const sample =
        cachedSampleGraph[activeScenario] ||
        cachedSampleGraph.park ||
        cachedSampleGraph;
      routeResponse = { ok: true, json: sample };
    } else {
      routeResponse = {
        ok: false,
        json: { error: "server unreachable — is cargo run active?" },
      };
    }
  }
  const routeJson = routeResponse.json;
  if (!routeResponse.ok) {
    if ($("status"))
      $("status").textContent =
        (routeJson && routeJson.error) || "route failed";
    return;
  }
  if (routeLayer) {
    map.removeLayer(routeLayer);
    routeLayer = null;
  }
  routeLayer = L.layerGroup().addTo(map);
  const activeStartNodeId = routeJson.start_id || null;
  (routeJson.network || []).forEach((edge) => {
    const latlngs = (edge.polyline || []).map((pair) => [pair[0], pair[1]]);
    if (latlngs.length < 2) return;
    const color =
      edge.color ||
      EDGE_TYPE_COLORS[edge.type] ||
      PATH_KIND_COLORS[edge.kind] ||
      "#94a3b8";
    L.polyline(latlngs, { color, weight: 4, opacity: 0.75 }).addTo(routeLayer);
  });
  (routeJson.edges || []).forEach((edge) => {
    const latlngs = (edge.polyline || []).map((pair) => [pair[0], pair[1]]);
    if (latlngs.length < 2) return;
    L.polyline(latlngs, { color: "#F59E0B", weight: 6, opacity: 0.95 }).addTo(
      routeLayer,
    );
  });
  (routeJson.nodes || []).forEach((node) => {
    if (node.id === "user") return;
    const isStart =
      node.id === activeStartNodeId || node.id === selectedStartId;
    const marker = L.circleMarker([node.lat, node.lon], {
      radius: node.goal || isStart ? 8 : 5,
      color: node.goal ? "#EF4444" : isStart ? "#10B981" : "#0EA5E9",
      fillColor: node.goal ? "#FCA5A5" : isStart ? "#6EE7B7" : "#7DD3FC",
      fillOpacity: 0.9,
      weight: 2,
    }).addTo(routeLayer);
    marker.bindPopup(
      (node.name || node.id) + (node.goal ? " (goal)" : ""),
    );
    marker.on("click", () => {
      selectedGoalId = node.id;
      loadRoute();
    });
  });
  puck.setLatLng(userPosition);
  if ($("status")) {
    $("status").textContent =
      (routeJson.total_m != null ? routeJson.total_m + " m" : "") +
      (routeJson.snap_m != null ? " · snap " + routeJson.snap_m + " m" : "");
  }
  if (routeJson.cypher && $("cypher-out"))
    $("cypher-out").textContent = routeJson.cypher;
}

window._setStart = (id) => {
  selectedStartId = id;
  loadRoute();
};
window._setGoal = (id) => {
  selectedGoalId = id;
  loadRoute();
};
