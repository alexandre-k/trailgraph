/**
 * Pure coordinate helpers: GPS/URL parsing and crosshair → image pixel math.
 */

export function parseCoordinateText(text) {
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

  match = trimmed.match(
    /^\s*(-?\d+(?:\.\d+)?)\s*[,;\s]\s*(-?\d+(?:\.\d+)?)\s*$/,
  );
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
    ) {
      values.reverse();
    }
    const signed = (value) =>
      value.hemisphere === "S" || value.hemisphere === "W"
        ? -Math.abs(value.number)
        : value.number;
    return clampLatLon(signed(values[0]), signed(values[1]));
  }
  return null;
}

function clampLatLon(latitude, longitude) {
  return Math.abs(latitude) <= 90 && Math.abs(longitude) <= 180
    ? [latitude, longitude]
    : null;
}

export function centerCrosshairToImagePixels(viewportSize, transform, image) {
  if (!image || !image.naturalWidth || !image.naturalHeight) return null;
  const { width: viewW, height: viewH } = viewportSize;
  const { x, y, scale } = transform;
  if (!(viewW > 0 && viewH > 0 && scale > 0)) return null;

  const imgAspect = image.naturalWidth / image.naturalHeight;
  const boxAspect = viewW / viewH;

  let drawW, drawH;
  if (imgAspect > boxAspect) {
    drawW = viewW;
    drawH = viewW / imgAspect;
  } else {
    drawH = viewH;
    drawW = viewH * imgAspect;
  }

  const offsetX = (viewW - drawW) / 2;
  const offsetY = (viewH - drawH) / 2;
  const centerLocalX = (viewW / 2 - x) / scale;
  const centerLocalY = (viewH / 2 - y) / scale;
  const relX = (centerLocalX - offsetX) / drawW;
  const relY = (centerLocalY - offsetY) / drawH;
  const px = Math.max(0, Math.min(1, relX)) * image.naturalWidth;
  const py = Math.max(0, Math.min(1, relY)) * image.naturalHeight;
  return [px, py];
}

export function formatCypherForPoi(poiName) {
  const safe = String(poiName || "POI").replace(/"/g, '\\"');
  return `MATCH (u:GPS)-[:PATH_TO*1..3]->(p:POI {name: "${safe}"}) RETURN u, p`;
}

export function mergeMapHistory(localItems, remoteItems) {
  const byId = new Map();
  (localItems || []).forEach((item) => {
    if (item && item.id) byId.set(item.id, item);
  });
  (remoteItems || []).forEach((m) => {
    const id = m.id || m.scenario || m.scn;
    if (!id) return;
    if (!byId.has(id)) {
      byId.set(id, {
        id,
        title: m.name || m.title || id,
        timestamp: m.timestamp || m.created_at || Date.now(),
        nodeCount: m.node_count || m.nodes || 0,
        scenario: id,
        thumbnail: m.thumbnail || null,
      });
    }
  });
  return Array.from(byId.values()).sort(
    (a, b) => (b.timestamp || 0) - (a.timestamp || 0),
  );
}
