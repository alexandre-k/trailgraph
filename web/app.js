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

const $ = (id) => document.getElementById(id);
const START = { park: [35.66905, 139.6985], ski: [36.698, 137.833], forest: [35.787, 139.0295], subway: [35.68925, 139.7001], scan: null };
const COLORS = { PATH_TO: '#D9531E', LIFT_TO: '#3B82F6', SKI_RUN: '#10B981', EXIT_TO: '#F27D52' };
const KIND_COLORS = { road: '#94a3b8', trail: '#a78bfa', walkway: '#94a3b8', path: '#94a3b8', rail: '#64748b', ski_run: '#10B981', lift: '#3B82F6', exit: '#F27D52' };
let scn = 'park', pos = START.park.slice(), live = false, watch = null, layer = null;
let manual = false;
let offline = false;
let SAMPLE = null, lastScan = null, goalPref = null;
const API = window.TG_API || localStorage.tg_api || '';

// --- Leaflet map & base layers ---
const map = L.map('map', { zoomControl: false }).setView(pos, 17);
const satLayer = L.tileLayer('https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}', { maxZoom: 19, attribution: 'Esri World Imagery' });
const streetLayer = L.tileLayer('https://{s}.basemaps.cartocdn.com/rastertiles/voyager/{z}/{x}/{y}.png', { maxZoom: 19, attribution: '&copy; OpenStreetMap &copy; CARTO' });
map.createPane('photo'); map.getPane('photo').style.zIndex = 250;
let photoOverlay = null, viewMode = 'map', photoOpacity = 0.85;
function applyView() {
  [[satLayer, 'sat'], [streetLayer, 'map']].forEach(([l, m]) => (viewMode === m ? l.addTo(map) : l.remove()));
  document.querySelectorAll('#view-switch button').forEach((b) => b.classList.toggle('on', b.dataset.view === viewMode));
  if (photoOverlay) photoOverlay.setOpacity(photoOpacity);
}
document.querySelectorAll('#view-switch button').forEach((b) => (b.onclick = () => { viewMode = b.dataset.view; applyView(); }));
if ($('photo-opacity')) $('photo-opacity').oninput = (e) => { photoOpacity = e.target.value / 100; if ($('photo-opacity-val')) $('photo-opacity-val').textContent = e.target.value + '%'; applyView(); };
function showPhoto(dataUrl, w, h, p1, g1, p2, g2) {
  window._lastPhoto = { dataUrl, w, h, p1, g1, p2, g2 };
  if (photoOverlay) { photoOverlay.remove(); photoOverlay = null; }
  const f = affine(p1, g1, p2, g2);
  const tl = f([0, 0]), tr = f([w, 0]), bl = f([0, h]);
  if (L.ImageOverlay.Rotated) photoOverlay = L.imageOverlay.rotated(dataUrl, L.latLng(tl), L.latLng(tr), L.latLng(bl), { opacity: photoOpacity, pane: 'photo' });
  else photoOverlay = L.imageOverlay(dataUrl, L.latLngBounds(bl, tr), { opacity: photoOpacity, pane: 'photo' });
  photoOverlay.addTo(map);
  viewMode = 'photo';
  applyView();
}
const SAVED_SCAN_KEY = 'tg_saved_scan_v1';
function saveCalibState(state) {
  try { localStorage.setItem(SAVED_SCAN_KEY, JSON.stringify(state)); } catch (e) {}
}
function loadCalibState() {
  try { return JSON.parse(localStorage.getItem(SAVED_SCAN_KEY) || 'null'); } catch { return null; }
}
function restoreCalibState() {
  const s = loadCalibState();
  if (!s || !s.dataUrl) return;
  if (s.a1 && $('a1lat')) { $('a1lat').value = s.a1[0]; $('a1lon').value = s.a1[1]; }
  if (s.a2 && $('a2lat')) { $('a2lat').value = s.a2[0]; $('a2lon').value = s.a2[1]; }
  if (s.mpp && $('mpp')) $('mpp').value = s.mpp;
  if (img) {
    img.onload = () => { if (s.rawPins) { pins[0] = s.rawPins[0]; pins[1] = s.rawPins[1]; drawPins(); } };
    img.style.display = 'block';
    img.src = s.dataUrl;
    if ($('photo-status')) { $('photo-status').textContent = 'restored image'; $('photo-status').classList.add('ok'); }
  }
  if (s.p1 && s.g1 && s.p2 && s.g2) {
    showPhoto(s.dataUrl, s.w, s.h, s.p1, s.g1, s.p2, s.g2);
    START.scan = s.g1;
    if ($('tab-scan')) $('tab-scan').style.display = '';
    scn = 'scan';
    setTimeout(() => { offline = false; loadRoute(); }, 50);
  }
}
const puck = L.marker(pos, { icon: L.divIcon({ className: '', html: '<div class="puck" title="You Are Here"></div>', iconSize: [16, 16] }), zIndexOffset: 1000 }).addTo(map);

