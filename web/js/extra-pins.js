/**
 * Pins 3, 4, … for oblique maps (ski panoramas, bird's-eye views).
 *
 * Pins 1 and 2 fix a similarity, enough for a map drawn from above. With three or more pins
 * the backend rectifies the photo (`src/rectify.rs`): an affine map through three pins, and
 * from four on a perspective fit plus a smooth warp through every pin. Their photo pixels and
 * GPS positions live in `appState.photoPinPixels[i]` / `appState.pinGps[i]` for i ≥ 2, like
 * pins 1 and 2; this module draws their cards and photo markers.
 */

import { $, appState } from "./state.js";
import { parseCoordinateText } from "./coord-math.js";

export const FIRST_EXTRA_PIN = 3;
export const MAX_PINS = 12;

/** Pin number (1-based) of every extra pin slot in use. */
export function extraPinNumbers() {
  const numbers = [];
  for (let index = FIRST_EXTRA_PIN - 1; index < appState.photoPinPixels.length; index++) {
    numbers.push(index + 1);
  }
  return numbers;
}

/** Pins with both a photo position and a GPS position, pins 1 and 2 included. */
export function completePinCount() {
  let count = 0;
  const total = Math.max(appState.photoPinPixels.length, appState.pinGps.length);
  for (let index = 0; index < total; index++) {
    if (appState.photoPinPixels[index] && appState.pinGps[index]) count++;
  }
  return count;
}

/**
 * Extra pins as the `extra_anchors` wire list (`[{ px, gps }]`), pixels scaled by `scalePixel`.
 * Returns `{ anchors }`, or `{ error }` naming the first half-placed pin.
 */
export function buildExtraAnchorsPayload(scalePixel) {
  const anchors = [];
  for (const pinNumber of extraPinNumbers()) {
    const pixel = appState.photoPinPixels[pinNumber - 1];
    const gps = appState.pinGps[pinNumber - 1];
    if (!pixel && !gps) continue;
    if (!pixel) return { error: "Set Pin " + pinNumber + " on the photo (crosshair) or remove it" };
    if (!gps) return { error: "Pin " + pinNumber + " GPS missing — paste its position or remove it" };
    anchors.push({ px: scalePixel(pixel), gps });
  }
  return { anchors };
}

function markerId(pinNumber) {
  return "photo-pin" + pinNumber + "-marker";
}

function formatGps(latLng) {
  return latLng ? latLng[0].toFixed(6) + ", " + latLng[1].toFixed(6) : "";
}

/** Create the photo marker of an extra pin if it does not exist yet. */
function ensureMarker(pinNumber) {
  let marker = $(markerId(pinNumber));
  if (marker) return marker;
  const stage = $("photo-stage");
  if (!stage) return null;
  marker = document.createElement("div");
  marker.id = markerId(pinNumber);
  marker.className =
    "absolute w-5 h-5 -ml-2.5 -mt-2.5 rounded-full bg-amber-300 border-2 border-ink-primary flex items-center justify-center shadow-md pointer-events-none hidden";
  marker.style.left = "50%";
  marker.style.top = "50%";
  const label = document.createElement("span");
  label.className = "font-label text-[9px] font-bold text-slate-deep leading-none";
  label.textContent = String(pinNumber);
  marker.appendChild(label);
  stage.appendChild(marker);
  return marker;
}

/**
 * Draw the cards of the extra pins into `#extra-pins`.
 * `handlers.onSelect(pinNumber)` makes a pin active; `handlers.onChange()` runs after a GPS
 * edit or removal.
 */
