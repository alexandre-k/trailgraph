/**
 * GPS ↔ original-photo pixels for the Map view (`web/js/original-map-view.js`).
 *
 * A map scanned from two pins is placed by a similarity (`transform`): its stored image *is*
 * the original photo, and a GPS position maps back onto it by the exact inverse.
 *
 * A map rectified from three or more pins (`src/rectify.rs`) is stored as a north-up warped
 * image, and its detail carries `original_image.rectification`: the backward model from a
 * local ground plane to the original photo's pixels, `pixel = base(plane) + spline(plane)`.
 * `gpsToPixel` evaluates it term for term like `BackwardModel::apply`, so the GPS position of
 * any extracted vertex lands on the pixel it was extracted from. `pixelToGps` inverts it with
 * Newton's method (like `Rectification::source_to_rectified`). Beyond the model's horizon, where
 * the photo shows sky or the far side of a ridge, both fall back to the least-squares affine map
 * through the pins, so every input still has a finite answer.
 */

export const METERS_PER_DEGREE = 111320;
/** Web Mercator ground size of one pixel at zoom 0 on the equator (metres). */
export const MERCATOR_METERS_PER_PIXEL_AT_ZOOM_0 = 156543.03392;

const NEWTON_TOLERANCE_PX = 0.01;
const NEWTON_MAX_ITERATIONS = 40;
const JACOBIAN_STEP_KM = 1e-4;
/**
 * Smallest projective weight a homography point may have, whatever `min_weight` the model
 * carries: as the weight `w` of `H · (east, north, 1)` approaches 0 (the horizon), `x / w` and
 * `y / w` grow without bound, so a point that close to the horizon is treated as beyond it.
 */
export const HOMOGRAPHY_WEIGHT_FLOOR = 1e-9;

function isFiniteNumber(value) {
  return typeof value === "number" && Number.isFinite(value);
}

function isFinitePair(pair) {
  return Array.isArray(pair) && pair.length >= 2 && isFiniteNumber(pair[0]) && isFiniteNumber(pair[1]);
}

function isPixelOnImage(x, y, width, height) {
  return isFiniteNumber(x) && isFiniteNumber(y) && x >= 0 && y >= 0 && x <= width && y <= height;
}

function thinPlateKernel(distance) {
  return distance <= 1e-12 ? 0 : distance * distance * Math.log(distance);
}

/** Inverse of a row-major 3 × 3 matrix, or `null` when singular. */
export function invertMatrix3(matrix) {
  const [a, b, c, d, e, f, g, h, i] = matrix;
  const cofactorA = e * i - f * h;
  const cofactorB = f * g - d * i;
  const cofactorC = d * h - e * g;
  const determinant = a * cofactorA + b * cofactorB + c * cofactorC;
  if (Math.abs(determinant) < 1e-18) return null;
  return [
    cofactorA / determinant,
    (c * h - b * i) / determinant,
    (b * f - c * e) / determinant,
    cofactorB / determinant,
    (a * i - c * g) / determinant,
    (c * d - a * f) / determinant,
    cofactorC / determinant,
    (b * g - a * h) / determinant,
    (a * e - b * d) / determinant,
  ];
}

/**
 * Least-squares affine map `source → target` (row-major 2 × 3), or `null` when the points are
 * degenerate. Exact for three points.
 */
export function fitAffine(sourcePoints, targetPoints) {
  const normal = [0, 0, 0, 0, 0, 0, 0, 0, 0];
  const rightX = [0, 0, 0];
  const rightY = [0, 0, 0];
  sourcePoints.forEach((source, index) => {
    const terms = [source[0], source[1], 1];
    for (let row = 0; row < 3; row += 1) {
      for (let column = 0; column < 3; column += 1) normal[row * 3 + column] += terms[row] * terms[column];
      rightX[row] += terms[row] * targetPoints[index][0];
      rightY[row] += terms[row] * targetPoints[index][1];
    }
  });
  const inverse = invertMatrix3(normal);
  if (!inverse) return null;
  const solve = (right) => [0, 1, 2].map((row) => inverse[row * 3] * right[0] + inverse[row * 3 + 1] * right[1] + inverse[row * 3 + 2] * right[2]);
  const xCoefficients = solve(rightX);
  const yCoefficients = solve(rightY);
  return [...xCoefficients, ...yCoefficients];
}