// --- HTTP helpers ---
async function api(path, opts = {}) {
  try {
    const r = await fetch(API + path, { ...opts, signal: AbortSignal.timeout(opts.timeout || 15000) });
    if (!(r.headers.get('content-type') || '').includes('json')) return null;
    offline = false;
    return { ok: r.ok, j: await r.json() };
  } catch (e) { return null; }
}
const post = (path, body, timeout) => api(path, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body), timeout });
async function sample() { return SAMPLE || (SAMPLE = await (await fetch('sample-graph.json')).json()); }

const hav = (a, b) => { const r = Math.PI / 180, dp = (b[0] - a[0]) * r, dl = (b[1] - a[1]) * r; const h = Math.sin(dp / 2) ** 2 + Math.cos(a[0] * r) * Math.cos(b[0] * r) * Math.sin(dl / 2) ** 2; return 12742000 * Math.asin(Math.sqrt(h)); };
const cm = (a, b) => [a[0] * b[0] - a[1] * b[1], a[0] * b[1] + a[1] * b[0]];
const cd = (x, y) => { const d = y[0] * y[0] + y[1] * y[1]; return [(x[0] * y[0] + x[1] * y[1]) / d, (x[1] * y[0] - x[0] * y[1]) / d]; };
function affine(p1, g1, p2, g2) {
  const k = Math.cos(((g1[0] + g2[0]) / 2) * Math.PI / 180), z1 = [p1[0], -p1[1]], z2 = [p2[0], -p2[1]], w1 = [g1[1] * k, g1[0]], w2 = [g2[1] * k, g2[0]];
  const a = cd([w2[0] - w1[0], w2[1] - w1[1]], [z2[0] - z1[0], z2[1] - z1[1]]), az = cm(a, z1), b = [w1[0] - az[0], w1[1] - az[1]];
  return (p) => { const w = cm(a, [p[0], -p[1]]); return [w[1] + b[1], (w[0] + b[0]) / k]; };
}

let selectedGoalId = '';
let selectedStartId = '';

