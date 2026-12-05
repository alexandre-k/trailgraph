/**
 * TrailGraph frontend (Leaflet).
 *
 * Responsibilities:
 *  - Main map: scenarios (park/ski/forest/subway/scan), route + network layers
 *  - Transpose Map modal: photo upload, pin calibration, GPS paste, scan API
 *  - Offline: sample-graph.json when /api/* is unreachable
 *
 * API base override: window.TG_API or localStorage.tg_api
 */

const byId = (id) => document.getElementById(id);
const $ = byId;
const SCENARIO_STARTS = { park: [35.66905, 139.6985], ski: [36.698, 137.833], forest: [35.787, 139.0295], subway: [35.68925, 139.7001], scan: null };
const EDGE_TYPE_COLORS = { PATH_TO: '#D9531E', LIFT_TO: '#3B82F6', SKI_RUN: '#10B981', EXIT_TO: '#F27D52' };
const PATH_KIND_COLORS = { road: '#94a3b8', trail: '#a78bfa', walkway: '#94a3b8', path: '#94a3b8', rail: '#64748b', ski_run: '#10B981', lift: '#3B82F6', exit: '#F27D52' };
let activeScenario = 'park', userPosition = SCENARIO_STARTS.park.slice(), liveGpsEnabled = false, geoWatchId = null, routeLayer = null;
let manualPositionSet = false;
let isOffline = false;
let cachedSampleGraph = null, lastScanResult = null, preferredGoalKind = null;
const API_BASE = window.TG_API || localStorage.tg_api || '';

// --- Leaflet map & base layers ---
const map = L.map('map', { zoomControl: false }).setView(userPosition, 17);
const satLayer = L.tileLayer('https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}', { maxZoom: 19, attribution: 'Esri World Imagery' });
const streetLayer = L.tileLayer('https://{s}.basemaps.cartocdn.com/rastertiles/voyager/{z}/{x}/{y}.png', { maxZoom: 19, attribution: '&copy; OpenStreetMap &copy; CARTO' });
map.createPane('photo'); map.getPane('photo').style.zIndex = 250;
let photoOverlay = null, mapViewMode = 'map', photoOpacity = 0.85;
function applyView() {
  [[satLayer, 'sat'], [streetLayer, 'map']].forEach(([tileLayer, mode]) => (mapViewMode === mode ? tileLayer.addTo(map) : tileLayer.remove()));
  document.querySelectorAll('#view-switch button').forEach((button) => button.classList.toggle('on', button.dataset.view === mapViewMode));
  if (photoOverlay) photoOverlay.setOpacity(photoOpacity);
}
document.querySelectorAll('#view-switch button').forEach((button) => { button.onclick = () => { mapViewMode = button.dataset.view; applyView(); }; });
if ($('photo-opacity')) $('photo-opacity').oninput = (event) => { photoOpacity = event.target.value / 100; if ($('photo-opacity-val')) $('photo-opacity-val').textContent = event.target.value + '%'; applyView(); };

function showPhotoOverlay(dataUrl, imageWidth, imageHeight, anchorPixel1, anchorGps1, anchorPixel2, anchorGps2) {
  window._lastPhoto = { dataUrl, w: imageWidth, h: imageHeight, p1: anchorPixel1, g1: anchorGps1, p2: anchorPixel2, g2: anchorGps2 };
  if (photoOverlay) { photoOverlay.remove(); photoOverlay = null; }
  const transform = createAffineTransform(anchorPixel1, anchorGps1, anchorPixel2, anchorGps2);
  const topLeft = transform([0, 0]);
  const topRight = transform([imageWidth, 0]);
  const bottomLeft = transform([0, imageHeight]);
  if (L.ImageOverlay.Rotated) {
    photoOverlay = L.imageOverlay.rotated(dataUrl, L.latLng(topLeft), L.latLng(topRight), L.latLng(bottomLeft), { opacity: photoOpacity, pane: 'photo' });
  } else {
    photoOverlay = L.imageOverlay(dataUrl, L.latLngBounds(bottomLeft, topRight), { opacity: photoOpacity, pane: 'photo' });
  }
  photoOverlay.addTo(map);
  mapViewMode = 'photo';
  applyView();
}

