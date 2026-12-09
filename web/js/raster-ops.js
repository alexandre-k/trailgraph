/**
 * Pure raster helpers for on-device map analysis (standalone app without a backend).
 * Ports of the backend's building blocks (`src/classical.rs` `srgb_to_lab` / `box_blur`,
 * `src/band.rs` Otsu, exact distance transform, disk morphology, half-width histogram,
 * `src/map_region.rs` hole filling and connected components), working on typed arrays:
 * masks are `Uint8Array` (0 / 1), scalar planes `Float32Array`, both row-major `width × height`.
 */

/** `{ lightness, greenRed, blueYellow }` CIE Lab planes (D65) of an RGBA buffer. */
export function rgbaToLabPlanes(rgbaData, width, height) {
  const pixelCount = width * height;
  const lightness = new Float32Array(pixelCount);
  const greenRed = new Float32Array(pixelCount);
  const blueYellow = new Float32Array(pixelCount);
  const linearTable = new Float32Array(256);
  for (let value = 0; value < 256; value += 1) {
    const normalized = value / 255;
    linearTable[value] = normalized <= 0.04045 ? normalized / 12.92 : Math.pow((normalized + 0.055) / 1.055, 2.4);
  }
  const transfer = (component) => (component > 0.008856 ? Math.cbrt(component) : 7.787 * component + 16 / 116);
  for (let pixelIndex = 0; pixelIndex < pixelCount; pixelIndex += 1) {
    const offset = pixelIndex * 4;
    const red = linearTable[rgbaData[offset]];
    const green = linearTable[rgbaData[offset + 1]];
    const blue = linearTable[rgbaData[offset + 2]];
    const fx = transfer((0.4124 * red + 0.3576 * green + 0.1805 * blue) / 0.95047);
    const fy = transfer(0.2126 * red + 0.7152 * green + 0.0722 * blue);
    const fz = transfer((0.0193 * red + 0.1192 * green + 0.9505 * blue) / 1.08883);
    lightness[pixelIndex] = 116 * fy - 16;
    greenRed[pixelIndex] = 500 * (fx - fy);
    blueYellow[pixelIndex] = 200 * (fy - fz);
  }
  return { lightness, greenRed, blueYellow };
}

/** In-place separable box blur of radius `radius` with clamped edges (`box_blur`). */
export function boxBlur(values, width, height, radius) {
  if (radius <= 0 || width === 0 || height === 0) return values;
  const scratch = new Float32Array(width * height);
  const kernelSize = 2 * radius + 1;
  for (let y = 0; y < height; y += 1) {
    const rowStart = y * width;
    let accumulator = values[rowStart] * radius;
    for (let tap = 0; tap <= radius; tap += 1) accumulator += values[rowStart + Math.min(tap, width - 1)];
    for (let x = 0; x < width; x += 1) {
      scratch[rowStart + x] = accumulator / kernelSize;
      accumulator += values[rowStart + Math.min(x + radius + 1, width - 1)] - values[rowStart + Math.max(x - radius, 0)];
    }
  }
  for (let x = 0; x < width; x += 1) {
    let accumulator = scratch[x] * radius;
    for (let tap = 0; tap <= radius; tap += 1) accumulator += scratch[Math.min(tap, height - 1) * width + x];
    for (let y = 0; y < height; y += 1) {
      values[y * width + x] = accumulator / kernelSize;
      accumulator += scratch[Math.min(y + radius + 1, height - 1) * width + x] - scratch[Math.max(y - radius, 0) * width + x];
    }
  }
  return values;
}