// --- Routing UI ---
async function loadRoute() {
  const startLabel = selectedStartId || 'You (GPS)';
  if ($('map-chip-text')) $('map-chip-text').textContent = scn.toUpperCase() + ' · Start: ' + startLabel + ' · ' + pos[0].toFixed(5) + ', ' + pos[1].toFixed(5) + (offline ? ' · OFFLINE' : '');
  const fromParam = selectedStartId ? `&from=${encodeURIComponent(selectedStartId)}` : '';
  const toParam = selectedGoalId ? `&to=${encodeURIComponent(selectedGoalId)}` : '';
  let r = await api(`/api/route?scenario=${scn}&lat=${pos[0]}&lon=${pos[1]}${scn === 'scan' && goalPref === 'elevator' ? '&step_free=1' : ''}${fromParam}${toParam}`, { timeout: 20000 });
  if (!r) {
    offline = true;
    if ($('map-chip-text')) $('map-chip-text').textContent += ' · OFFLINE';
    r = { ok: false, j: { error: 'server unreachable — is cargo run active?' } };
  }
  const j = r.j;
  if (layer) layer.remove();
  if (!r.ok) { if ($('route-list')) $('route-list').textContent = j.error || 'route failed'; return; }
  layer = L.layerGroup().addTo(map);

  if (j.network && j.network.length) {
    j.network.forEach((e) => {
      const col = (e.color && e.color !== 'null') ? e.color : (COLORS[e.type] || KIND_COLORS[e.type] || '#64748b');
      const dash = (e.type === 'SKI_RUN' || e.type === 'LIFT_TO') ? null : '5 4';
      if (e.polyline && e.polyline.length >= 2) L.polyline(e.polyline, { color: col, weight: 2.5, opacity: 0.45, dashArray: dash }).addTo(layer);
    });
  }
  (j.edges || []).forEach((e) => {
    const col = (e.color && e.color !== 'null') ? e.color : (COLORS[e.type] || '#fff');
    if (e.polyline && e.polyline.length >= 2) L.polyline(e.polyline, { color: col, weight: 6, opacity: 0.95 }).addTo(layer);
  });

  const activeGoalId = j.nodes?.[j.nodes.length - 1]?.id;
  const activeStartId = j.nodes?.[0]?.id;
  const poiList = (j.all_nodes && j.all_nodes.length ? j.all_nodes : (j.nodes || []).filter((n) => n.label !== 'UserLocation'))
    .filter((n) => !n.hidden && n.kind !== 'junction');

  poiList.forEach((n) => {
    if (n.lat == null || n.lon == null) return;
    const isDest = n.id === activeGoalId;
    const isStart = n.id === activeStartId || n.id === selectedStartId;
    const m = L.circleMarker([n.lat, n.lon], {
      radius: isDest || isStart ? 9 : 7, color: '#fff', weight: 2,
      fillColor: isDest ? '#10B981' : (isStart ? '#3B82F6' : '#EF4444'), fillOpacity: 0.95,
    }).addTo(layer);
    m.bindTooltip(`${n.name}${isDest ? ' [DESTINATION]' : isStart ? ' [START]' : ''}`, { permanent: true, direction: 'top', offset: [0, -6] });
    m.bindPopup(`<b>${n.name}</b><br><span class="muted">${n.kind || ''}</span><br>` +
      `<button style="margin:4px 4px 0 0" onclick="window._setStart('${n.id}')">Set as Start</button>` +
      `<button style="margin:4px 0 0 0" onclick="window._setGoal('${n.id}')">Route here</button>`);
  });

  if (!photoOverlay && poiList.length) {
    map.fitBounds(L.latLngBounds(poiList.map(n => [n.lat, n.lon]).concat([pos])), { padding: [50, 50], maxZoom: 18 });
  }

  if (j.nodes && j.nodes.length >= 2 && j.edges && j.edges.length) {
    if ($('route-title')) $('route-title').textContent = `${j.nodes[0].name} → ${j.nodes[j.nodes.length - 1].name}`;
    if ($('route-stat')) $('route-stat').textContent = `${j.total_m} m · snapped ${Math.round(j.snap_m || 0)} m`;
    if ($('route-list')) $('route-list').innerHTML = j.edges.map((e, i) => `<div><span class="tag" style="color:${COLORS[e.type] || '#fff'}">${e.type}</span> ${j.nodes[i]?.name || '?'} → ${j.nodes[i + 1]?.name || '?'}
      <span class="stat">${e.dist_m} m · ${e.difficulty} · ${e.source}</span></div>`).join('');
  } else {
    const nCount = poiList.length;
    const eCount = (j.network || []).length;
    if ($('route-title')) $('route-title').textContent = nCount ? 'Network loaded (pick Start / Destination)' : 'No nodes yet';
    if ($('route-stat')) $('route-stat').textContent = `${nCount} POIs · ${eCount} edges`;
    if ($('route-list')) $('route-list').innerHTML = nCount ? '<div class="muted">Tap a POI → Route here</div>' : '<div class="muted">Scan a map photo first</div>';
  }
  if ($('cypher-code')) $('cypher-code').textContent = j.cypher_executed || j.cypher || '';
}
window._setStart = (id) => { selectedStartId = id; loadRoute(); };
window._setGoal = (id) => { selectedGoalId = id; loadRoute(); };
function setPos(p) { pos = p; puck.setLatLng(p); syncPin1(); }
function selectScn(s) {
  scn = s; selectedStartId = ''; selectedGoalId = ''; offline = false;
  document.querySelectorAll('#scenario-tabs button').forEach((b) => b.classList.toggle('on', b.dataset.scn === s));
  if (START[s] && !manual && !live) setPos(START[s].slice());
  loadRoute();
}
document.querySelectorAll('#scenario-tabs button').forEach((b) => (b.onclick = () => selectScn(b.dataset.scn)));
if ($('btn-mobile-recenter')) $('btn-mobile-recenter').onclick = () => { if (START[scn] && !live) { manual = false; setPos(START[scn].slice()); } map.setView(pos, 17); loadRoute(); };
if ($('btn-toggle-cypher')) $('btn-toggle-cypher').onclick = () => { const b = $('cypher-body'); if (b) { b.hidden = !b.hidden; if ($('cypher-chevron')) $('cypher-chevron').textContent = b.hidden ? '▸' : '▾'; } };