const SAVED_SCAN_STORAGE_KEY = 'tg_saved_scan_v1';
function saveCalibrationState(state) {
  try { localStorage.setItem(SAVED_SCAN_STORAGE_KEY, JSON.stringify(state)); } catch (error) {}
}
function loadCalibrationState() {
  try { return JSON.parse(localStorage.getItem(SAVED_SCAN_STORAGE_KEY) || 'null'); } catch { return null; }
}

const photoPinPixels = [null, null];
let activeSampleId = null, freePickEnabled = false, photoPinToggle = 0, mapPinToggle = 0, calibrationMap = null, calibrationMarkers = null;
const calibrationImage = $('calib-photo-img');
const readNumberField = (id) => { const el = $(id); return el ? parseFloat(el.value) : NaN; };
const readGpsPin = (pinNumber) => {
  const coords = [readNumberField(`a${pinNumber}lat`), readNumberField(`a${pinNumber}lon`)];
  return coords.every(isFinite) ? coords : null;
};

function restoreCalibrationState() {
  const saved = loadCalibrationState();
  if (!saved || !saved.dataUrl) return;
  if (saved.a1 && $('a1lat')) { $('a1lat').value = saved.a1[0]; $('a1lon').value = saved.a1[1]; }
  if (saved.a2 && $('a2lat')) { $('a2lat').value = saved.a2[0]; $('a2lon').value = saved.a2[1]; }
  if (saved.mpp && $('mpp')) $('mpp').value = saved.mpp;
  if (calibrationImage) {
    calibrationImage.onload = () => {
      if (saved.rawPins) {
        photoPinPixels[0] = saved.rawPins[0];
        photoPinPixels[1] = saved.rawPins[1];
        drawPhotoPins();
      }
    };
    calibrationImage.style.display = 'block';
    calibrationImage.src = saved.dataUrl;
    if ($('photo-status')) {
      $('photo-status').textContent = 'restored image';
      $('photo-status').classList.add('ok');
    }
  }
  if (saved.p1 && saved.g1 && saved.p2 && saved.g2) {
    showPhotoOverlay(saved.dataUrl, saved.w, saved.h, saved.p1, saved.g1, saved.p2, saved.g2);
    SCENARIO_STARTS.scan = saved.g1;
    if ($('tab-scan')) $('tab-scan').style.display = '';
    activeScenario = 'scan';
    setTimeout(() => { isOffline = false; loadRoute(); }, 50);
  }
}

const puck = L.marker(userPosition, { icon: L.divIcon({ className: '', html: '<div class="puck" title="You Are Here"></div>', iconSize: [16, 16] }), zIndexOffset: 1000 }).addTo(map);

async function fetchJson(path, fetchOptions = {}) {
  try {
    const httpResponse = await fetch(API_BASE + path, {
      ...fetchOptions,
      signal: AbortSignal.timeout(fetchOptions.timeout || 15000),
    });
    if (!(httpResponse.headers.get('content-type') || '').includes('json')) return null;
    isOffline = false;
    return { ok: httpResponse.ok, j: await httpResponse.json() };
  } catch (error) {
    return null;
  }
}
const postJson = (path, body, timeout) => fetchJson(path, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body), timeout });

function complexMultiply(a, b) { return [a[0] * b[0] - a[1] * b[1], a[0] * b[1] + a[1] * b[0]]; }
function complexDivide(x, y) {
  const denom = y[0] * y[0] + y[1] * y[1];
  return [(x[0] * y[0] + x[1] * y[1]) / denom, (x[1] * y[0] - x[0] * y[1]) / denom];
}
function createAffineTransform(pixel1, gps1, pixel2, gps2) {
  const cosLatitude = Math.cos(((gps1[0] + gps2[0]) / 2) * Math.PI / 180);
  const complexPixel1 = [pixel1[0], -pixel1[1]];
  const complexPixel2 = [pixel2[0], -pixel2[1]];
  const complexGps1 = [gps1[1] * cosLatitude, gps1[0]];
  const complexGps2 = [gps2[1] * cosLatitude, gps2[0]];
  const scale = complexDivide(
    [complexGps2[0] - complexGps1[0], complexGps2[1] - complexGps1[1]],
    [complexPixel2[0] - complexPixel1[0], complexPixel2[1] - complexPixel1[1]]
  );
  const scaledOrigin = complexMultiply(scale, complexPixel1);
  const translation = [complexGps1[0] - scaledOrigin[0], complexGps1[1] - scaledOrigin[1]];
  return (pixel) => {
    const mapped = complexMultiply(scale, [pixel[0], -pixel[1]]);
    return [mapped[1] + translation[1], (mapped[0] + translation[0]) / cosLatitude];
  };
}

