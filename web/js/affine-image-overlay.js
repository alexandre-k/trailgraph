/**
 * Leaflet image layer placed by an affine (rotation + uniform scale) map from
 * image pixels to geography, instead of `L.imageOverlay`'s axis-aligned bounds.
 *
 * `L.imageOverlay(url, bounds)` stretches the image to the north-aligned bounding
 * box of its transformed corners, so any residual calibration rotation both
 * un-rotates and over-stretches the photo. Here the three projected corners
 * (top-left, top-right, bottom-left) drive a CSS `matrix()` in layer-pixel
 * space, recomputed on every zoom/viewreset and during zoom animation.
 */

import { computeImageLayerMatrix } from "./coord-math.js";

export const AffineImageOverlay = L.Layer.extend({
  options: {
    opacity: 1,
    pane: "overlayPane",
    className: "",
  },

  initialize(imageUrl, cornerLatLngs, imageSize, options) {
    this._imageUrl = imageUrl;
    this._topLeft = L.latLng(cornerLatLngs.topLeft);
    this._topRight = L.latLng(cornerLatLngs.topRight);
    this._bottomLeft = L.latLng(cornerLatLngs.bottomLeft);
    this._bottomRight = L.latLng(cornerLatLngs.bottomRight);
    this._imageWidth = imageSize.width;
    this._imageHeight = imageSize.height;
    L.setOptions(this, options);
  },

  onAdd() {
    if (!this._image) this._createImage();
    this.getPane().appendChild(this._image);
    this._reset();
  },

  onRemove() {
    L.DomUtil.remove(this._image);
  },

  getEvents() {
    const events = { zoom: this._reset, viewreset: this._reset };
    if (this._zoomAnimated) events.zoomanim = this._animateZoom;
    return events;
  },

  getBounds() {
    return L.latLngBounds([
      this._topLeft,
      this._topRight,
      this._bottomLeft,
      this._bottomRight,
    ]);
  },

  getElement() {
    return this._image;
  },

  setOpacity(opacity) {
    this.options.opacity = opacity;
    if (this._image) L.DomUtil.setOpacity(this._image, opacity);
    return this;
  },

  _createImage() {
    const image = L.DomUtil.create(
      "img",
      "leaflet-image-layer " +
        (this._zoomAnimated ? "leaflet-zoom-animated " : "") +
        (this.options.className || ""),
    );
    image.style.position = "absolute";
    image.style.left = "0";
    image.style.top = "0";
    image.style.width = this._imageWidth + "px";
    image.style.height = this._imageHeight + "px";
    image.style.maxWidth = "none";
    image.style.transformOrigin = "0 0";
    image.onselectstart = L.Util.falseFn;
    image.onmousemove = L.Util.falseFn;
    image.alt = "";
    image.src = this._imageUrl;
    L.DomUtil.setOpacity(image, this.options.opacity);
    this._image = image;
  },

  _applyLayerMatrix(projectLatLng) {
    if (!this._image) return;
    const matrix = computeImageLayerMatrix(
      projectLatLng(this._topLeft),
      projectLatLng(this._topRight),
      projectLatLng(this._bottomLeft),
      this._imageWidth,
      this._imageHeight,
    );
    this._image.style.transform =
      "matrix(" +
      [matrix.a, matrix.b, matrix.c, matrix.d, matrix.e, matrix.f].join(",") +
      ")";
  },

  _reset() {
    this._applyLayerMatrix((latLng) => this._map.latLngToLayerPoint(latLng));
  },

  _animateZoom(zoomEvent) {
    this._applyLayerMatrix((latLng) =>
      this._map._latLngToNewLayerPoint(latLng, zoomEvent.zoom, zoomEvent.center),
    );
  },
});

export function createAffineImageOverlay(imageUrl, cornerLatLngs, imageSize, options) {
  return new AffineImageOverlay(imageUrl, cornerLatLngs, imageSize, options);
}