// --- GPS parsing (paste-anything) ---
function parseGps(t) {
  if (!t || typeof t !== 'string') return null;
  const s = t.trim();
  let m = s.match(/@(-?\d+\.?\d*),\s*(-?\d+\.?\d*)/);
  if (m) return clamp(parseFloat(m[1]), parseFloat(m[2]));
  m = s.match(/[?&]q=(-?\d+\.?\d*),\s*(-?\d+\.?\d*)/);
  if (m) return clamp(parseFloat(m[1]), parseFloat(m[2]));
  m = s.match(/#map=\d+\/(-?\d+\.?\d*)\/(-?\d+\.?\d*)/);
  if (m) return clamp(parseFloat(m[1]), parseFloat(m[2]));
  m = s.match(/geo:(-?\d+\.?\d*),\s*(-?\d+\.?\d*)/i);
  if (m) return clamp(parseFloat(m[1]), parseFloat(m[2]));
  const parts = [...s.matchAll(/(-?\d+(?:\.\d+)?)\s*°?\s*([NSEWnsew])?/g)];
  if (parts.length >= 2) {
    let v = parts.slice(0, 2).map((x) => ({ n: parseFloat(x[1]), h: (x[2] || '').toUpperCase() }));
    if (v[0].h === 'E' || v[0].h === 'W' || v[1].h === 'N' || v[1].h === 'S') v.reverse();
    const f = (x) => (x.h === 'S' || x.h === 'W' ? -Math.abs(x.n) : x.n);
    return clamp(f(v[0]), f(v[1]));
  }
  return null;
  function clamp(lat, lon) { return (Math.abs(lat) <= 90 && Math.abs(lon) <= 180) ? [lat, lon] : null; }
}
function setDevice(on) {
  live = on;
  if ($('btn-live')) $('btn-live').textContent = 'Live GPS: ' + (on ? 'on' : 'off');
  if ($('btn-device-gps')) { $('btn-device-gps').textContent = 'Use Device GPS: ' + (on ? 'on' : 'off'); $('btn-device-gps').classList.toggle('on', on); }
  if (on && navigator.geolocation) {
    manual = false; selectedStartId = '';
    watch = navigator.geolocation.watchPosition((g) => { setPos([g.coords.latitude, g.coords.longitude]); loadRoute(); }, () => {}, { enableHighAccuracy: true });
  } else if (watch !== null) { navigator.geolocation.clearWatch(watch); watch = null; }
}
if ($('btn-live')) $('btn-live').onclick = () => setDevice(!live);
if ($('btn-device-gps')) $('btn-device-gps').onclick = () => setDevice(!live);
function applyGps() {
  if (!$('gps-in')) return;
  const p = parseGps($('gps-in').value);
  $('gps-in').style.borderColor = p ? '' : 'var(--red)';
  if (!p) return;
  setDevice(false); manual = true; selectedStartId = ''; setPos(p); map.setView(p, 18); loadRoute();
}
if ($('btn-gps-apply')) $('btn-gps-apply').onclick = applyGps;
if ($('gps-in')) $('gps-in').onkeydown = (e) => { if (e.key === 'Enter') applyGps(); };

async function credits() {
  const r = await api('/api/billing/credits');
  if ($('scans-left')) $('scans-left').textContent = r ? r.j.credits : '∞';
}
if ($('btn-top-up')) $('btn-top-up').onclick = async () => { await post('/api/billing/topup', { credits: 5 }); credits(); };

// --- Transpose Map modal (calibration + scan) ---
const pins = [null, null];
let sampleId = null, free = false, pk = 0, mk = 0, calMap = null, calLayer = null;
const img = $('calib-photo-img');
const gv = (id) => { const el = $(id); return el ? parseFloat(el.value) : NaN; };
const gpsPin = (i) => { const a = [gv(`a${i}lat`), gv(`a${i}lon`)]; return a.every(isFinite) ? a : null; };

/** Write hidden a{i}lat/lon fields and visible pin{i}-coords box. */
function writePinFields(i, lat, lon) {
  if ($(`a${i}lat`)) { $(`a${i}lat`).value = Number(lat).toFixed(6); $($(  - Continuing with remaining functions for the readability refactor of the TrailGraph frontend. The previous rewrite was truncated mid-function, so I'm completing the file with the rest of the calibration, scanning, and boot logic.  

  ```javascript
  if ($(`a${i}lat`)) { $(`a${i}lat`).value = Number(lat).toFixed(6); $(`a${i}lon`).value = Number(lon).toFixed(6); }
  const box = $(`pin${i}-coords`);
  if (box) box.value = `${Number(lat).toFixed(6)}, ${Number(lon).toFixed(6)}`;
}
function syncPin1() {
  if (!free) {
    writePinFields(1, pos[0], pos[1]);
    drawCalMap();
  }
}
function applyCoordBox(i) {
  const box = $(`pin${i}-coords`);
  if (!box) return;
  const p = parseGps(box.value);
  box.style.borderColor = p ? '' : 'var(--red)';
  if (p) { writePinFields(i, p[0], p[1]); drawCalMap(); }
}
function hint() {
  if ($('calib-hint')) $('calib-hint').textContent = free
    ? 'Free-Pick: tap photo + satellite for both pins'
    : 'On-site: Pin 1 = your GPS. Tap photo for Pin 2, map for Pin 2 GPS';
}
function drawCalMap() {
  if (!calMap) return;
  if (calLayer) calLayer.remove();
  calLayer = L.layerGroup().addTo(calMap);
  [1, 2].forEach((i) => {
    const g = gpsPin(i);
    if (g) L.circleMarker(g, {
      radius: 8, color: '#fff', weight: 2,
      fillColor: i === 1 ? '#10B981' : '#06B6D4', fillOpacity: 1,
    }).bindTooltip(i === 1 ? '[YOU]' : '[TARGET]', { permanent: true }).addTo(calLayer);
  });
}
function openModal() {
  if (!$('modal')) return;
  $('modal').classList.add('open');
  if (!isFinite(gv('a2lat')) && $('a2lat')) {
    writePinFields(2, pos[0] + 0.0012, pos[1] + 0.0015);
  }
  if (!free) syncPin1();
  if (!calMap && $('calib-map')) {
    calMap = L.map('calib-map').setView(pos, 18);
    L.tileLayer('https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}', { maxZoom: 19 }).addTo(calMap);
    calMap.on('click', (e) => {
      const i = free ? (!gpsPin(1) ? 1 : mk++ % 2 ? 1 : 2) : 2;
      writePinFields(i, e.latlng.lat, e.latlng.lng);
      drawCalMap();
    });
  }
  setTimeout(() => { if (calMap) { calMap.invalidateSize(); calMap.setView(pos, 18); drawCalMap(); } }, 50);
  hint();
}
if ($('btn-map-photo')) $('btn-map-photo').onclick = openModal;
if ($('btn-close-modal')) $('btn-close-modal').onclick = () => $('modal').classList.remove('open');
if ($('btn-free-pick')) $('btn-free-pick').onclick = () => {
  free = !free;
  $('btn-free-pick').textContent = 'Free-Pick: ' + (free ? 'on' : 'off');
  ['a1lat', 'a1lon'].forEach((id) => { if ($(id)) $(id).disabled = !free; });
  if (!free) syncPin1();
  hint();
};
function drawPins() {
  document.querySelectorAll('.cpin').forEach((e) => e.remove());
  if (!img || !img.naturalWidth) return;
  pins.forEach((p, i) => {
    if (!p) return;
    const d = document.createElement('div');
    d.className = 'cpin';
    d.textContent = i + 1;
    d.style.background = i ? '#06B6D4' : '#10B981';
    d.style.left = (p[0] / img.naturalWidth) * img.clientWidth + 'px';
    d.style.top = (p[1] / img.naturalHeight) * img.clientHeight + 'px';
    if ($('calib-wrap')) $('calib-wrap').appendChild(d);
  });
}
if (img) img.addEventListener('click', (ev) => {
  const r = img.getBoundingClientRect();
  const p = [((ev.clientX - r.left) / r.width) * img.naturalWidth, ((ev.clientY - r.top) / r.height) * img.naturalHeight];
  const i = !pins[0] ? 0 : !pins[1] ? 1 : free ? pk++ % 2 : 1;
  pins[i] = p;
  drawPins();
});

const msg = (t) => { if ($('scan-msg')) $('scan-msg').textContent = t; };

// --- Run VLM scan ---
async function runScan(quick) {
  if (!img || !img.src || !img.naturalWidth) { msg('pick an image first'); return; }
  applyCoordBox(1);
  applyCoordBox(2);
  const mpp = gv('mpp'), g1 = gpsPin(1), g2 = gpsPin(2), S = Math.min(1, 1024 / img.naturalWidth);
  const sc = (p) => p && [p[0] * S, p[1] * S];
  if (!g1) { msg('Pin 1 GPS missing'); return; }
  if (!quick && !(pins[0] && (pins[1] || mpp > 0))) { msg('set Pin 1 and Pin 2 on the photo'); return; }
  const c = document.createElement('canvas');
  c.width = Math.round(img.naturalWidth * S);
  c.height = Math.round(img.naturalHeight * S);
  c.getContext('2d').drawImage(img, 0, 0, c.width, c.height);
  const body = {
    image_base64: c.toDataURL('image/jpeg', 0.85),
    anchor1_px: sc(pins[0]) || undefined,
    anchor1_gps: g1,
    anchor2_px: pins[1] && g2 ? sc(pins[1]) : undefined,
    anchor2_gps: pins[1] && g2 ? g2 : undefined,
    scale_m_per_px: mpp > 0 ? mpp / S : undefined,
    goal: goalPref || undefined,
    api_key: $('api-key')?.value,
    img_w: c.width,
    img_h: c.height,
    sample: sampleId,
  };
  if ($('transpose-label')) $('transpose-label').textContent = 'Scanning…';
  msg('scanning… VLM may take 30–120s');
  const t0 = Date.now();
  const tick = setInterval(() => msg(`scanning… VLM working (${Math.round((Date.now() - t0) / 1000)}s)`), 1000);
  let r;
  try { r = await post('/api/scan-map', body, 180000); }
  finally { clearInterval(tick); }
  if (!r) { msg('server unreachable'); if ($('transpose-label')) $('transpose-label').textContent = 'Transpose Map'; return; }
  offline = false;
  const j = r.j;
  if (!r.ok) { msg(j.error || 'scan failed'); if ($('transpose-label')) $('transpose-label').textContent = 'Transpose Map'; credits(); return; }
  if (j.needs_pin2) { msg('現在地 found — set Pin 2, then Transpose Map'); if ($('transpose-label')) $('transpose-label').textContent = 'Transpose Map'; credits(); return; }
  msg(`engine=${j.engine} · ${j.landmarks} landmarks · ${j.junctions || 0} junctions · ${j.paths} paths`);
  if ($('cypher-code')) $('cypher-code').textContent = (j.cypher_diff || []).join('\n');
  credits();
  selectedGoalId = ''; selectedStartId = ''; offline = false; lastScan = null;
  placePhoto(body, j.anchor1_px || body.anchor1_px);
  pins[0] = pins[1] = null;
  drawPins();
  if (calLayer) calLayer.clearLayers();
  if ($('transpose-label')) $('transpose-label').textContent = 'Transposed';
  $('modal').classList.remove('open');
  START.scan = body.anchor1_gps;
  if ($('tab-scan')) $('tab-scan').style.display = '';
  scn = 'scan';
  document.querySelectorAll('#scenario-tabs button').forEach((b) => b.classList.toggle('on', b.dataset.scn === 'scan'));
  setTimeout(() => { offline = false; loadRoute(); }, 200);
}
function placePhoto(body, p1) {
  let p2 = body.anchor2_px, g2 = body.anchor2_gps;
  if (!p2) {
    p2 = [p1[0] + 100, p1[1]];
    g2 = [body.anchor1_gps[0], body.anchor1_gps[1] + (100 * (body.scale_m_per_px || 1)) / (111320 * Math.cos(body.anchor1_gps[0] * Math.PI / 180))];
  }
  showPhoto(body.image_base64, body.img_w, body.img_h, p1, body.anchor1_gps, p2, g2);
  saveCalibState({ dataUrl: body.image_base64, w: body.img_w, h: body.img_h, p1, g1: body.anchor1_gps, p2, g2, body });
}
if ($('btn-scan-board')) $('btn-scan-board').onclick = () => runScan(false);

// --- Photo input ---
function setPhotoFile(f) {
  if (!f || !img) return;
  sampleId = null;
  pins[0] = pins[1] = null;
  drawPins();
  img.style.display = 'block';
  img.onload = () => {
    drawPins();
    if ($('photo-status')) {
      $('photo-status').textContent = f.name || 'image loaded';
      $('photo-status').classList.add('ok');
    }
  };
  img.src = URL.createObjectURL(f);
}
if ($('file-in')) $('file-in').onchange = (e) => { const f = e.target.files[0]; if (f) setPhotoFile(f); e.target.value = ''; };
if ($('cam-in')) $('cam-in').onchange = (e) => { const f = e.target.files[0]; if (f) setPhotoFile(f); e.target.value = ''; };

[1, 2].forEach((i) => {
  const box = $(`pin${i}-coords`);
  if (box) {
    box.addEventListener('change', () => applyCoordBox(i));
    box.addEventListener('keydown', (e) => { if (e.key === 'Enter') applyCoordBox(i); });
  }
  const btn = $(`btn-paste-${i}`);
  if (btn) btn.onclick = async () => {
    try {
      const text = await navigator.clipboard.readText();
      if ($(`pin${i}-coords`)) $(`pin${i}-coords`).value = text.trim();
      applyCoordBox(i);
    } catch (err) {
      msg('clipboard blocked — paste into the field');
    }
  };
});

if ($('btn-reset')) $('btn-reset').onclick = () => {
  pins[0] = pins[1] = null;
  drawPins();
  if (img) { img.removeAttribute('src'); img.style.display = 'none'; }
  if ($('photo-status')) { $('photo-status').textContent = 'No image yet'; $('photo-status').classList.remove('ok'); }
  ['pin1-coords', 'pin2-coords', 'a1lat', 'a1lon', 'a2lat', 'a2lon'].forEach((id) => { if ($(id)) $(id).value = ''; });
  if ($('transpose-label')) $('transpose-label').textContent = 'Transpose Map';
  if ($('scan-msg')) $('scan-msg').textContent = '';
  if (calLayer) calLayer.clearLayers();
  syncPin1();
};

// --- Demo samples ---
async function loadSample(which) {
  sampleId = which;
  pins[0] = pins[1] = null;
  drawPins();
  const url = which === 'trail' ? 'samples/trail-map.svg' : 'samples/park-map.svg';
  try {
    const res = await fetch(url);
    const blob = await res.blob();
    const f = new File([blob], which + '-map.svg', { type: blob.type || 'image/svg+xml' });
    setPhotoFile(f);
    msg('sample loaded — set pins / GPS, then Transpose Map');
  } catch (e) {
    msg('sample not found: ' + url);
  }
}
if ($('sample-park')) $('sample-park').onclick = () => loadSample('park');
if ($('sample-trail')) $('sample-trail').onclick = () => loadSample('trail');
if ($('btn-elevator')) $('btn-elevator').onclick = () => { goalPref = 'elevator'; msg('goal: elevator'); };
if ($('btn-car-exit')) $('btn-car-exit').onclick = () => { goalPref = 'exit'; msg('goal: exit'); };

['a1lat', 'a1lon'].forEach((id) => { if ($(id)) $(id).disabled = true; });

// --- Boot ---
loadRoute().then(() => { credits(); restoreCalibState(); });
applyView();
