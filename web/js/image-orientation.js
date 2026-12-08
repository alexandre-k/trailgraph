/**
 * EXIF orientation is applied once, when a photo is loaded (the web counterpart of the backend's
 * `decode_oriented_image`). The photo is decoded upright with `createImageBitmap(file,
 * { imageOrientation: "from-image" })` and re-encoded without EXIF, so the calibration view, the
 * anchors, the uploaded JPEG, the on-device analysis and the photo overlay all share one upright
 * pixel space whether or not a given WebView honours EXIF in `<img>` and `drawImage`.
 */

/** Longest side kept for the normalized photo (scans upload ≤ 2048 px; the rest is headroom for zooming). */
export const MAX_NORMALIZED_PHOTO_SIDE = 4096;
// 0.92 blurred small map labels enough to lose 4 of 24 label boxes on the Gyoda board; 0.97 keeps all.
const NORMALIZED_JPEG_QUALITY = 0.97;

/** `{ width, height }` that fits `maxSide` while keeping the aspect ratio. */
export function fitWithinSide(width, height, maxSide = MAX_NORMALIZED_PHOTO_SIDE) {
  const scale = Math.min(1, maxSide / Math.max(width, height));
  return { width: Math.max(1, Math.round(width * scale)), height: Math.max(1, Math.round(height * scale)) };
}

function readFileAsDataUrl(file) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(reader.result);
    reader.onerror = () => reject(reader.error || new Error("could not read the image file"));
    reader.readAsDataURL(file);
  });
}

/**
 * Upright photo for `file`: `{ dataUrl, width, height, orientationApplied }`. Falls back to the
 * file's own bytes (`orientationApplied: false`, size unknown) where `createImageBitmap` cannot
 * decode it, leaving orientation to the browser's `<img>` handling.
 */
export async function loadUprightPhoto(file) {
  if (typeof createImageBitmap === "function") {
    let bitmap = null;
    try {
      bitmap = await createImageBitmap(file, { imageOrientation: "from-image" });
      const { width, height } = fitWithinSide(bitmap.width, bitmap.height);
      const canvas = document.createElement("canvas");
      canvas.width = width;
      canvas.height = height;
      const context = canvas.getContext("2d");
      context.fillStyle = "#FFFFFF";
      context.fillRect(0, 0, width, height);
      context.imageSmoothingQuality = "high";
      context.drawImage(bitmap, 0, 0, width, height);
      return { dataUrl: canvas.toDataURL("image/jpeg", NORMALIZED_JPEG_QUALITY), width, height, orientationApplied: true };
    } catch (decodeError) {
      console.warn("[photo] createImageBitmap could not decode the photo, using it as is:", decodeError && decodeError.message);
    } finally {
      if (bitmap && typeof bitmap.close === "function") bitmap.close();
    }
  }
  return { dataUrl: await readFileAsDataUrl(file), width: null, height: null, orientationApplied: false };
}