/** Otsu threshold over 256 bins of `values`, or `null` for flat / tiny inputs (`otsu_threshold`). */
export function otsuThreshold(values) {
  let minValue = Infinity;
  let maxValue = -Infinity;
  for (let index = 0; index < values.length; index += 1) {
    if (values[index] < minValue) minValue = values[index];
    if (values[index] > maxValue) maxValue = values[index];
  }
  if (values.length < 16 || maxValue - minValue < 1e-3) return null;
  const binCount = 256;
  const binWidth = (maxValue - minValue) / binCount;
  const histogram = new Float64Array(binCount);
  for (let index = 0; index < values.length; index += 1) {
    histogram[Math.min(Math.floor((values[index] - minValue) / binWidth), binCount - 1)] += 1;
  }
  let total = 0;
  let totalMoment = 0;
  for (let bin = 0; bin < binCount; bin += 1) {
    total += histogram[bin];
    totalMoment += bin * histogram[bin];
  }
  let lowerCount = 0;
  let lowerMoment = 0;
  let bestBin = 0;
  let bestVariance = -1;
  for (let bin = 0; bin < binCount; bin += 1) {
    lowerCount += histogram[bin];
    lowerMoment += bin * histogram[bin];
    const upperCount = total - lowerCount;
    if (lowerCount === 0 || upperCount === 0) continue;
    const meanGap = lowerMoment / lowerCount - (totalMoment - lowerMoment) / upperCount;
    const variance = lowerCount * upperCount * meanGap * meanGap;
    if (variance > bestVariance) {
      bestVariance = variance;
      bestBin = bin;
    }
  }
  return minValue + (bestBin + 0.5) * binWidth;
}

function squaredDistance1d(input, output, length, parabolaSites, boundaries) {
  let rightmost = 0;
  parabolaSites[0] = 0;
  boundaries[0] = -Infinity;
  boundaries[1] = Infinity;
  for (let site = 1; site < length; site += 1) {
    for (;;) {
      const previous = parabolaSites[rightmost];
      const intersection =
        (input[site] + site * site - (input[previous] + previous * previous)) / (2 * (site - previous));
      if (intersection <= boundaries[rightmost] && rightmost > 0) {
        rightmost -= 1;
        continue;
      }
      if (intersection <= boundaries[rightmost]) {
        parabolaSites[0] = site;
        boundaries[0] = -Infinity;
        boundaries[1] = Infinity;
        break;
      }
      rightmost += 1;
      parabolaSites[rightmost] = site;
      boundaries[rightmost] = intersection;
      boundaries[rightmost + 1] = Infinity;
      break;
    }
  }
  let parabola = 0;
  for (let position = 0; position < length; position += 1) {
    while (boundaries[parabola + 1] < position) parabola += 1;
    const site = parabolaSites[parabola];
    const offset = position - site;
    output[position] = offset * offset + input[site];
  }
}

/**
 * Exact Euclidean distance (px) from every mask pixel to the nearest non-mask pixel, 0 outside
 * the mask (Felzenszwalb–Huttenlocher, `euclidean_distance_to_background`). A mask with no
 * background pixel yields very large distances.
 */
export function euclideanDistanceToBackground(mask, width, height) {
  const far = 1e12;
  const squared = new Float32Array(width * height);
  const longest = Math.max(width, height);
  const line = new Float32Array(longest);
  const transformed = new Float32Array(longest);
  const parabolaSites = new Int32Array(longest);
  const boundaries = new Float32Array(longest + 1);
  for (let x = 0; x < width; x += 1) {
    for (let y = 0; y < height; y += 1) line[y] = mask[y * width + x] ? far : 0;
    squaredDistance1d(line, transformed, height, parabolaSites, boundaries);
    for (let y = 0; y < height; y += 1) squared[y * width + x] = transformed[y];
  }
  for (let y = 0; y < height; y += 1) {
    const rowStart = y * width;
    for (let x = 0; x < width; x += 1) line[x] = squared[rowStart + x];
    squaredDistance1d(line, transformed, width, parabolaSites, boundaries);
    for (let x = 0; x < width; x += 1) squared[rowStart + x] = Math.sqrt(transformed[x]);
  }
  return squared;
}

/** Mask grown by a Euclidean radius (`dilate_mask`). */
export function dilateMask(mask, width, height, radius) {
  const complement = new Uint8Array(mask.length);
  for (let index = 0; index < mask.length; index += 1) complement[index] = mask[index] ? 0 : 1;
  const distanceToMask = euclideanDistanceToBackground(complement, width, height);
  const result = new Uint8Array(mask.length);
  for (let index = 0; index < mask.length; index += 1) {
    result[index] = mask[index] || distanceToMask[index] <= radius ? 1 : 0;
  }
  return result;
}