function applyAffine(matrix, point) {
  return [
    matrix[0] * point[0] + matrix[1] * point[1] + matrix[2],
    matrix[3] * point[0] + matrix[4] * point[1] + matrix[5],
  ];
}

function invertAffine(matrix, point) {
  const determinant = matrix[0] * matrix[4] - matrix[1] * matrix[3];
  if (Math.abs(determinant) < 1e-12) return null;
  const offsetX = point[0] - matrix[2];
  const offsetY = point[1] - matrix[5];
  return [
    (matrix[4] * offsetX - matrix[1] * offsetY) / determinant,
    (-matrix[3] * offsetX + matrix[0] * offsetY) / determinant,
  ];
}

function readRectificationModel(model) {
  if (!model || typeof model !== "object") return null;
  const numbers = [
    "source_width",
    "source_height",
    "origin_latitude",
    "origin_longitude",
    "longitude_scale",
    "meters_per_degree",
    "plane_unit_meters",
    "min_weight",
  ];
  if (!numbers.every((key) => isFiniteNumber(model[key]))) return null;
  const baseMatrix = Array.isArray(model.base_matrix) ? model.base_matrix : [];
  if (!baseMatrix.every(isFiniteNumber)) return null;
  const isHomography = model.base_model === "homography" && baseMatrix.length === 9;
  const isAffine = model.base_model === "affine" && baseMatrix.length === 6;
  if (!isHomography && !isAffine) return null;
  const splineCenters = Array.isArray(model.spline_centers) ? model.spline_centers : [];
  const splineWeights = Array.isArray(model.spline_weights) ? model.spline_weights : [];
  const splineAffine = Array.isArray(model.spline_affine) ? model.spline_affine : [];
  const hasSpline = splineCenters.length > 0;
  if (
    hasSpline &&
    (splineWeights.length !== splineCenters.length ||
      splineAffine.length !== 3 ||
      ![...splineCenters, ...splineWeights, ...splineAffine].every(isFinitePair))
  ) {
    return null;
  }
  const controlPoints = (Array.isArray(model.control_points) ? model.control_points : []).filter(
    (point) => point && isFinitePair(point.pixel) && isFinitePair(point.gps),
  );
  return {
    sourceWidth: model.source_width,
    sourceHeight: model.source_height,
    originLatitude: model.origin_latitude,
    originLongitude: model.origin_longitude,
    longitudeScale: model.longitude_scale,
    metersPerDegree: model.meters_per_degree,
    planeUnitMeters: model.plane_unit_meters,
    isHomography,
    baseMatrix,
    minWeight: model.min_weight,
    splineCenters: hasSpline ? splineCenters : [],
    splineWeights: hasSpline ? splineWeights : [],
    splineAffine: hasSpline ? splineAffine : null,
    controlPoints,
  };
}

/**
 * Projection for a map rectified from 3+ pins, from its `original_image.rectification` model.
 * Returns `null` when the model is malformed.
 */