let selectedGoalId = '';
let selectedStartId = '';

async function loadRoute() {
  const startLabel = selectedStartId || 'You (GPS)';
  if ($('map-chip-text')) {
    $('map-chip-text').textContent = activeScenario.toUpperCase() + ' · Start: ' + startLabel + ' · ' + userPosition[0].toFixed(5) + ', ' + userPosition[1].toFixed(5) + (isOffline ? ' · OFFLINE' : '');
  }
  const fromParam = selectedStartId ? `&from=${encodeURIComponent(selectedStartId)}` : '';
  const toParam = selectedGoalId ? `&to=${encodeURIComponent(selectedGoalId)}` : '';
  let routeResponse = await fetchJson(`/api/route?scenario=${activeScenario}&lat=${userPosition[0]}&lon=${userPosition[1]}${activeScenario === 'scan' && preferredGoalKind === 'elevator' ? '&step_free=1' : ''}${fromParam}${toParam}`, { timeout: 20000 });
  if (!routeResponse) {
    isOffline = true;
    if ($('map-chip-text')) $('map-chip-text').textContent += ' · OFFLINE';
    routeResponse = { ok: false, j: { error: 'server unreachable — is cargo run active?' } };
  }
  const routeJson = routeResponse.j;
  if (routeLayer) routeLayer.remove();
  if (!routeResponse.ok) { if ($('route-list')) $('route-list').textContent = routeJson.error || 'route failed'; return; }
  routeLayer = L.layerGroup().addTo(map);

  if (routeJson.network && routeJson.network.length) {
    routeJson.network.forEach((edge) => {
      const color = (edge.color && edge.color !== 'null') ? edge.color : (EDGE_TYPE_COLORS[edge.type] || PATH_KIND_COLORS[edge.type] || '#64748b');
      const dashArray = (edge.type === 'SKI_RUN' || edge.type === 'LIFT_TO') ? null : '5 4';
      if (edge.polyline && edge.polyline.length >= 2) {
        L.polyline(edge.polyline, { color, weight: 2.5, opacity: 0.45, dashArray }).addTo(routeLayer);
      }
    });
  }
  (routeJson.edges || []).forEach((edge) => {
    const color = (edge.color && edge.color !== 'null') ? edge.color : (EDGE_TYPE_COLORS[edge.type] || '#fff');
    if (edge.polyline && edge.polyline.length >= 2) {
      L.polyline(edge.polyline, { color, weight: 6, opacity: 0.95 }).addTo(routeLayer);
    }
  });

  const activeGoalNodeId = routeJson.nodes?.[routeJson.nodes.length - 1]?.id;
  const activeStartNodeId = routeJson.nodes?.[0]?.id;
  const poiList = (routeJson.all_nodes && routeJson.all_nodes.length ? routeJson.all_nodes : (routeJson.nodes || []).filter((node) => node.label !== 'UserLocation'))
    .filter((node) => !node.hidden && node.kind !== 'junction');

  poiList.forEach((node) => {
    if (node.lat == null || node.lon == null) return;
    const isDestination = node.id === activeGoalNodeId;
    const isStart = node.id === activeStartNodeId || node.id === selectedStartId;
    const marker = L.circleMarker([node.lat, node.lon], {
      radius: isDestination || isStart ? 9 : 7, color: '#fff', weight: 2,
      fillColor: isDestination ? '#10B981' : (isStart ? '#3B82F6' : '#EF4444'), fillOpacity: 0.95,
    }).addTo(routeLayer);
    marker.bindTooltip(`${node.name}${isDestination ? ' [DESTINATION]' : isStart ? ' [START]' : ''}`, { permanent: true, direction: 'top', offset: [0, -6] });
    marker.bindPopup(`<b>${node.name}</b><br><span class="muted">${node.kind || ''}</span><br>` +
      `<button style="margin:4px 4px 0 0" onclick="window._setStart('${node.id}')">Set as Start</button>` +
      `<button style="margin:4px 0 0 0" onclick="window._setGoal('${node.id}')">Route here</button>`);
  });

  if (!photoOverlay && poiList.length) {
    map.fitBounds(L.latLngBounds(poiList.map((node) => [node.lat, node.lon]).concat([userPosition])), { padding: [50, 50], maxZoom: 18 });
  }

  if (routeJson.nodes && routeJson.nodes.length >= 2 && routeJson.edges && routeJson.edges.length) {
    if ($('route-title')) $('route-title').textContent = `${routeJson.nodes[0].name} → ${routeJson.nodes[routeJson.nodes.length - 1].name}`;
    if ($('route-stat')) $('route-stat').textContent = `${routeJson.total_m} m · snapped ${Math.round(routeJson.snap_m || 0)} m`;
    if ($('route-list')) {
      $('route-list').innerHTML = routeJson.edges.map((edge, index) =>
        `<div><span class="tag" style="color:${EDGE_TYPE_COLORS[edge.type] || '#fff'}">${edge.type}</span> ${routeJson.nodes[index]?.name || '?'} → ${routeJson.nodes[index + 1]?.name || '?'}
      <span class="stat">${edge.dist_m} m · ${edge.difficulty} · ${edge.source}</span></div>`).join('');
    }
  } else {
    const poiCount = poiList.length;
    const edgeCount = (routeJson.network || []).length;
    if ($('route-title')) $('route-title').textContent = poiCount ? 'Network loaded (pick Start / Destination)' : 'No nodes yet';
    if ($('route-stat')) $('route-stat').textContent = `${poiCount} POIs · ${edgeCount} edges`;
    if ($('route-list')) $('route-list').innerHTML = poiCount ? '<div class="muted">Tap a POI → Route here</div>' : '<div class="muted">Scan a map photo first</div>';
  }
  if ($('cypher-code')) $('cypher-code').textContent = routeJson.cypher_executed || routeJson.cypher || '';
}
window._setStart = (id) => { selectedStartId = id; loadRoute(); };
window._setGoal = (id) => { selectedGoalId = id; loadRoute(); };