/** Mask shrunk by a Euclidean radius, the image border counting as background (`erode_mask`). */
export function erodeMask(mask, width, height, radius) {
  const paddedWidth = width + 2;
  const paddedHeight = height + 2;
  const padded = new Uint8Array(paddedWidth * paddedHeight);
  for (let y = 0; y < height; y += 1) {
    padded.set(mask.subarray(y * width, (y + 1) * width), (y + 1) * paddedWidth + 1);
  }
  const distanceInside = euclideanDistanceToBackground(padded, paddedWidth, paddedHeight);
  const result = new Uint8Array(mask.length);
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) {
      const index = y * width + x;
      result[index] = mask[index] && distanceInside[(y + 1) * paddedWidth + x + 1] > radius ? 1 : 0;
    }
  }
  return result;
}

/** Morphological closing with a Euclidean radius (`close_mask`). */
export function closeMask(mask, width, height, radius) {
  return erodeMask(dilateMask(mask, width, height, radius), width, height, radius);
}

function diskOffsets(radius) {
  const offsets = [];
  for (let offsetY = -radius; offsetY <= radius; offsetY += 1) {
    for (let offsetX = -radius; offsetX <= radius; offsetX += 1) {
      if (offsetX * offsetX + offsetY * offsetY <= radius * radius + radius) offsets.push([offsetX, offsetY]);
    }
  }
  return offsets;
}

/** Erosion by a small digital disk; pixels outside the image count as background (`erode_disk`). */
export function erodeDisk(mask, width, height, radius) {
  const offsets = diskOffsets(radius);
  const result = new Uint8Array(width * height);
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) {
      if (!mask[y * width + x]) continue;
      let keeps = true;
      for (let offsetIndex = 0; offsetIndex < offsets.length && keeps; offsetIndex += 1) {
        const neighborX = x + offsets[offsetIndex][0];
        const neighborY = y + offsets[offsetIndex][1];
        keeps =
          neighborX >= 0 && neighborY >= 0 && neighborX < width && neighborY < height && mask[neighborY * width + neighborX] === 1;
      }
      result[y * width + x] = keeps ? 1 : 0;
    }
  }
  return result;
}

/** Dilation by a small digital disk (`dilate_disk`). */
export function dilateDisk(mask, width, height, radius) {
  const offsets = diskOffsets(radius);
  const result = new Uint8Array(width * height);
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) {
      if (!mask[y * width + x]) continue;
      for (const [offsetX, offsetY] of offsets) {
        const neighborX = x + offsetX;
        const neighborY = y + offsetY;
        if (neighborX >= 0 && neighborY >= 0 && neighborX < width && neighborY < height) {
          result[neighborY * width + neighborX] = 1;
        }
      }
    }
  }
  return result;
}

/** Mask with every background region not connected to the image border filled (`fill_holes`). */
export function fillHoles(mask, width, height) {
  const reached = new Uint8Array(mask.length);
  const stack = [];
  const seed = (index) => {
    if (!mask[index] && !reached[index]) {
      reached[index] = 1;
      stack.push(index);
    }
  };
  for (let x = 0; x < width; x += 1) {
    seed(x);
    seed((height - 1) * width + x);
  }
  for (let y = 0; y < height; y += 1) {
    seed(y * width);
    seed(y * width + width - 1);
  }
  while (stack.length) {
    const index = stack.pop();
    const x = index % width;
    const y = (index - x) / width;
    if (x > 0) seed(index - 1);
    if (x + 1 < width) seed(index + 1);
    if (y > 0) seed(index - width);
    if (y + 1 < height) seed(index + width);
  }
  const result = new Uint8Array(mask.length);
  for (let index = 0; index < mask.length; index += 1) result[index] = reached[index] ? 0 : 1;
  return result;
}