export function createRectificationProjection(model) {
  const parsed = readRectificationModel(model);
  if (!parsed) return null;
  const {
    originLatitude,
    originLongitude,
    longitudeScale,
    metersPerDegree,
    planeUnitMeters,
    isHomography,
    baseMatrix,
    minWeight,
    splineCenters,
    splineWeights,
    splineAffine,
  } = parsed;

  const gpsToPlaneKm = (latitude, longitude) => [
    ((longitude - originLongitude) * longitudeScale * metersPerDegree) / planeUnitMeters,
    ((latitude - originLatitude) * metersPerDegree) / planeUnitMeters,
  ];
  const planeKmToGps = (planePoint) => [
    originLatitude + (planePoint[1] * planeUnitMeters) / metersPerDegree,
    originLongitude + (planePoint[0] * planeUnitMeters) / (metersPerDegree * longitudeScale),
  ];

  const applyBase = (planePoint) => {
    const [east, north] = planePoint;
    if (!isHomography) return applyAffine(baseMatrix, planePoint);
    const weight = baseMatrix[6] * east + baseMatrix[7] * north + baseMatrix[8];
    // `!(weight >= …)` also rejects NaN; the floor guards models whose `min_weight` is 0.
    if (!(weight >= minWeight) || !(weight >= HOMOGRAPHY_WEIGHT_FLOOR)) return null;
    const pixel = [
      (baseMatrix[0] * east + baseMatrix[1] * north + baseMatrix[2]) / weight,
      (baseMatrix[3] * east + baseMatrix[4] * north + baseMatrix[5]) / weight,
    ];
    return isFinitePair(pixel) ? pixel : null;
  };
  const applyBackward = (planePoint) => {
    const base = applyBase(planePoint);
    if (!base) return null;
    if (!splineAffine) return base;
    const offset = [
      splineAffine[0][0] + splineAffine[1][0] * planePoint[0] + splineAffine[2][0] * planePoint[1],
      splineAffine[0][1] + splineAffine[1][1] * planePoint[0] + splineAffine[2][1] * planePoint[1],
    ];
    for (let index = 0; index < splineCenters.length; index += 1) {
      const center = splineCenters[index];
      const kernel = thinPlateKernel(Math.hypot(planePoint[0] - center[0], planePoint[1] - center[1]));
      offset[0] += splineWeights[index][0] * kernel;
      offset[1] += splineWeights[index][1] * kernel;
    }
    const pixel = [base[0] + offset[0], base[1] + offset[1]];
    return isFinitePair(pixel) ? pixel : null;
  };

  // Fallback beyond the horizon: the affine map through the pins (plane km → pixel).
  const pinPlanes = parsed.controlPoints.map((point) => gpsToPlaneKm(point.gps[0], point.gps[1]));
  const pinPixels = parsed.controlPoints.map((point) => point.pixel);
  const fallbackAffine =
    (pinPlanes.length >= 3 && fitAffine(pinPlanes, pinPixels)) ||
    (isHomography ? null : baseMatrix) ||
    [1, 0, 0, 0, -1, 0];

  const jacobianAt = (planePoint) => {
    const eastPlus = applyBackward([planePoint[0] + JACOBIAN_STEP_KM, planePoint[1]]);
    const eastMinus = applyBackward([planePoint[0] - JACOBIAN_STEP_KM, planePoint[1]]);
    const northPlus = applyBackward([planePoint[0], planePoint[1] + JACOBIAN_STEP_KM]);
    const northMinus = applyBackward([planePoint[0], planePoint[1] - JACOBIAN_STEP_KM]);
    if (!eastPlus || !eastMinus || !northPlus || !northMinus) return null;
    return [
      (eastPlus[0] - eastMinus[0]) / (2 * JACOBIAN_STEP_KM),
      (northPlus[0] - northMinus[0]) / (2 * JACOBIAN_STEP_KM),
      (eastPlus[1] - eastMinus[1]) / (2 * JACOBIAN_STEP_KM),
      (northPlus[1] - northMinus[1]) / (2 * JACOBIAN_STEP_KM),
    ];
  };

  const baseInverse = isHomography ? invertMatrix3(baseMatrix) : null;
  const initialPlaneGuess = (pixel) => {
    if (baseInverse) {
      const weight = baseInverse[6] * pixel[0] + baseInverse[7] * pixel[1] + baseInverse[8];
      if (Math.abs(weight) > 1e-12) {
        const guess = [
          (baseInverse[0] * pixel[0] + baseInverse[1] * pixel[1] + baseInverse[2]) / weight,
          (baseInverse[3] * pixel[0] + baseInverse[4] * pixel[1] + baseInverse[5]) / weight,
        ];
        if (isFinitePair(guess) && applyBase(guess)) return guess;
      }
    } else if (!isHomography) {
      const guess = invertAffine(baseMatrix, pixel);
      if (guess) return guess;
    }
    return invertAffine(fallbackAffine, pixel);
  };

  /** Newton inversion of the backward model; `null` when it does not converge. */
  const solvePlaneForPixel = (pixel) => {
    let planePoint = initialPlaneGuess(pixel);
    if (!planePoint) return null;
    const errorAt = (point) => {
      const modelled = applyBackward(point);
      if (!modelled) return null;
      const error = [modelled[0] - pixel[0], modelled[1] - pixel[1]];
      return { error, length: Math.hypot(error[0], error[1]) };
    };
    let current = errorAt(planePoint);
    if (!current) return null;
    for (let iteration = 0; iteration < NEWTON_MAX_ITERATIONS && current.length >= NEWTON_TOLERANCE_PX; iteration += 1) {
      const jacobian = jacobianAt(planePoint);
      if (!jacobian) return null;
      const determinant = jacobian[0] * jacobian[3] - jacobian[1] * jacobian[2];
      if (Math.abs(determinant) < 1e-12) return null;
      const step = [
        (jacobian[3] * current.error[0] - jacobian[1] * current.error[1]) / determinant,
        (-jacobian[2] * current.error[0] + jacobian[0] * current.error[1]) / determinant,
      ];
      let stepScale = 1;
      let improved = false;
      while (stepScale >= 1e-4) {
        const candidatePoint = [planePoint[0] - step[0] * stepScale, planePoint[1] - step[1] * stepScale];
        const candidate = errorAt(candidatePoint);
        if (candidate && candidate.length < current.length) {
          planePoint = candidatePoint;
          current = candidate;
          improved = true;
          break;
        }
        stepScale *= 0.5;
      }
      if (!improved) return null;
    }
    return current.length < NEWTON_TOLERANCE_PX * 10 ? planePoint : null;
  };

  const metersPerPixel = estimateMetersPerPixel(parsed.controlPoints) || (model.meters_per_pixel > 0 ? model.meters_per_pixel : 1);

  return {
    kind: "rectified",
    width: parsed.sourceWidth,
    height: parsed.sourceHeight,
    metersPerPixel,
    referenceLatitude: originLatitude,
    /** `[x, y]` original-photo pixel of a GPS position (always finite). */
    gpsToPixel(latitude, longitude) {
      const planePoint = gpsToPlaneKm(latitude, longitude);
      return applyBackward(planePoint) || applyAffine(fallbackAffine, planePoint);
    },
    /** True when the GPS position is in front of the model's horizon (drawn by the model itself). */
    isModelled(latitude, longitude) {
      return Boolean(applyBackward(gpsToPlaneKm(latitude, longitude)));
    },
    /**
     * `[x, y]` original-photo pixel of a GPS position through the model itself, or `null` where
     * the photo does not show it: beyond the horizon (weight below `min_weight`, or `w → 0`) or
     * outside `[0, width] × [0, height]`. No affine fallback, so nothing drawn from it can shoot
     * off the photo.
     */
    gpsToImagePixel(latitude, longitude) {
      const pixel = applyBackward(gpsToPlaneKm(latitude, longitude));
      return pixel && isPixelOnImage(pixel[0], pixel[1], parsed.sourceWidth, parsed.sourceHeight) ? pixel : null;
    },
    /** `[lat, lon]` of an original-photo pixel (always finite). */
    pixelToGps(x, y) {
      const planePoint = solvePlaneForPixel([x, y]) || invertAffine(fallbackAffine, [x, y]) || [0, 0];
      return planeKmToGps(planePoint);
    },
    /**
     * `[lat, lon]` of an original-photo pixel through the model itself, or `null` where it has no
     * ground: off the photo, beyond the base homography's horizon (the plane point behind the
     * camera, weight below `min_weight`), or where the inversion does not converge. No affine
     * fallback: for positions that must be real ground (a dropped destination pin).
     */
    pixelToModelledGps(x, y) {
      if (!isPixelOnImage(x, y, parsed.sourceWidth, parsed.sourceHeight)) return null;
      if (baseInverse) {
        const weight = baseInverse[6] * x + baseInverse[7] * y + baseInverse[8];
        if (!(Math.abs(weight) > 1e-12)) return null;
        const basePlanePoint = [
          (baseInverse[0] * x + baseInverse[1] * y + baseInverse[2]) / weight,
          (baseInverse[3] * x + baseInverse[4] * y + baseInverse[5]) / weight,
        ];
        if (!isFinitePair(basePlanePoint) || !applyBase(basePlanePoint)) return null;
      }
      const planePoint = solvePlaneForPixel([x, y]);
      return planePoint ? planeKmToGps(planePoint) : null;
    },
  };
}