function setUserPosition(position) { userPosition = position; puck.setLatLng(position); syncPin1(); }
function selectScenario(scenarioId) {
  activeScenario = scenarioId;
  selectedStartId = '';
  selectedGoalId = '';
  isOffline = false;
  document.querySelectorAll('#scenario-tabs button').forEach((button) => {
    button.classList.toggle('on', button.dataset.scn === scenarioId);
  });
  if (SCENARIO_STARTS[scenarioId] && !manualPositionSet && !liveGpsEnabled) {
    setUserPosition(SCENARIO_STARTS[scenarioId].slice());
  }
  loadRoute();
}
document.querySelectorAll('#scenario-tabs button').forEach((button) => { button.onclick = () => selectScenario(button.dataset.scn); });
if ($('btn-mobile-recenter')) $('btn-mobile-recenter').onclick = () => {
  if (SCENARIO_STARTS[activeScenario] && !liveGpsEnabled) { manualPositionSet = false; setUserPosition(SCENARIO_STARTS[activeScenario].slice()); }
  map.setView(userPosition, 17); loadRoute();
};
if ($('btn-toggle-cypher')) $('btn-toggle-cypher').onclick = () => {
  const body = $('cypher-body');
  if (body) { body.hidden = !body.hidden; if ($('cypher-chevron')) $('cypher-chevron').textContent = body.hidden ? '▸' : '▾'; }
};