/**
 * 8-connected components of a mask: `{ labels: Int32Array (-1 outside), components: [{ pixels, minX, minY, maxX, maxY }] }`.
 */
export function labelComponents(mask, width, height) {
  const labels = new Int32Array(mask.length).fill(-1);
  const components = [];
  const stack = [];
  for (let start = 0; start < mask.length; start += 1) {
    if (!mask[start] || labels[start] >= 0) continue;
    const componentId = components.length;
    const component = { pixels: [], minX: width, minY: height, maxX: 0, maxY: 0 };
    labels[start] = componentId;
    stack.push(start);
    while (stack.length) {
      const index = stack.pop();
      component.pixels.push(index);
      const x = index % width;
      const y = (index - x) / width;
      if (x < component.minX) component.minX = x;
      if (x > component.maxX) component.maxX = x;
      if (y < component.minY) component.minY = y;
      if (y > component.maxY) component.maxY = y;
      for (let offsetY = -1; offsetY <= 1; offsetY += 1) {
        const neighborY = y + offsetY;
        if (neighborY < 0 || neighborY >= height) continue;
        for (let offsetX = -1; offsetX <= 1; offsetX += 1) {
          const neighborX = x + offsetX;
          if (neighborX < 0 || neighborX >= width) continue;
          const neighbor = neighborY * width + neighborX;
          if (mask[neighbor] && labels[neighbor] < 0) {
            labels[neighbor] = componentId;
            stack.push(neighbor);
          }
        }
      }
    }
    components.push(component);
  }
  return { labels, components };
}

/** Clear components with fewer than `minArea` pixels (in place, `keep_large_components`). */
export function keepLargeComponents(mask, width, height, minArea) {
  for (const component of labelComponents(mask, width, height).components) {
    if (component.pixels.length < minArea) for (const index of component.pixels) mask[index] = 0;
  }
  return mask;
}

/** Clear components whose bounding box spans fewer than `minExtent` px (in place, `remove_small_components`). */
export function removeSmallComponents(mask, width, height, minExtent) {
  for (const component of labelComponents(mask, width, height).components) {
    const extent = Math.max(component.maxX - component.minX, component.maxY - component.minY) + 1;
    if (extent < minExtent) for (const index of component.pixels) mask[index] = 0;
  }
  return mask;
}

/**
 * Most common medial-axis half-width (0.5 px bins) of a stroke mask between the two limits,
 * or `null` with fewer than 50 medial samples (`dominant_half_width`).
 */
export function dominantHalfWidth(mask, width, height, minHalfWidth, maxHalfWidth) {
  const distance = euclideanDistanceToBackground(mask, width, height);
  const binWidth = 0.5;
  const firstBinStart = Math.floor(minHalfWidth) + 0.75;
  const binCount = Math.max(1, Math.ceil((maxHalfWidth - firstBinStart) / binWidth));
  const histogram = new Uint32Array(binCount);
  let medialCount = 0;
  for (let y = 1; y < height - 1; y += 1) {
    for (let x = 1; x < width - 1; x += 1) {
      const index = y * width + x;
      const value = distance[index];
      if (value < minHalfWidth || value > maxHalfWidth) continue;
      if (
        distance[index - width - 1] > value ||
        distance[index - width] > value ||
        distance[index - width + 1] > value ||
        distance[index - 1] > value ||
        distance[index + 1] > value ||
        distance[index + width - 1] > value ||
        distance[index + width] > value ||
        distance[index + width + 1] > value
      ) {
        continue;
      }
      const bin = Math.floor((value - firstBinStart) / binWidth);
      if (bin >= 0 && bin < binCount) {
        histogram[bin] += 1;
        medialCount += 1;
      }
    }
  }
  if (medialCount < 50) return null;
  let bestBin = 0;
  for (let bin = 1; bin < binCount; bin += 1) if (histogram[bin] > histogram[bestBin]) bestBin = bin;
  return firstBinStart + (bestBin + 0.5) * binWidth;
}