/** Mean ground distance per photo pixel between every pair of pins (metres), or 0. */
export function estimateMetersPerPixel(controlPoints) {
  let ratioSum = 0;
  let pairCount = 0;
  for (let first = 0; first < controlPoints.length; first += 1) {
    for (let second = first + 1; second < controlPoints.length; second += 1) {
      const pixelGap = Math.hypot(
        controlPoints[first].pixel[0] - controlPoints[second].pixel[0],
        controlPoints[first].pixel[1] - controlPoints[second].pixel[1],
      );
      const meanLatitude = ((controlPoints[first].gps[0] + controlPoints[second].gps[0]) / 2) * (Math.PI / 180);
      const groundGap = Math.hypot(
        (controlPoints[first].gps[0] - controlPoints[second].gps[0]) * METERS_PER_DEGREE,
        (controlPoints[first].gps[1] - controlPoints[second].gps[1]) * METERS_PER_DEGREE * Math.cos(meanLatitude),
      );
      if (pixelGap > 1 && groundGap > 0) {
        ratioSum += groundGap / pixelGap;
        pairCount += 1;
      }
    }
  }
  return pairCount ? ratioSum / pairCount : 0;
}

/**
 * Projection for a map placed by a Rust-shaped similarity `transform` (`scale_rotate`,
 * `translation`, `longitude_scale`) over an image of `width` × `height` pixels: the exact
 * inverse of `applyPixelToGpsTransform`. Returns `null` for an invalid transform.
 */
