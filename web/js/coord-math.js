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

export function normalizeHistoryTimestamp(rawTimestamp) {
  if (
    typeof rawTimestamp === "number" &&
    rawTimestamp > 1e9 &&
    rawTimestamp < 1e12
  ) {
    return rawTimestamp * 1000;
  }
  return rawTimestamp;
}

export function mergeMapHistory(localItems, remoteItems) {
  const byId = new Map();
  (localItems || []).forEach((item) => {
    if (!item || !item.id) return;
    byId.set(item.id, {
      ...item,
      timestamp: normalizeHistoryTimestamp(item.timestamp || 0),
    });
  });
  (remoteItems || []).forEach((remoteEntry) => {
    const mapId = remoteEntry.id || remoteEntry.scenario || remoteEntry.scn;
    if (!mapId) return;
    const remoteTimestamp = normalizeHistoryTimestamp(
      remoteEntry.timestamp || remoteEntry.created_at || Date.now(),
    );
    const remoteMeta = {
      id: mapId,
      title: remoteEntry.name || remoteEntry.title || mapId,
      timestamp: remoteTimestamp,
      nodeCount: remoteEntry.node_count || remoteEntry.nodes || 0,
      poiCount: remoteEntry.poi_count || 0,
      edgeCount: remoteEntry.edge_count || 0,
      scenario: mapId,
      mapType: remoteEntry.map_type || "auto",
      imageUrl: remoteEntry.image_url || null,
      bounds: remoteEntry.bounds || null,
      vlmStatus: remoteEntry.vlm_status || "",
      thumbnail: remoteEntry.thumbnail || remoteEntry.image_url || null,
    };
    if (byId.has(mapId)) {
      const existing = byId.get(mapId);
      byId.set(mapId, {
        ...remoteMeta,
        ...existing,
        title: existing.title || remoteMeta.title,
        timestamp: existing.timestamp || remoteMeta.timestamp,
        nodeCount: existing.nodeCount || remoteMeta.nodeCount,
        poiCount: existing.poiCount ?? remoteMeta.poiCount,
        edgeCount: existing.edgeCount ?? remoteMeta.edgeCount,
        imageUrl: existing.imageUrl || remoteMeta.imageUrl,
        bounds: existing.bounds || remoteMeta.bounds,
        mapType: existing.mapType || remoteMeta.mapType,
        vlmStatus: existing.vlmStatus || remoteMeta.vlmStatus,
        thumbnail: existing.thumbnail || remoteMeta.thumbnail,
      });
    } else {
      byId.set(mapId, remoteMeta);
    }
  });
  return Array.from(byId.values()).sort(
    (left, right) => (right.timestamp || 0) - (left.timestamp || 0),
  );
}

/** Drop history entries whose `id` is listed in `removedIds`. */
export function removeHistoryEntries(items, removedIds) {
  const removedIdSet = new Set(removedIds || []);
  return (items || []).filter(
    (item) => item && item.id && !removedIdSet.has(item.id),
  );
}

export function normalizeRotationDeg(degrees) {
  if (!Number.isFinite(degrees)) return 0;
  let normalized = ((((degrees + 180) % 360) + 360) % 360) - 180;
  if (Object.is(normalized, -0)) normalized = 0;
  if (degrees > 0 && normalized === -180) return 180;
  return normalized;
}

export function computeRotatedDimensions(width, height, degrees) {
  if (!(width > 0 && height > 0)) return { width: 0, height: 0 };
  const radians = (normalizeRotationDeg(degrees) * Math.PI) / 180;
  const absCos = Math.abs(Math.cos(radians));
  const absSin = Math.abs(Math.sin(radians));
  return {
    width: Math.max(1, Math.round(width * absCos + height * absSin)),
    height: Math.max(1, Math.round(width * absSin + height * absCos)),
  };
}