/** Mean of `values` where `mask` is set, or `null` (`masked_mean`). */
export function maskedMean(values, mask) {
  let count = 0;
  let sum = 0;
  for (let index = 0; index < values.length; index += 1) {
    if (mask[index]) {
      count += 1;
      sum += values[index];
    }
  }
  return count > 0 ? sum / count : null;
}

/** Local mean of `values` over masked pixels in a box of `radius`, `fallback` where too few (`masked_box_mean`). */
export function maskedBoxMean(values, mask, width, height, radius, fallback) {
  const weighted = new Float32Array(values.length);
  const weight = new Float32Array(values.length);
  for (let index = 0; index < values.length; index += 1) {
    if (mask[index]) {
      weighted[index] = values[index];
      weight[index] = 1;
    }
  }
  boxBlur(weighted, width, height, radius);
  boxBlur(weight, width, height, radius);
  const result = new Float32Array(values.length);
  for (let index = 0; index < values.length; index += 1) {
    result[index] = weight[index] > 0.02 ? weighted[index] / weight[index] : fallback;
  }
  return result;
}

/**
 * `output[i]` = min or max of `input[i - radius ..= i + radius]`, clipped to the line: van Herk /
 * Gil–Werman prefix and suffix runs, constant work per sample (`window_extreme_1d`).
 */
function windowExtreme1d(input, radius, takeMax, output) {
  const length = input.length;
  const pick = takeMax ? Math.max : Math.min;
  const block = 2 * radius + 1;
  const prefix = Float32Array.from(input);
  const suffix = Float32Array.from(input);
  for (let sample = 1; sample < length; sample += 1) {
    if (sample % block !== 0) prefix[sample] = pick(prefix[sample - 1], input[sample]);
  }
  for (let sample = length - 2; sample >= 0; sample -= 1) {
    if ((sample + 1) % block !== 0) suffix[sample] = pick(suffix[sample + 1], input[sample]);
  }
  for (let center = 0; center < length; center += 1) {
    const start = Math.max(0, center - radius);
    const end = Math.min(length - 1, center + radius);
    if (Math.floor(start / block) !== Math.floor(end / block)) output[center] = pick(suffix[start], prefix[end]);
    else if (start % block === 0) output[center] = prefix[end];
    else output[center] = suffix[start];
  }
}

/** Square-window minimum (`takeMax` false) or maximum filter of a value plane (`grey_extreme`). */
function greyExtreme(values, width, height, radius, takeMax) {
  const horizontal = new Float32Array(values.length);
  const rowOutput = new Float32Array(width);
  for (let y = 0; y < height; y += 1) {
    windowExtreme1d(values.subarray(y * width, (y + 1) * width), radius, takeMax, rowOutput);
    horizontal.set(rowOutput, y * width);
  }
  const result = new Float32Array(values.length);
  const column = new Float32Array(height);
  const columnOutput = new Float32Array(height);
  for (let x = 0; x < width; x += 1) {
    for (let y = 0; y < height; y += 1) column[y] = horizontal[y * width + x];
    windowExtreme1d(column, radius, takeMax, columnOutput);
    for (let y = 0; y < height; y += 1) result[y * width + x] = columnOutput[y];
  }
  return result;
}

/** Grey-level erosion (square window minimum) of a `Float32Array` plane (`grey_erode`). */
export function greyErode(values, width, height, radius) {
  return greyExtreme(values, width, height, radius, false);
}

/** Grey-level dilation (square window maximum) of a `Float32Array` plane (`grey_dilate`). */
export function greyDilate(values, width, height, radius) {
  return greyExtreme(values, width, height, radius, true);
}

/** Nearest-neighbour resample of a mask to another size. */
export function resampleMask(mask, width, height, targetWidth, targetHeight) {
  const result = new Uint8Array(targetWidth * targetHeight);
  for (let y = 0; y < targetHeight; y += 1) {
    const sourceY = Math.min(height - 1, Math.floor(((y + 0.5) * height) / targetHeight));
    for (let x = 0; x < targetWidth; x += 1) {
      const sourceX = Math.min(width - 1, Math.floor(((x + 0.5) * width) / targetWidth));
      result[y * targetWidth + x] = mask[sourceY * width + sourceX];
    }
  }
  return result;
}

