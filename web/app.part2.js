function setUserPosition(position) {
  userPosition = position;
  puck.setLatLng(position);
  syncPin1();
}
function selectScenario(scenarioId) {
  activeScenario = scenarioId;
  selectedStartId = "";
  selectedGoalId = "";
  isOffline = false;
  document.querySelectorAll("#scenario-tabs button").forEach((button) => {
    button.classList.toggle("on", button.dataset.scn === scenarioId);
  });
  if (SCENARIO_STARTS[scenarioId] && !manualPositionSet && !liveGpsEnabled) {
    setUserPosition(SCENARIO_STARTS[scenarioId].slice());
  }
  loadRoute();
}
document.querySelectorAll("#scenario-tabs button").forEach((button) => {
  button.onclick = () => selectScenario(button.dataset.scn);
});
if ($("btn-mobile-recenter"))
  $("btn-mobile-recenter").onclick = () => {
    if (SCENARIO_STARTS[activeScenario] && !liveGpsEnabled) {
      manualPositionSet = false;
      setUserPosition(SCENARIO_STARTS[activeScenario].slice());
    }
    map.setView(userPosition, 17);
    loadRoute();
  };
if ($("btn-toggle-cypher"))
  $("btn-toggle-cypher").onclick = () => {
    const body = $("cypher-body");
    if (body) {
      body.hidden = !body.hidden;
      if ($("cypher-chevron"))
        $("cypher-chevron").textContent = body.hidden ? "▸" : "▾";
    }
  };

