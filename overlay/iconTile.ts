// Windows can return a white glyph on a transparent, heavily padded tile.
// Sample each distinct logo once, even if the history contains many copies.
const size = 32;
const cache = new Map<string, ReturnType<typeof measure>>();

function measure(img: HTMLImageElement) {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  ctx.imageSmoothingQuality = "high";
  ctx.drawImage(img, 0, 0, size, size);
  const pixels = ctx.getImageData(0, 0, size, size).data;
  let weight = 0, brightness = 0, padding = size, darkest = 255;
  for (let i = 0; i < size * size; i++) {
    const offset = i * 4;
    const alpha = pixels[offset + 3];
    const luma = pixels[offset] * .213 + pixels[offset + 1] * .715 + pixels[offset + 2] * .072;
    weight += alpha;
    brightness += alpha * luma;
    if (alpha < 24) continue;
    const x = i % size, y = Math.floor(i / size);
    padding = Math.min(padding, x, y, size - 1 - x, size - 1 - y);
    darkest = Math.min(darkest, luma);
  }
  const coverage = weight / (size * size * 255);
  if (padding === size || (coverage > .99 && darkest > 248)) return;

  // Ignore rounded corners but require opaque pixels along all four sides.
  const opaque = (x: number, y: number) => pixels[(y * size + x) * 4 + 3] >= 240;
  let full = coverage >= .88;
  for (let i = 10; full && i < 22; i++) {
    full = opaque(i, 0) && opaque(i, size - 1) && opaque(0, i) && opaque(size - 1, i);
  }
  return {
    full,
    background: brightness < 145 * weight ? "light-tile" : "dark-tile",
    // Keep a pixel of breathing room and never enlarge small tray snapshots.
    scale: padding >= 4 && img.naturalWidth >= 64 ? Math.min(3, size / (size - 2 * padding + 2)) : 1,
  };
}

export function iconTile(img: HTMLImageElement, fitsTile: boolean) {
  const key = img.src;
  if (!cache.has(key)) {
    if (cache.size >= 64) cache.clear();
    cache.set(key, measure(img));
  }
  const icon = cache.get(key);
  if (!icon) return;
  return icon.full && fitsTile ? { background: "full-tile", scale: 1 } : icon;
}