/** `[minX, minY, maxX + 1, maxY + 1]` of the set pixels, or `null` (`mask_bounds`). */
export function maskBounds(mask, width, height) {
  let minX = Infinity;
  let minY = Infinity;
  let maxX = -1;
  let maxY = -1;
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) {
      if (!mask[y * width + x]) continue;
      if (x < minX) minX = x;
      if (x > maxX) maxX = x;
      if (y < minY) minY = y;
      if (y > maxY) maxY = y;
    }
  }
  return maxX >= 0 ? [minX, minY, maxX + 1, maxY + 1] : null;
}

/** Normalized triangle-filter taps for one axis (the `image` crate's `FilterType::Triangle`). */
function triangleTaps(sourceLength, targetLength) {
  const ratio = sourceLength / targetLength;
  const supportScale = Math.max(1, ratio);
  const sourceSupport = supportScale;
  const taps = [];
  for (let target = 0; target < targetLength; target += 1) {
    const sourceCenter = (target + 0.5) * ratio;
    const first = Math.min(Math.max(Math.floor(sourceCenter - sourceSupport), 0), sourceLength - 1);
    const end = Math.min(Math.max(Math.ceil(sourceCenter + sourceSupport), first + 1), sourceLength);
    const weights = [];
    let weightSum = 0;
    for (let source = first; source < end; source += 1) {
      const weight = Math.max(0, 1 - Math.abs((source - (sourceCenter - 0.5)) / supportScale));
      weights.push(weight);
      weightSum += weight;
    }
    taps.push({ first, weights: weights.map((weight) => weight / weightSum) });
  }
  return taps;
}

/**
 * RGBA resize with the backend's filter (`DynamicImage::resize(…, FilterType::Triangle)`: a
 * vertical pass kept in floats, then a horizontal pass rounded to bytes). Canvas downscaling
 * differs per WebView and changes the measured walkway width, which halves the walkway mask on
 * the Gyoda board; this keeps the on-device analysis image identical to the backend's.
 */
export function resampleRgbaTriangle(rgbaData, width, height, targetWidth, targetHeight) {
  if (targetWidth === width && targetHeight === height) return new Uint8ClampedArray(rgbaData);
  const verticalTaps = triangleTaps(height, targetHeight);
  const intermediate = new Float32Array(width * targetHeight * 4);
  for (let targetY = 0; targetY < targetHeight; targetY += 1) {
    const { first, weights } = verticalTaps[targetY];
    const rowOffset = targetY * width * 4;
    for (let tap = 0; tap < weights.length; tap += 1) {
      const weight = weights[tap];
      const sourceOffset = (first + tap) * width * 4;
      for (let channel = 0; channel < width * 4; channel += 1) {
        intermediate[rowOffset + channel] += rgbaData[sourceOffset + channel] * weight;
      }
    }
  }
  const horizontalTaps = triangleTaps(width, targetWidth);
  const output = new Uint8ClampedArray(targetWidth * targetHeight * 4);
  for (let y = 0; y < targetHeight; y += 1) {
    const sourceRow = y * width * 4;
    const targetRow = y * targetWidth * 4;
    for (let targetX = 0; targetX < targetWidth; targetX += 1) {
      const { first, weights } = horizontalTaps[targetX];
      for (let channel = 0; channel < 4; channel += 1) {
        let sum = 0;
        for (let tap = 0; tap < weights.length; tap += 1) sum += intermediate[sourceRow + (first + tap) * 4 + channel] * weights[tap];
        output[targetRow + targetX * 4 + channel] = Math.round(sum);
      }
    }
  }
  return output;
}

/** Size that fits `width × height` within `maxSide` (`resize_dimensions`, never upscaled). */
export function fitDimensionsWithin(width, height, maxSide) {
  if (Math.max(width, height) <= maxSide) return { width, height };
  const ratio = Math.min(maxSide / width, maxSide / height);
  return { width: Math.max(1, Math.round(width * ratio)), height: Math.max(1, Math.round(height * ratio)) };
}