export function renderExtraPins(handlers) {
  const container = $("extra-pins");
  if (!container) return;
  container.replaceChildren();
  for (const pinNumber of extraPinNumbers()) {
    const index = pinNumber - 1;
    ensureMarker(pinNumber);
    const card = document.createElement("div");
    card.id = "pin" + pinNumber + "-card";
    card.className =
      "ios-glass-card cursor-pointer p-2.5 flex flex-col gap-2 " +
      (appState.activePhotoPin === pinNumber ? "border-amber-300" : "border-amber-300/40");
    const header = document.createElement("div");
    header.className = "flex items-center justify-between gap-2";
    const title = document.createElement("div");
    title.className = "flex items-center gap-1.5 min-w-0";
    title.innerHTML =
      '<span class="w-2.5 h-2.5 rounded-full bg-amber-300 shrink-0"></span>' +
      '<span class="font-label text-label-sm text-ink-primary">Pin ' + pinNumber + "</span>";
    const pixelBadge = document.createElement("span");
    pixelBadge.className = "font-mono text-mono-sm ios-metric text-ink-muted truncate";
    const pixel = appState.photoPinPixels[index];
    pixelBadge.textContent = pixel ? "photo " + Math.round(pixel[0]) + "," + Math.round(pixel[1]) : "photo —";
    title.appendChild(pixelBadge);
    const removeButton = document.createElement("button");
    removeButton.type = "button";
    removeButton.className = "ios-glass-btn px-2.5 py-0.5 text-ink-muted font-label text-label-sm shrink-0";
    removeButton.textContent = "Remove";
    removeButton.addEventListener("click", (event) => {
      event.stopPropagation();
      removeExtraPin(pinNumber);
      handlers.onChange();
    });
    header.append(title, removeButton);
    const input = document.createElement("input");
    input.type = "text";
    input.placeholder = "lat, lon or Maps URL…";
    input.className = "ios-glass-input w-full min-w-0 px-3 py-1.5 font-mono text-mono-sm";
    input.value = formatGps(appState.pinGps[index]);
    const applyInput = () => {
      const text = input.value.trim();
      appState.pinGps[index] = text ? parseCoordinateText(text) : null;
      handlers.onChange();
    };
    input.addEventListener("change", applyInput);
    input.addEventListener("keydown", (event) => {
      if (event.key === "Enter") applyInput();
    });
    input.addEventListener("click", (event) => event.stopPropagation());
    card.append(header, input);
    card.addEventListener("click", () => handlers.onSelect(pinNumber));
    container.appendChild(card);
  }
  const addButton = $("btn-add-pin");
  if (addButton) addButton.disabled = appState.photoPinPixels.length >= MAX_PINS;
}

/** Add an empty pin slot; returns its pin number, or `null` at `MAX_PINS`. */
export function addExtraPin() {
  const count = Math.max(appState.photoPinPixels.length, 2);
  if (count >= MAX_PINS) return null;
  appState.photoPinPixels.length = count;
  appState.pinGps.length = count;
  appState.photoPinPixels.push(null);
  appState.pinGps.push(null);
  return count + 1;
}

/** Remove one extra pin; later pins move down one number. */
export function removeExtraPin(pinNumber) {
  if (pinNumber < FIRST_EXTRA_PIN) return;
  const lastNumber = appState.photoPinPixels.length;
  appState.photoPinPixels.splice(pinNumber - 1, 1);
  appState.pinGps.splice(pinNumber - 1, 1);
  const lastMarker = $(markerId(lastNumber));
  if (lastMarker) lastMarker.remove();
  if (appState.activePhotoPin >= pinNumber) appState.activePhotoPin = 1;
}

/** Drop every extra pin and its marker (new photo, rotation, reset). */
export function clearExtraPins() {
  for (const pinNumber of extraPinNumbers()) {
    const marker = $(markerId(pinNumber));
    if (marker) marker.remove();
  }
  appState.photoPinPixels.length = 2;
  appState.pinGps.length = 2;
  if (appState.activePhotoPin >= FIRST_EXTRA_PIN) appState.activePhotoPin = 1;
  const container = $("extra-pins");
  if (container) container.replaceChildren();
}

/** The photo marker element of any pin (1, 2 or extra). */
export function photoPinMarker(pinNumber) {
  return pinNumber >= FIRST_EXTRA_PIN ? ensureMarker(pinNumber) : $(markerId(pinNumber));
}
