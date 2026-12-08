/**
 * Clipboard access that works in the Capacitor app (native Clipboard plugin), on secure
 * web origins (async Clipboard API) and on plain-HTTP pages (execCommand copy fallback).
 */

/** Capacitor's native Clipboard plugin when running inside the Android app. */
export function nativeClipboardPlugin() {
  const capacitor = window.Capacitor;
  if (!capacitor || typeof capacitor.isNativePlatform !== "function") return null;
  if (!capacitor.isNativePlatform()) return null;
  return (capacitor.Plugins && capacitor.Plugins.Clipboard) || null;
}

export function isNativeApp() {
  const capacitor = window.Capacitor;
  return Boolean(
    capacitor && typeof capacitor.isNativePlatform === "function" && capacitor.isNativePlatform(),
  );
}

export function canReadClipboard() {
  return Boolean(
    nativeClipboardPlugin() ||
      (navigator.clipboard && typeof navigator.clipboard.readText === "function"),
  );
}

/** Clipboard text via the native plugin in the app, else the web Clipboard API. */
export async function readClipboardText() {
  const clipboardPlugin = nativeClipboardPlugin();
  if (clipboardPlugin) {
    const clipboardContent = await clipboardPlugin.read();
    return clipboardContent && typeof clipboardContent.value === "string"
      ? clipboardContent.value
      : "";
  }
  return navigator.clipboard.readText();
}

function copyWithTextareaFallback(text) {
  const textarea = document.createElement("textarea");
  textarea.value = text;
  textarea.setAttribute("readonly", "");
  textarea.style.position = "fixed";
  textarea.style.top = "-1000px";
  textarea.style.opacity = "0";
  document.body.appendChild(textarea);
  textarea.select();
  textarea.setSelectionRange(0, text.length);
  let copied = false;
  try {
    copied = document.execCommand("copy");
  } finally {
    textarea.remove();
  }
  if (!copied) throw new Error("copy command refused");
}

/** Put `text` on the clipboard. Rejects when every method is refused. */
export async function writeClipboardText(text) {
  const clipboardPlugin = nativeClipboardPlugin();
  if (clipboardPlugin) {
    await clipboardPlugin.write({ string: text });
    return;
  }
  if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
    try {
      await navigator.clipboard.writeText(text);
      return;
    } catch {
      /* fall through to the selection-based copy */
    }
  }
  copyWithTextareaFallback(text);
}