function parseCoordinateText(text) {
  if (!text || typeof text !== 'string') return null;
  const trimmed = text.trim();
  let match = trimmed.match(/@(-?\d+\.?\d*),\s*(-?\d+\.?\d*)/);
  if (match) return clampLatLon(parseFloat(match[1]), parseFloat(match[2]));
  match = trimmed.match(/[?&]q=(-?\d+\.?\d*),\s*(-?\d+\.?\d*)/);
  if (match) return clampLatLon(parseFloat(match[1]), parseFloat(match[2]));
  match = trimmed.match(/#map=\d+\/(-?\d+\.?\d*)\/(-?\d+\.?\d*)/);
  if (match) return clampLatLon(parseFloat(match[1]), parseFloat(match[2]));
  match = trimmed.match(/geo:(-?\d+\.?\d*),\s*(-?\d+\.?\d*)/i);
  if (match) return clampLatLon(parseFloat(match[1]), parseFloat(match[2]));
  const parts = [...trimmed.matchAll(/(-?\d+(?:\.\d+)?)\s*°?\s*([NSEWnsew])?/g)];
  if (parts.length >= 2) {
    let values = parts.slice(0, 2).map((part) => ({ number: parseFloat(part[1]), hemisphere: (part[2] || '').toUpperCase() }));
    if (values[0].hemisphere === 'E' || values[0].hemisphere === 'W' || values[1].hemisphere === 'N' || values[1].hemisphere === 'S') values.reverse();
    const signed = (value) => (value.hemisphere === 'S' || value.hemisphere === 'W' ? -Math.abs(value.number) : value.number);
    return clampLatLon(signed(values[0]), signed(values[1]));
  }
  return null;
  function clampLatLon(latitude, longitude) {
    return (Math.abs(latitude) <= 90 && Math.abs(longitude) <= 180) ? [latitude, longitude] : null;
  }
}
function setLiveGps(enabled) {
  liveGpsEnabled = enabled;
  if ($('btn-live')) $('btn-live').textContent = 'Live GPS: ' + (enabled ? 'on' : 'off');
  if ($('btn-device-gps')) {
    $('btn-device-gps').textContent = 'Use Device GPS: ' + (enabled ? 'on' : 'off');
    $('btn-device-gps').classList.toggle('on', enabled);
  }
  if (enabled && navigator.geolocation) {
    manualPositionSet = false; selectedStartId = '';
    geoWatchId = navigator.geolocation.watchPosition(
      (position) => { setUserPosition([position.coords.latitude, position.coords.longitude]); loadRoute(); },
      () => {},
      { enableHighAccuracy: true }
    );
  } else if (geoWatchId !== null) {
    navigator.geolocation.clearWatch(geoWatchId);
    geoWatchId = null;
  }
}
if ($('btn-live')) $('btn-live').onclick = () => setLiveGps(!liveGpsEnabled);
if ($('btn-device-gps')) $('btn-device-gps').onclick = () => setLiveGps(!liveGpsEnabled);
function applyHeaderGps() {
  if (!$('gps-in')) return;
  const parsed = parseCoordinateText($('gps-in').value);
  $('gps-in').style.borderColor = parsed ? '' : 'var(--red)';
  if (!parsed) return;
  setLiveGps(false); manualPositionSet = true; selectedStartId = '';
  setUserPosition(parsed); map.setView(parsed, 18); loadRoute();
}
if ($('btn-gps-apply')) $('btn-gps-apply').onclick = applyHeaderGps;
if ($('gps-in')) $('gps-in').onkeydown = (event) => { if (event.key === 'Enter') applyHeaderGps(); };

async function refreshCredits() {
  const creditsResponse = await fetchJson('/api/billing/credits');
  if ($('scans-left')) $('scans-left').textContent = creditsResponse ? creditsResponse.j.credits : '∞';
}
if ($('btn-top-up')) $('btn-top-up').onclick = async () => { await postJson('/api/billing/topup', { credits: 5 }); refreshCredits(); };

function writePinFields(pinNumber, latitude, longitude) {
  if ($(`a${pinNumber}lat`)) {
    $(`a${pinNumber}lat`).value = Number(latitude).toFixed(6);
    $(`a${pinNumber}lon`).value = Number(longitude).toFixed(6);
  }
  const box = $(`pin${pinNumber}-coords`);
  if (box) box.value = `${Number(latitude).toFixed(6)}, ${Number(longitude).toFixed(6)}`;
}
function syncPin1() {
  if (!freePickEnabled) {
    writePinFields(1, userPosition[0], userPosition[1]);
    drawCalibrationMarkers();
  }
}
function applyCoordBox(pinNumber) {
  const box = $(`pin${pinNumber}-coords`);
  if (!box) return;
  const parsed = parseCoordinateText(box.value);
  box.style.borderColor = parsed ? '' : 'var(--red)';
  if (parsed) { writePinFields(pinNumber, parsed[0], parsed[1]); drawCalibrationMarkers(); }
}
function updateCalibrationHint() {
  if ($('calib-hint')) {
    $('calib-hint').textContent = freePickEnabled
      ? 'Free-Pick: tap photo + satellite for both pins'
      : 'On-site: Pin 1 = your GPS. Tap photo for Pin 2, map for Pin 2 GPS';
  }
}
function drawCalibrationMarkers() {
  if (!calibrationMap) return;
  if (calibrationMarkers) calibrationMarkers.remove();
  calibrationMarkers = L.layerGroup().addTo(calibrationMap);
  [1, 2].forEach((pinNumber) => {
    const gps = readGpsPin(pinNumber);
    if (gps) {
      L.circleMarker(gps, {
        radius: 8, color: '#fff', weight: 2,
        fillColor: pinNumber === 1 ? '#10B981' : '#06B6D4', fillOpacity: 1,
      }).bindTooltip(pinNumber === 1 ? '[YOU]' : '[TARGET]', { permanent: true }).addTo(calibrationMarkers);
    }
  });
}
function openTransposeModal() {
  if (!$('modal')) return;
  $('modal').classList.add('open');
  if (!isFinite(readNumberField('a2lat')) && $('a2lat')) {
    writePinFields(2, userPosition[0] + 0.0012, userPosition[1] + 0.0015);
  }
  if (!freePickEnabled) syncPin1();
  if (!calibrationMap && $('calib-map')) {
    calibrationMap = L.map('calib-map').setView(userPosition, 18);
    L.tileLayer('https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}', { maxZoom: 19 }).addTo(calibrationMap);
    calibrationMap.on('click', (event) => {
      const pinNumber = freePickEnabled ? (!readGpsPin(1) ? 1 : mapPinToggle++ % 2 ? 1 : 2) : 2;
      writePinFields(pinNumber, event.latlng.lat, event.latlng.lng);
      drawCalibrationMarkers();
    });
  }
  setTimeout(() => {
    if (calibrationMap) {
      calibrationMap.invalidateSize();
      calibrationMap.setView(userPosition, 18);
      drawCalibrationMarkers();
    }
  }, 50);
  updateCalibrationHint();
}
if ($('btn-map-photo')) $('btn-map-photo').onclick = openTransposeModal;
if ($('btn-close-modal')) $('btn-close-modal').onclick = () => $('modal').classList.remove('open');
if ($('btn-free-pick')) $('btn-free-pick').onclick = () => {
  freePickEnabled = !freePickEnabled;
  $('btn-free-pick').textContent = 'Free-Pick: ' + (freePickEnabled ? 'on' : 'off');
  ['a1lat', 'a1lon'].forEach((id) => { if ($(id)) $(id).disabled = !freePickEnabled; });
  if (!freePickEnabled) syncPin1();
  updateCalibrationHint();
};
function drawPhotoPins() {
  document.querySelectorAll('.cpin').forEach((element) => element.remove());
  if (!calibrationImage || !calibrationImage.naturalWidth) return;
  photoPinPixels.forEach((pixel, index) => {
    if (!pixel) return;
    const pin = document.createElement('div');
    pin.className = 'cpin';
    pin.textContent = index + 1;
    pin.style.background = index ? '#06B6D4' : '#10B981';
    pin.style.left = (pixel[0] / calibrationImage.naturalWidth) * calibrationImage.clientWidth + 'px';
    pin.style.top = (pixel[1] / calibrationImage.naturalHeight) * calibrationImage.clientHeight + 'px';
    if ($('calib-wrap')) $('calib-wrap').appendChild(pin);
  });
}
if (calibrationImage) calibrationImage.addEventListener('click', (event) => {
  const bounds = calibrationImage.getBoundingClientRect();
  const pixel = [
    ((event.clientX - bounds.left) / bounds.width) * calibrationImage.naturalWidth,
    ((event.clientY - bounds.top) / bounds.height) * calibrationImage.naturalHeight,
  ];
  const pinIndex = !photoPinPixels[0] ? 0 : !photoPinPixels[1] ? 1 : freePickEnabled ? photoPinToggle++ % 2 : 1;
  photoPinPixels[pinIndex] = pixel;
  drawPhotoPins();
});

const setScanMessage = (text) => { if ($('scan-msg')) $('scan-msg').textContent = text; };

async function runMapScan(quickMode) {
  if (!calibrationImage || !calibrationImage.src || !calibrationImage.naturalWidth) {
    setScanMessage('pick an image first');
    return;
  }
  applyCoordBox(1);
  applyCoordBox(2);
  const metersPerPixel = readNumberField('mpp');
  const anchorGps1 = readGpsPin(1);
  const anchorGps2 = readGpsPin(2);
  const imageScale = Math.min(1, 1024 / calibrationImage.naturalWidth);
  const scalePixel = (pixel) => pixel && [pixel[0] * imageScale, pixel[1] * imageScale];
  if (!anchorGps1) { setScanMessage('Pin 1 GPS missing'); return; }
  if (!quickMode && !(photoPinPixels[0] && (photoPinPixels[1] || metersPerPixel > 0))) {
    setScanMessage('set Pin 1 and Pin 2 on the photo');
    return;
  }
  const canvas = document.createElement('canvas');
  canvas.width = Math.round(calibrationImage.naturalWidth * imageScale);
  canvas.height = Math.round(calibrationImage.naturalHeight * imageScale);
  canvas.getContext('2d').drawImage(calibrationImage, 0, 0, canvas.width, canvas.height);
  const scanPayload = {
    image_base64: canvas.toDataURL('image/jpeg', 0.85),
    anchor1_px: scalePixel(photoPinPixels[0]) || undefined,
    anchor1_gps: anchorGps1,
    anchor2_px: photoPinPixels[1] && anchorGps2 ? scalePixel(photoPinPixels[1]) : undefined,
    anchor2_gps: photoPinPixels[1] && anchorGps2 ? anchorGps2 : undefined,
    scale_m_per_px: metersPerPixel > 0 ? metersPerPixel / imageScale : undefined,
    goal: preferredGoalKind || undefined,
    api_key: $('api-key')?.value,
    img_w: canvas.width,
    img_h: canvas.height,
    sample: activeSampleId,
  };
  if ($('transpose-label')) $('transpose-label').textContent = 'Scanning…';
  setScanMessage('scanning… VLM may take 30–120s');
  const startedAt = Date.now();
  const progressTimer = setInterval(() => setScanMessage(`scanning… VLM working (${Math.round((Date.now() - startedAt) / 1000)}s)`), 1000);
  let scanResponse;
  try { scanResponse = await postJson('/api/scan-map', scanPayload, 180000); }
  finally { clearInterval(progressTimer); }
  if (!scanResponse) {
    setScanMessage('server unreachable');
    if ($('transpose-label')) $('transpose-label').textContent = 'Transpose Map';
    return;
  }
  isOffline = false;
  const scanJson = scanResponse.j;
  if (!scanResponse.ok) {
    setScanMessage(scanJson.error || 'scan failed');
    if ($('transpose-label')) $('transpose-label').textContent = 'Transpose Map';
    refreshCredits();
    return;
  }
  if (scanJson.needs_pin2) {
    setScanMessage('現在地 found — set Pin 2, then Transpose Map');
    if ($('transpose-label')) $('transpose-label').textContent = 'Transpose Map';
    refreshCredits();
    return;
  }
  setScanMessage(`engine=${scanJson.engine} · ${scanJson.landmarks} landmarks · ${scanJson.junctions || 0} junctions · ${scanJson.paths} paths`);
  if ($('cypher-code')) $('cypher-code').textContent = (scanJson.cypher_diff || []).join('\n');
  refreshCredits();
  selectedGoalId = ''; selectedStartId = ''; isOffline = false; lastScanResult = null;
  placeScannedPhoto(scanPayload, scanJson.anchor1_px || scanPayload.anchor1_px);
  photoPinPixels[0] = photoPinPixels[1] = null;
  drawPhotoPins();
  if (calibrationMarkers) calibrationMarkers.clearLayers();
  if ($('transpose-label')) $('transpose-label').textContent = 'Transposed';
  $('modal').classList.remove('open');
  SCENARIO_STARTS.scan = scanPayload.anchor1_gps;
  if ($('tab-scan')) $('tab-scan').style.display = '';
  activeScenario = 'scan';
  document.querySelectorAll('#scenario-tabs button').forEach((button) => button.classList.toggle('on', button.dataset.scn === 'scan'));
  setTimeout(() => { isOffline = false; loadRoute(); }, 200);
}
function placeScannedPhoto(scanPayload, anchorPixel1) {
  let anchorPixel2 = scanPayload.anchor2_px;
  let anchorGps2 = scanPayload.anchor2_gps;
  if (!anchorPixel2) {
    anchorPixel2 = [anchorPixel1[0] + 100, anchorPixel1[1]];
    anchorGps2 = [scanPayload.anchor1_gps[0], scanPayload.anchor1_gps[1] + (100 * (scanPayload.scale_m_per_px || 1)) / (111320 * Math.cos(scanPayload.anchor1_gps[0] * Math.PI / 180))];
  }
  showPhotoOverlay(scanPayload.image_base64, scanPayload.img_w, scanPayload.img_h, anchorPixel1, scanPayload.anchor1_gps, anchorPixel2, anchorGps2);
  saveCalibrationState({
    dataUrl: scanPayload.image_base64,
    w: scanPayload.img_w,
    h: scanPayload.img_h,
    p1: anchorPixel1,
    g1: scanPayload.anchor1_gps,
    p2: anchorPixel2,
    g2: anchorGps2,
    body: scanPayload,
  });
}
if ($('btn-scan-board')) $('btn-scan-board').onclick = () => runMapScan(false);

function loadPhotoFile(file) {
  if (!file || !calibrationImage) return;
  activeSampleId = null;
  photoPinPixels[0] = photoPinPixels[1] = null;
  drawPhotoPins();
  calibrationImage.style.display = 'block';
  calibrationImage.onload = () => {
    drawPhotoPins();
    if ($('photo-status')) {
      $('photo-status').textContent = file.name || 'image loaded';
      $('photo-status').classList.add('ok');
    }
  };
  calibrationImage.src = URL.createObjectURL(file);
}
if ($('file-in')) $('file-in').onchange = (event) => { const file = event.target.files[0]; if (file) loadPhotoFile(file); event.target.value = ''; };
if ($('cam-in')) $('cam-in').onchange = (event) => { const file = event.target.files[0]; if (file) loadPhotoFile(file); event.target.value = ''; };

[1, 2].forEach((pinNumber) => {
  const box = $(`pin${pinNumber}-coords`);
  if (box) {
    box.addEventListener('change', () => applyCoordBox(pinNumber));
    box.addEventListener('keydown', (event) => { if (event.key === 'Enter') applyCoordBox(pinNumber); });
  }
  const pasteButton = $(`btn-paste-${pinNumber}`);
  if (pasteButton) pasteButton.onclick = async () => {
    try {
      const text = await navigator.clipboard.readText();
      if ($(`pin${pinNumber}-coords`)) $(`pin${pinNumber}-coords`).value = text.trim();
      applyCoordBox(pinNumber);
    } catch (error) {
      setScanMessage('clipboard blocked — paste into the field');
    }
  };
});

if ($('btn-reset')) $('btn-reset').onclick = () => {
  photoPinPixels[0] = photoPinPixels[1] = null;
  drawPhotoPins();
  if (calibrationImage) { calibrationImage.removeAttribute('src'); calibrationImage.style.display = 'none'; }
  if ($('photo-status')) { $('photo-status').textContent = 'No image yet'; $('photo-status').classList.remove('ok'); }
  ['pin1-coords', 'pin2-coords', 'a1lat', 'a1lon', 'a2lat', 'a2lon'].forEach((id) => { if ($(id)) $(id).value = ''; });
  if ($('transpose-label')) $('transpose-label').textContent = 'Transpose Map';
  if ($('scan-msg')) $('scan-msg').textContent = '';
  if (calibrationMarkers) calibrationMarkers.clearLayers();
  syncPin1();
};

async function loadDemoSample(which) {
  activeSampleId = which;
  photoPinPixels[0] = photoPinPixels[1] = null;
  drawPhotoPins();
  const url = which === 'trail' ? 'samples/trail-map.svg' : 'samples/park-map.svg';
  try {
    const response = await fetch(url);
    const blob = await response.blob();
    const file = new File([blob], which + '-map.svg', { type: blob.type || 'image/svg+xml' });
    loadPhotoFile(file);
    setScanMessage('sample loaded — set pins / GPS, then Transpose Map');
  } catch (error) {
    setScanMessage('sample not found: ' + url);
  }
}
if ($('sample-park')) $('sample-park').onclick = () => loadDemoSample('park');
if ($('sample-trail')) $('sample-trail').onclick = () => loadDemoSample('trail');
if ($('btn-elevator')) $('btn-elevator').onclick = () => { preferredGoalKind = 'elevator'; setScanMessage('goal: elevator'); };
if ($('btn-car-exit')) $('btn-car-exit').onclick = () => { preferredGoalKind = 'exit'; setScanMessage('goal: exit'); };

['a1lat', 'a1lon'].forEach((id) => { if ($(id)) $(id).disabled = true; });

// --- Boot ---
loadRoute().then(() => { refreshCredits(); restoreCalibrationState(); });
applyView();