function parseCoordinateText(text) {
  if (!text || typeof text !== "string") return null;
  const trimmed = text.trim();
  let match = trimmed.match(/@(-?\d+\.?\d*),\s*(-?\d+\.?\d*)/);
  if (match) return clampLatLon(parseFloat(match[1]), parseFloat(match[2]));
  match = trimmed.match(/[?&]q=(-?\d+\.?\d*),\s*(-?\d+\.?\d*)/);
  if (match) return clampLatLon(parseFloat(match[1]), parseFloat(match[2]));
  match = trimmed.match(/#map=\d+\/(-?\d+\.?\d*)\/(-?\d+\.?\d*)/);
  if (match) return clampLatLon(parseFloat(match[1]), parseFloat(match[2]));
  match = trimmed.match(/geo:(-?\d+\.?\d*),\s*(-?\d+\.?\d*)/i);
  if (match) return clampLatLon(parseFloat(match[1]), parseFloat(match[2]));
  const parts = [
    ...trimmed.matchAll(/(-?\d+(?:\.\d+)?)\s*°?\s*([NSEWnsew])?/g),
  ];
  if (parts.length >= 2) {
    let values = parts.slice(0, 2).map((part) => ({
      number: parseFloat(part[1]),
      hemisphere: (part[2] || "").toUpperCase(),
    }));
    if (
      values[0].hemisphere === "E" ||
      values[0].hemisphere === "W" ||
      values[1].hemisphere === "N" ||
      values[1].hemisphere === "S"
    )
      values.reverse();
    const signed = (value) =>
      value.hemisphere === "S" || value.hemisphere === "W"
        ? -Math.abs(value.number)
        : value.number;
    return clampLatLon(signed(values[0]), signed(values[1]));
  }
  return null;
  function clampLatLon(latitude, longitude) {
    return Math.abs(latitude) <= 90 && Math.abs(longitude) <= 180
      ? [latitude, longitude]
      : null;
  }
}
function setLiveGps(enabled) {
  liveGpsEnabled = enabled;
  if ($("btn-live"))
    $("btn-live").textContent = "Live GPS: " + (enabled ? "on" : "off");
  if ($("btn-device-gps")) {
    $("btn-device-gps").textContent =
      "Use Device GPS: " + (enabled ? "on" : "off");
    $("btn-device-gps").classList.toggle("on", enabled);
  }
  if (enabled && navigator.geolocation) {
    manualPositionSet = false;
    selectedStartId = "";
    geoWatchId = navigator.geolocation.watchPosition(
      (position) => {
        setUserPosition([
          position.coords.latitude,
          position.coords.longitude,
        ]);
        loadRoute();
      },
      () => {},
      { enableHighAccuracy: true },
    );
  } else if (geoWatchId !== null) {
    navigator.geolocation.clearWatch(geoWatchId);
    geoWatchId = null;
  }
}
if ($("btn-live"))
  $("btn-live").onclick = () => setLiveGps(!liveGpsEnabled);
if ($("btn-device-gps"))
  $("btn-device-gps").onclick = () => setLiveGps(!liveGpsEnabled);
function applyHeaderGps() {
  if (!$("gps-in")) return;
  const parsed = parseCoordinateText($("gps-in").value);
  $("gps-in").style.borderColor = parsed ? "" : "var(--red)";
  if (!parsed) return;
  setLiveGps(false);
  manualPositionSet = true;
  selectedStartId = "";
  setUserPosition(parsed);
  map.setView(parsed, 18);
  loadRoute();
}
if ($("btn-gps-apply")) $("btn-gps-apply").onclick = applyHeaderGps;
if ($("gps-in"))
  $("gps-in").onkeydown = (event) => {
    if (event.key === "Enter") applyHeaderGps();
  };

async function refreshCredits() {
  const creditsResponse = await fetchJson("/api/billing/credits");
  if ($("scans-left"))
    $("scans-left").textContent = creditsResponse
      ? creditsResponse.json.credits
      : "∞";
}
if ($("btn-top-up"))
  $("btn-top-up").onclick = async () => {
    await postJson("/api/billing/topup", { credits: 5 });
    refreshCredits();
  };

function writePinFields(pinNumber, latitude, longitude) {
  if ($(`a${pinNumber}lat`)) {
    $(`a${pinNumber}lat`).value = Number(latitude).toFixed(6);
    $(`a${pinNumber}lon`).value = Number(longitude).toFixed(6);
  }
  const box = $(`pin${pinNumber}-coords`);
  if (box)
    box.value = `${Number(latitude).toFixed(6)}, ${Number(longitude).toFixed(6)}`;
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
  box.style.borderColor = parsed ? "" : "var(--red)";
  if (parsed) {
    writePinFields(pinNumber, parsed[0], parsed[1]);
    drawCalibrationMarkers();
  }
}
function updateCalibrationHint() {
  if ($("calib-hint")) {
    $("calib-hint").textContent = freePickEnabled
      ? "Free-Pick: tap photo + satellite for both pins"
      : "On-site: Pin 1 = your GPS. Tap photo for Pin 2, map for Pin 2 GPS";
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
        radius: 8,
        color: "#fff",
        weight: 2,
        fillColor: pinNumber === 1 ? "#10B981" : "#06B6D4",
        fillOpacity: 1,
      })
        .bindTooltip(pinNumber === 1 ? "[YOU]" : "[TARGET]", {
          permanent: true,
        })
        .addTo(calibrationMarkers);
    }
  });
}
function openTransposeModal() {
  if (!$("modal")) return;
  $("modal").classList.add("open");
  if (!isFinite(readNumberField("a2lat")) && $("a2lat")) {
    writePinFields(2, userPosition[0] + 0.0012, userPosition[1] + 0.0015);
  }
  if (!freePickEnabled) syncPin1();
  if (!calibrationMap && $("calib-map")) {
    calibrationMap = L.map("calib-map").setView(userPosition, 18);
    L.tileLayer(
      "https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}",
      { maxZoom: 19 },
    ).addTo(calibrationMap);
    calibrationMap.on("click", (event) => {
      const pinNumber = freePickEnabled
        ? !readGpsPin(1)
          ? 1
          : mapPinToggle++ % 2
            ? 1
            : 2
        : 2;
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
if ($("btn-map-photo")) $("btn-map-photo").onclick = openTransposeModal;
if ($("btn-close-modal"))
  $("btn-close-modal").onclick = () => $("modal").classList.remove("open");
if ($("btn-free-pick"))
  $("btn-free-pick").onclick = () => {
    freePickEnabled = !freePickEnabled;
    $("btn-free-pick").textContent =
      "Free-Pick: " + (freePickEnabled ? "on" : "off");
    ["a1lat", "a1lon"].forEach((id) => {
      if ($(id)) $(id).disabled = !freePickEnabled;
    });
    if (!freePickEnabled) syncPin1();
    updateCalibrationHint();
  };
function drawPhotoPins() {
  document.querySelectorAll(".cpin").forEach((element) => element.remove());
  if (!calibrationImage || !calibrationImage.naturalWidth) return;
  photoPinPixels.forEach((pixel, index) => {
    if (!pixel) return;
    const pin = document.createElement("div");
    pin.className = "cpin";
    pin.textContent = index + 1;
    pin.style.background = index ? "#06B6D4" : "#10B981";
    pin.style.left =
      (pixel[0] / calibrationImage.naturalWidth) * calibrationImage.clientWidth +
      "px";
    pin.style.top =
      (pixel[1] / calibrationImage.naturalHeight) *
        calibrationImage.clientHeight +
      "px";
    if ($("calib-wrap")) $("calib-wrap").appendChild(pin);
  });
}
if (calibrationImage)
  calibrationImage.addEventListener("click", (event) => {
    const bounds = calibrationImage.getBoundingClientRect();
    const pixel = [
      ((event.clientX - bounds.left) / bounds.width) *
        calibrationImage.naturalWidth,
      ((event.clientY - bounds.top) / bounds.height) *
        calibrationImage.naturalHeight,
    ];
    const pinIndex = !photoPinPixels[0]
      ? 0
      : !photoPinPixels[1]
        ? 1
        : freePickEnabled
          ? photoPinToggle++ % 2
          : 1;
    photoPinPixels[pinIndex] = pixel;
    drawPhotoPins();
  });

const setScanMessage = (text) => {
  if ($("scan-msg")) $("scan-msg").textContent = text;
};
