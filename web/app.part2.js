let selectedGoalId = '';
let selectedStartId = '';

async function loadRoute() {
  const startLabel = selectedStartId || 'You (GPS)';
  if ($('map-chip-text')) {
    $('map-chip-text').textContent = activeScenario + (isOffline ? ' · offline' : '');
  }
  const stepFree = $('chk-step-free') && $('chk-step-free').checked;
  const query = new URLSearchParams({
    scenario: activeScenario,
    lat: String(userPosition[0]),
    lon: String(userPosition[1]),
  });
  if (stepFree) query.set('step_free', '1');
  if (selectedGoalId) query.set('to', selectedGoalId);
  if (selectedStartId) query.set('from', selectedStartId);

  let routeResponse = await fetchJson('/api/route?' + query.toString());
  if (!routeResponse) {
    isOffline = true;
    if (!cachedSampleGraph) {
      try {
        const sample = await fetch('sample-graph.json').then((r) => r.json());
        cachedSampleGraph = sample;
      } catch (error) {
        cachedSampleGraph = null;
      }
    }
    if (cachedSampleGraph) {
      routeResponse = { ok: true, json: cachedSampleGraph[activeScenario] || cachedSampleGraph.park || cachedSampleGraph };
    } else {
      routeResponse = { ok: false, json: { error: 'server unreachable — is cargo run active?' } };
    }
  }
  const routeJson = routeResponse.json;
  if (!routeResponse.ok) {
    if ($('status')) $('status').textContent = routeJson.error || 'route failed';
    return;
  }
  drawRoute(routeJson);
}

function drawRoute(routeJson) {
  if (routeLayer) {
    map.removeLayer(routeLayer);
    routeLayer = null;
  }
  routeLayer = L.layerGroup().addTo(map);
  const network = routeJson.network || [];
  network.forEach((edge) => {
    const latlngs = (edge.polyline || []).map((pair) => [pair[0], pair[1]]);
    if (latlngs.length < 2) return;
    const color = edge.color || EDGE_TYPE_COLORS[edge.type] || PATH_KIND_COLORS[edge.kind] || '#94a3b8';
    L.polyline(latlngs, { color, weight: 4, opacity: 0.75 }).addTo(routeLayer);
  });
  (routeJson.edges || []).forEach((edge) => {
    const latlngs = (edge.polyline || []).map((pair) => [pair[0], pair[1]]);
    if (latlngs.length < 2) return;
    L.polyline(latlngs, { color: '#F59E0B', weight: 6, opacity: 0.95 }).addTo(routeLayer);
  });
  (routeJson.nodes || []).forEach((node) => {
    if (node.id === 'user') return;
    const marker = L.circleMarker([node.lat, node.lon], {
      radius: node.goal ? 8 : 5,
      color: node.goal ? '#EF4444' : '#0EA5E9',
      fillColor: node.goal ? '#FCA5A5' : '#7DD3FC',
      fillOpacity: 0.9,
      weight: 2,
    }).addTo(routeLayer);
    marker.bindPopup(node.name || node.id);
    marker.on('click', () => {
      selectedGoalId = node.id;
      loadRoute();
    });
  });
  puck.setLatLng(userPosition);
  if ($('status')) {
    $('status').textContent =
      (routeJson.total_m != null ? routeJson.total_m + ' m' : '') +
      (routeJson.snap_m != null ? ' · snap ' + routeJson.snap_m + ' m' : '');
  }
}

function setUserPosition(position) {
  userPosition = position;
  puck.setLatLng(position);
  if (!manualPositionSet) map.panTo(position);
}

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
  manualPositionSet = true;
  setUserPosition([lat, lon]);
  loadRoute();
}
if ($('btn-gps-apply')) $('btn-gps-apply').onclick = applyHeaderGps;

async function refreshCredits() {
  const creditsResponse = await fetchJson('/api/billing/credits');
  if ($('scans-left')) $('scans-left').textContent = creditsResponse ? creditsResponse.json.credits : '∞';
}
if ($('btn-top-up')) $('btn-top-up').onclick = async () => { await postJson('/api/billing/topup', { credits: 5 }); refreshCredits(); };

document.querySelectorAll('[data-scenario]').forEach((button) => {
  button.onclick = () => {
    activeScenario = button.dataset.scenario;
    selectedGoalId = '';
    selectedStartId = '';
    const start = SCENARIO_STARTS[activeScenario];
    if (start) {
      manualPositionSet = false;
      setUserPosition(start.slice());
      map.setView(start, 16);
    }
    loadRoute();
  };
});

if ($('chk-step-free')) $('chk-step-free').onchange = () => loadRoute();
if ($('btn-mobile-recenter')) $('btn-mobile-recenter').onclick = () => {
  map.setView(userPosition, Math.max(map.getZoom(), 16));
};
if ($('btn-toggle-cypher')) $('btn-toggle-cypher').onclick = () => {
  const panel = $('cypher-panel');
  if (panel) panel.classList.toggle('open');
};