export function createSimilarityProjection(transform, width, height) {
  if (!transform || !(width > 0 && height > 0)) return null;
  const scaleRotate = transform.scale_rotate;
  const translation = transform.translation;
  const longitudeScale = Number(transform.longitude_scale);
  if (!isFinitePair(scaleRotate) || !isFinitePair(translation) || !(longitudeScale > 0)) return null;
  const [scaleReal, scaleImaginary] = scaleRotate;
  const magnitudeSquared = scaleReal * scaleReal + scaleImaginary * scaleImaginary;
  if (!(magnitudeSquared > 0)) return null;
  const referenceLatitude = translation[1];
  return {
    kind: "similarity",
    width,
    height,
    metersPerPixel: Math.sqrt(magnitudeSquared) * METERS_PER_DEGREE,
    referenceLatitude,
    gpsToPixel(latitude, longitude) {
      const worldX = longitude * longitudeScale - translation[0];
      const worldY = latitude - translation[1];
      // (worldX + i·worldY) / (scaleReal + i·scaleImaginary) = x − i·y
      const flippedX = (worldX * scaleReal + worldY * scaleImaginary) / magnitudeSquared;
      const flippedY = (worldY * scaleReal - worldX * scaleImaginary) / magnitudeSquared;
      return [flippedX, -flippedY];
    },
    isModelled() {
      return true;
    },
    /** `[x, y]` pixel of a GPS position when it lies on the image, else `null`. */
    gpsToImagePixel(latitude, longitude) {
      const pixel = this.gpsToPixel(latitude, longitude);
      return isPixelOnImage(pixel[0], pixel[1], width, height) ? pixel : null;
    },
    pixelToGps(x, y) {
      const worldX = scaleReal * x - scaleImaginary * -y;
      const worldY = scaleReal * -y + scaleImaginary * x;
      return [worldY + translation[1], (worldX + translation[0]) / longitudeScale];
    },
    /** A map drawn from above has ground under every pixel of the photo: the exact inverse there. */
    pixelToModelledGps(x, y) {
      return isPixelOnImage(x, y, width, height) ? this.pixelToGps(x, y) : null;
    },
  };
}

/**
 * What the Map view draws for a map: the image and the projection that places GPS on it.
 * `stored` is the overlay shown on Sat (`imageUrl`, `transform`, `width`, `height`);
 * `originalImage` is a map detail's `original_image` (rectified maps). The original photo is
 * preferred; without one, the stored image is used under its own similarity.
 */
