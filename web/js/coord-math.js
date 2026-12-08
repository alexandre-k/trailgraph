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

/**
 * Where an `object-contain` image is drawn inside an unscaled stage of the
 * given size: its drawn width/height and its offset from the stage's top-left.
 */
export function containDrawRect(viewportSize, image) {
  if (!image || !image.naturalWidth || !image.naturalHeight) return null;
  const { width: viewW, height: viewH } = viewportSize;
  if (!(viewW > 0 && viewH > 0)) return null;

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
  return {
    drawW,
    drawH,
    offsetX: (viewW - drawW) / 2,
    offsetY: (viewH - drawH) / 2,
  };
}

export function centerCrosshairToImagePixels(viewportSize, transform, image) {
  const drawRect = containDrawRect(viewportSize, image);
  if (!drawRect) return null;
  const { width: viewW, height: viewH } = viewportSize;
  const { x, y, scale } = transform;
  if (!(scale > 0)) return null;
  const { drawW, drawH, offsetX, offsetY } = drawRect;

  // The stage is transformed with `translate(x, y) scale(scale)` around its
  // center (`transform-origin: center`), so a stage-local point L lands on
  // screen at center + (L - center) * scale + translate. Invert that for the
  // viewport center to find the stage-local point under the crosshair.
  const centerLocalX = viewW / 2 - x / scale;
  const centerLocalY = viewH / 2 - y / scale;
  const relX = (centerLocalX - offsetX) / drawW;
  const relY = (centerLocalY - offsetY) / drawH;
  const px = Math.max(0, Math.min(1, relX)) * image.naturalWidth;
  const py = Math.max(0, Math.min(1, relY)) * image.naturalHeight;
  return [px, py];
}

/**
 * Natural image pixels → position inside the stage, as percentages of the
 * stage's width/height (what `left`/`top` of a stage child and the viewer's
 * `centerOnPercent` expect). Accounts for `object-contain` letterboxing.
 */
export function imagePixelsToStagePercent(viewportSize, image, pixels) {
  const drawRect = containDrawRect(viewportSize, image);
  if (!drawRect || !pixels) return null;
  const { width: viewW, height: viewH } = viewportSize;
  const { drawW, drawH, offsetX, offsetY } = drawRect;
  const [px, py] = pixels;
  const localX = offsetX + (px / image.naturalWidth) * drawW;
  const localY = offsetY + (py / image.naturalHeight) * drawH;
  return { left: (localX / viewW) * 100, top: (localY / viewH) * 100 };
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

function complexMultiply(left, right) {
  return [
    left[0] * right[0] - left[1] * right[1],
    left[0] * right[1] + left[1] * right[0],
  ];
}

function complexDivide(numerator, denominator) {
  const normSquared =
    denominator[0] * denominator[0] + denominator[1] * denominator[1];
  if (normSquared === 0) return [0, 0];
  return [
    (numerator[0] * denominator[0] + numerator[1] * denominator[1]) / normSquared,
    (numerator[1] * denominator[0] - numerator[0] * denominator[1]) / normSquared,
  ];
}

function readPairField(value) {
  if (Array.isArray(value) && value.length >= 2) return [Number(value[0]), Number(value[1])];
  if (value && typeof value === "object" && "0" in value && "1" in value) {
    return [Number(value[0]), Number(value[1])];
  }
  return null;
}

/**
 * Two-anchor similarity transform from image pixels to GPS, built in the same
 * locally conformal plane as the Rust `pixel_to_gps` (east = lon·cos(meanLat), north = lat),
 * and returned in the Rust `AffineTransform` JSON shape.
 */
export function createPixelToGpsTransform(pixelAnchor1, gpsAnchor1, pixelAnchor2, gpsAnchor2) {
  const longitudeScale = Math.max(
    Math.cos((((gpsAnchor1[0] + gpsAnchor2[0]) / 2) * Math.PI) / 180),
    1e-4,
  );
  const pixel1 = [pixelAnchor1[0], -pixelAnchor1[1]];
  const pixel2 = [pixelAnchor2[0], -pixelAnchor2[1]];
  if (Math.hypot(pixel2[0] - pixel1[0], pixel2[1] - pixel1[1]) < 1e-3) return null;
  const world1 = [gpsAnchor1[1] * longitudeScale, gpsAnchor1[0]];
  const world2 = [gpsAnchor2[1] * longitudeScale, gpsAnchor2[0]];
  const scaleRotate = complexDivide(
    [world2[0] - world1[0], world2[1] - world1[1]],
    [pixel2[0] - pixel1[0], pixel2[1] - pixel1[1]],
  );
  const scaledPixel1 = complexMultiply(scaleRotate, pixel1);
  return {
    scale_rotate: scaleRotate,
    translation: [world1[0] - scaledPixel1[0], world1[1] - scaledPixel1[1]],
    longitude_scale: longitudeScale,
  };
}

/** Apply a Rust-shaped `AffineTransform` JSON to image pixel `[x, y]`, returning `[lat, lon]`. */
export function applyPixelToGpsTransform(transform, pixel) {
  if (!transform) return null;
  const scaleRotate = readPairField(transform.scale_rotate);
  const translation = readPairField(transform.translation);
  const longitudeScale = Number(transform.longitude_scale);
  if (!scaleRotate || !translation || !(longitudeScale > 0)) return null;
  const world = complexMultiply(scaleRotate, [pixel[0], -pixel[1]]);
  return [world[1] + translation[1], (world[0] + translation[0]) / longitudeScale];
}

/** GPS positions of an image's corners under `transform`, or `null` when invalid. */
export function computeImageCornerLatLngs(transform, imageWidth, imageHeight) {
  if (!(imageWidth > 0 && imageHeight > 0)) return null;
  const topLeft = applyPixelToGpsTransform(transform, [0, 0]);
  const topRight = applyPixelToGpsTransform(transform, [imageWidth, 0]);
  const bottomLeft = applyPixelToGpsTransform(transform, [0, imageHeight]);
  const bottomRight = applyPixelToGpsTransform(transform, [imageWidth, imageHeight]);
  const corners = [topLeft, topRight, bottomLeft, bottomRight];
  if (corners.some((corner) => !corner || !corner.every(Number.isFinite))) return null;
  return { topLeft, topRight, bottomLeft, bottomRight };
}

/**
 * Affine map from image pixels onto screen/layer pixels given the projected
 * top-left, top-right, and bottom-left corners; returns CSS `matrix()` coefficients.
 */
export function computeImageLayerMatrix(topLeftPoint, topRightPoint, bottomLeftPoint, imageWidth, imageHeight) {
  return {
    a: (topRightPoint.x - topLeftPoint.x) / imageWidth,
    b: (topRightPoint.y - topLeftPoint.y) / imageWidth,
    c: (bottomLeftPoint.x - topLeftPoint.x) / imageHeight,
    d: (bottomLeftPoint.y - topLeftPoint.y) / imageHeight,
    e: topLeftPoint.x,
    f: topLeftPoint.y,
  };
}
