function setUserPosition(position) { userPosition = position; puck.setLatLng(position); syncPin1(); }
function selectScenario(scenarioId) {
  activeScenario = scenarioId;
  selectedStartId = '';
  selectedGoalId = '';
  document.querySelectorAll('[data-scenario]').forEach((button) => button.classList.toggle('on', button.dataset.scenario === scenarioId));
  const start = SCENARIO_STARTS[scenarioId];
  if (start) {
    manualPositionSet = false;
    setUserPosition(start.slice());
    map.setView(start, 16);
  }
  loadRoute();
}
document.querySelectorAll('[data-scenario]').forEach((button) => {
  button.onclick = () => selectScenario(button.dataset.scenario);
});

function setLiveGps(enabled) {
  liveGpsEnabled = enabled;
  if ($('btn-live')) $('btn-live').textContent = 'Live GPS: ' + (enabled ? 'on' : 'off');
  if ($('btn-device-gps')) {
    $('btn-device-gps').textContent = 'Use Device GPS: ' + (enabled ? 'on' : 'off');
    $('btn-device-gps').classList.toggle('on', enabled);
  }
  if (enabled) {
    if (!navigator.geolocation) return;
    geoWatchId = navigator.geolocation.watchPosition(
      (pos) => {
        setUserPosition([pos.coords.latitude, pos.coords.longitude]);
        loadRoute();
      },
      () => {},
      { enableHighAccuracy: true, maximumAge: 5000 }
    );
  } else if (geoWatchId != null) {
    navigator.geolocation.clearWatch(geoWatchId);
    geoWatchId = null;
  }
}
if ($('btn-live')) $('btn-live').onclick = () => setLiveGps(!liveGpsEnabled);
if ($('btn-device-gps')) $('btn-device-gps').onclick = () => setLiveGps(!liveGpsEnabled);

function applyHeaderGps() {
  const lat = readNumberField('hdr-lat');
  const lon = readNumberField('hdr-lon');
  if (!isFinite(lat) || !isFinite(lon)) return;
  setLiveGps(false); manualPositionSet = true; selectedStartId = '';
  setUserPosition([lat, lon]);
  loadRoute();
}
if ($('btn-gps-apply')) $('btn-gps-apply').onclick = applyHeaderGps;

async function refreshCredits() {
  const creditsResponse = await fetchJson('/api/billing/credits');
  if ($('scans-left')) $('scans-left').textContent = creditsResponse ? creditsResponse.json.credits : '∞';
}
if ($('btn-top-up')) $('btn-top-up').onclick = async () => { await postJson('/api/billing/topup', { credits: 5 }); refreshCredits(); };

if ($('chk-step-free')) $('chk-step-free').onchange = () => loadRoute();
if ($('btn-mobile-recenter')) $('btn-mobile-recenter').onclick = () => {
  map.setView(userPosition, Math.max(map.getZoom(), 16));
};
if ($('btn-toggle-cypher')) $('btn-toggle-cypher').onclick = () => {
  const panel = $('cypher-panel');
  if (panel) panel.classList.toggle('open');
};

function openTransposeModal() {
  const modal = $('modal');
  if (modal) modal.classList.add('open');
  initCalibrationMap();
}
function closeTransposeModal() {
  const modal = $('modal');
  if (modal) modal.classList.remove('open');
}
if ($('btn-map-photo')) $('btn-map-photo').onclick = openTransposeModal;
if ($('btn-close-modal')) $('btn-close-modal').onclick = closeTransposeModal;

if ($('btn-free-pick')) $('btn-free-pick').onclick = () => {
  freePickEnabled = !freePickEnabled;
  $('btn-free-pick').textContent = 'Free-Pick: ' + (freePickEnabled ? 'on' : 'off');
};

function initCalibrationMap() {
  if (calibrationMap) return;
  const el = $('calib-map');
  if (!el) return;
  calibrationMap = L.map(el, { zoomControl: true }).setView(userPosition, 16);
  L.tileLayer('https://{s}.basemaps.cartocdn.com/rastertiles/voyager/{z}/{x}/{y}.png', { maxZoom: 19 }).addTo(calibrationMap);
  calibrationMarkers = L.layerGroup().addTo(calibrationMap);
  calibrationMap.on('click', (event) => {
    const pinNumber = (mapPinToggle % 2) + 1;
    mapPinToggle += 1;
    if ($(`a${pinNumber}lat`)) $(`a${pinNumber}lat`).value = event.latlng.lat.toFixed(6);
    if ($(`a${pinNumber}lon`)) $(`a${pinNumber}lon`).value = event.latlng.lng.toFixed(6);
    redrawCalibrationMarkers();
  });
  setTimeout(() => calibrationMap.invalidateSize(), 200);
}

function redrawCalibrationMarkers() {
  if (!calibrationMarkers) return;
  calibrationMarkers.clearLayers();
  for (let pinNumber = 1; pinNumber <= 2; pinNumber++) {
    const gps = readGpsPin(pinNumber);
    if (!gps) continue;
    L.circleMarker(gps, {
      radius: 8,
      color: pinNumber === 1 ? '#10B981' : '#06B6D4',
      fillColor: pinNumber === 1 ? '#6EE7B7' : '#67E8F9',
      fillOpacity: 0.9,
      weight: 2,
    }).addTo(calibrationMarkers).bindTooltip('Pin ' + pinNumber);
  }
}

function syncPin1() {
  if ($('a1lat') && $('a1lon') && !manualPositionSet) {
    // keep pin1 in sync with live user when appropriate
  }
}

function drawPhotoPins() {
  const canvas = $('photo-pins');
  if (!canvas || !calibrationImage) return;
  const context = canvas.getContext('2d');
  canvas.width = calibrationImage.clientWidth || calibrationImage.naturalWidth;
  canvas.height = calibrationImage.clientHeight || calibrationImage.naturalHeight;
  context.clearRect(0, 0, canvas.width, canvas.height);
  photoPinPixels.forEach((pixel, index) => {
    if (!pixel) return;
    const scaleX = canvas.width / calibrationImage.naturalWidth;
    const scaleY = canvas.height / calibrationImage.naturalHeight;
    const x = pixel[0] * scaleX;
    const y = pixel[1] * scaleY;
    context.beginPath();
    context.arc(x, y, 8, 0, Math.PI * 2);
    context.fillStyle = index === 0 ? '#10B981' : '#06B6D4';
    context.fill();
    context.strokeStyle = '#fff';
    context.lineWidth = 2;
    context.stroke();
  });
}

if (calibrationImage) {
  calibrationImage.onclick = (event) => {
    if (!calibrationImage.naturalWidth) return;
    const rect = calibrationImage.getBoundingClientRect();
    const scaleX = calibrationImage.naturalWidth / rect.width;
    const scaleY = calibrationImage.naturalHeight / rect.height;
    const x = (event.clientX - rect.left) * scaleX;
    const y = (event.clientY - rect.top) * scaleY;
    const pinIndex = photoPinToggle % 2;
    photoPinToggle += 1;
    photoPinPixels[pinIndex] = [x, y];
    drawPhotoPins();
  };
}

const setScanMessage = (text) => { if ($('scan-msg')) $('scan-msg').textContent = text; };