export function describeOriginalMapView(stored, originalImage, resolveUrl = (url) => url) {
  if (originalImage && originalImage.image_url && originalImage.rectification) {
    const projection = createRectificationProjection(originalImage.rectification);
    if (projection) {
      return {
        imageUrl: resolveUrl(originalImage.image_url),
        width: Number(originalImage.width) || projection.width,
        height: Number(originalImage.height) || projection.height,
        projection,
        isOriginalPhoto: true,
      };
    }
  }
  if (!stored || !stored.imageUrl) return null;
  const projection = createSimilarityProjection(stored.transform, stored.width, stored.height);
  if (!projection) return null;
  return {
    imageUrl: stored.imageUrl,
    width: stored.width,
    height: stored.height,
    projection,
    isOriginalPhoto: projection.kind === "similarity" && !stored.isRectified,
  };
}

/**
 * Leaflet CRS scale at zoom 0 for a projection: one photo pixel is drawn at the size its ground
 * distance has in Web Mercator at the same zoom, so Map and Sat zoom levels match.
 */
export function originalImageScaleAtZoomZero(projection) {
  const latitudeRadians = ((projection.referenceLatitude || 0) * Math.PI) / 180;
  return projection.metersPerPixel / (MERCATOR_METERS_PER_PIXEL_AT_ZOOM_0 * Math.max(Math.cos(latitudeRadians), 1e-4));
}

/**
 * Zoom and CRS scale of the Map view for a `viewWidth` × `viewHeight` view: the photo fits the
 * view exactly at the whole zoom `fitZoom` (Leaflet snaps to whole zooms), whose scale is within
 * a factor √2 of the ground-matched scale, so Map and Sat zoom levels stay comparable. With
 * `rotationDegrees` (the North-up bearing of the Map view) the turned photo fits instead.
 */
export function fitOriginalImageZoom(projection, viewWidth, viewHeight, paddingFraction = 0.03, rotationDegrees = 0) {
  const usableWidth = Math.max(viewWidth * (1 - 2 * paddingFraction), 1);
  const usableHeight = Math.max(viewHeight * (1 - 2 * paddingFraction), 1);
  // A photo turned by `rotationDegrees` needs its rotated bounding box to fit.
  const rotationRadians = ((Number(rotationDegrees) || 0) * Math.PI) / 180;
  const cosine = Math.abs(Math.cos(rotationRadians));
  const sine = Math.abs(Math.sin(rotationRadians));
  const turnedWidth = projection.width * cosine + projection.height * sine;
  const turnedHeight = projection.width * sine + projection.height * cosine;
  const fitScale = Math.min(usableWidth / turnedWidth, usableHeight / turnedHeight);
  const fitZoom = Math.round(Math.log2(fitScale / originalImageScaleAtZoomZero(projection)));
  return { fitZoom, scaleAtZoomZero: fitScale / 2 ** fitZoom };
}

/** Latitude step of the North estimate: about 1 m, far below any map's detail yet well above float noise. */
const NORTH_PROBE_LATITUDE_DEGREES = 1e-5;

/**
 * Direction of geographic North on the original photo at pixel `[x, y]`, in degrees clockwise
 * from the photo's "up" (−y): the image of a short step North under `gpsToPixel`, taken as a
 * central difference around the pixel's GPS position. A rectified photo (oblique panorama,
 * homography + spline) has its own North at every pixel, so the angle depends on the pixel.
 * `null` where the model has no GPS position (beyond a panorama's horizon).
 */
export function northBearingOnImage(projection, x, y) {
  const gps = projection.pixelToGps(x, y);
  if (!gps || !Number.isFinite(gps[0]) || !Number.isFinite(gps[1])) return null;
  const northPixel = projection.gpsToPixel(gps[0] + NORTH_PROBE_LATITUDE_DEGREES, gps[1]);
  const southPixel = projection.gpsToPixel(gps[0] - NORTH_PROBE_LATITUDE_DEGREES, gps[1]);
  const stepX = northPixel[0] - southPixel[0];
  const stepY = northPixel[1] - southPixel[1];
  if (!Number.isFinite(stepX) || !Number.isFinite(stepY) || Math.hypot(stepX, stepY) < 1e-9) return null;
  return (Math.atan2(stepX, -stepY) * 180) / Math.PI;
}
