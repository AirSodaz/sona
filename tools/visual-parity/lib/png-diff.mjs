import zlib from 'node:zlib';

const PNG_SIGNATURE = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);

const CRC_TABLE = (() => {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) {
      c = (c & 1) ? (0xedb88320 ^ (c >>> 1)) : (c >>> 1);
    }
    table[n] = c >>> 0;
  }
  return table;
})();

function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) {
    c = CRC_TABLE[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}

function paethPredictor(a, b, c) {
  const p = a + b - c;
  const pa = Math.abs(p - a);
  const pb = Math.abs(p - b);
  const pc = Math.abs(p - c);
  if (pa <= pb && pa <= pc) return a;
  if (pb <= pc) return b;
  return c;
}

/**
 * Pure-Node PNG decoder supporting 8-bit Truecolor (2), Truecolor+Alpha (6),
 * Grayscale (0), Grayscale+Alpha (4), and Indexed (3) non-interlaced PNGs.
 * Always returns tightly packed RGBA Uint8Array.
 */
export function decodePng(buffer) {
  if (buffer.length < 8 || !buffer.subarray(0, 8).equals(PNG_SIGNATURE)) {
    throw new Error('Invalid PNG signature');
  }

  let offset = 8;
  let width = 0;
  let height = 0;
  let bitDepth = 0;
  let colorType = 0;
  let palette = null;
  let trns = null;
  const idatChunks = [];

  while (offset + 8 <= buffer.length) {
    const length = buffer.readUInt32BE(offset);
    const type = buffer.toString('ascii', offset + 4, offset + 8);
    const dataStart = offset + 8;
    const dataEnd = dataStart + length;
    const chunk = buffer.subarray(dataStart, dataEnd);
    offset = dataEnd + 4; // skip CRC

    if (type === 'IHDR') {
      width = chunk.readUInt32BE(0);
      height = chunk.readUInt32BE(4);
      bitDepth = chunk[8];
      colorType = chunk[9];
      const interlace = chunk[12];
      if (bitDepth !== 8 || interlace !== 0) {
        throw new Error(`Unsupported PNG bitDepth=${bitDepth}, interlace=${interlace}`);
      }
    } else if (type === 'PLTE') {
      palette = chunk;
    } else if (type === 'tRNS') {
      trns = chunk;
    } else if (type === 'IDAT') {
      idatChunks.push(chunk);
    } else if (type === 'IEND') {
      break;
    }
  }

  const bppMap = { 0: 1, 2: 3, 3: 1, 4: 2, 6: 4 };
  const bpp = bppMap[colorType];
  if (!bpp) {
    throw new Error(`Unsupported PNG colorType=${colorType}`);
  }

  const raw = zlib.inflateSync(Buffer.concat(idatChunks));
  const stride = width * bpp;
  const recon = new Uint8Array(height * stride);

  let inPos = 0;
  for (let y = 0; y < height; y++) {
    const filter = raw[inPos++];
    const rowStart = y * stride;
    for (let x = 0; x < stride; x++) {
      const val = raw[inPos++];
      const a = x >= bpp ? recon[rowStart + x - bpp] : 0;
      const b = y > 0 ? recon[rowStart - stride + x] : 0;
      const c = x >= bpp && y > 0 ? recon[rowStart - stride + x - bpp] : 0;
      let out = val;
      if (filter === 1) out = (val + a) & 0xff;
      else if (filter === 2) out = (val + b) & 0xff;
      else if (filter === 3) out = (val + ((a + b) >> 1)) & 0xff;
      else if (filter === 4) out = (val + paethPredictor(a, b, c)) & 0xff;
      recon[rowStart + x] = out;
    }
  }

  const data = new Uint8Array(width * height * 4);
  if (colorType === 6) {
    data.set(recon);
  } else if (colorType === 2) {
    for (let i = 0, j = 0; i < recon.length; i += 3, j += 4) {
      data[j] = recon[i];
      data[j + 1] = recon[i + 1];
      data[j + 2] = recon[i + 2];
      data[j + 3] = 255;
    }
  } else if (colorType === 0) {
    for (let i = 0, j = 0; i < recon.length; i++, j += 4) {
      const v = recon[i];
      data[j] = v;
      data[j + 1] = v;
      data[j + 2] = v;
      data[j + 3] = 255;
    }
  } else if (colorType === 4) {
    for (let i = 0, j = 0; i < recon.length; i += 2, j += 4) {
      const v = recon[i];
      data[j] = v;
      data[j + 1] = v;
      data[j + 2] = v;
      data[j + 3] = recon[i + 1];
    }
  } else if (colorType === 3 && palette) {
    for (let i = 0, j = 0; i < recon.length; i++, j += 4) {
      const idx = recon[i];
      data[j] = palette[idx * 3];
      data[j + 1] = palette[idx * 3 + 1];
      data[j + 2] = palette[idx * 3 + 2];
      data[j + 3] = trns && idx < trns.length ? trns[idx] : 255;
    }
  }

  return { width, height, data };
}

function makeChunk(type, payload) {
  const typeBuf = Buffer.from(type, 'ascii');
  const lenBuf = Buffer.alloc(4);
  lenBuf.writeUInt32BE(payload.length, 0);
  const crcInput = Buffer.concat([typeBuf, payload]);
  const crcBuf = Buffer.alloc(4);
  crcBuf.writeUInt32BE(crc32(crcInput), 0);
  return Buffer.concat([lenBuf, typeBuf, payload, crcBuf]);
}

/**
 * Pure-Node RGBA PNG encoder using Sub filter + zlib deflate.
 */
export function encodePng(width, height, data) {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  ihdr[10] = 0;
  ihdr[11] = 0;
  ihdr[12] = 0;

  const stride = width * 4;
  const raw = Buffer.alloc(height * (stride + 1));
  for (let y = 0; y < height; y++) {
    const outRow = y * (stride + 1);
    const inRow = y * stride;
    raw[outRow] = 1; // Sub filter
    for (let x = 0; x < stride; x++) {
      const left = x >= 4 ? data[inRow + x - 4] : 0;
      raw[outRow + 1 + x] = (data[inRow + x] - left) & 0xff;
    }
  }

  const compressed = zlib.deflateSync(raw, { level: 6 });
  return Buffer.concat([
    PNG_SIGNATURE,
    makeChunk('IHDR', ihdr),
    makeChunk('IDAT', compressed),
    makeChunk('IEND', Buffer.alloc(0)),
  ]);
}

function blend(c, a) {
  return 255 + (c - 255) * a;
}

function rgb2y(r, g, b) {
  return r * 0.29889531 + g * 0.58662247 + b * 0.11448223;
}
function rgb2i(r, g, b) {
  return r * 0.59597799 - g * 0.2741761 - b * 0.32180189;
}
function rgb2q(r, g, b) {
  return r * 0.21147017 - g * 0.52261711 + b * 0.31114694;
}

function colorDelta(img1, img2, k, m, yOnly) {
  let r1 = img1[k];
  let g1 = img1[k + 1];
  let b1 = img1[k + 2];
  let a1 = img1[k + 3];

  let r2 = img2[m];
  let g2 = img2[m + 1];
  let b2 = img2[m + 2];
  let a2 = img2[m + 3];

  if (a1 === a2 && r1 === r2 && g1 === g2 && b1 === b2) return 0;

  if (a1 < 255) {
    a1 /= 255;
    r1 = blend(r1, a1);
    g1 = blend(g1, a1);
    b1 = blend(b1, a1);
  }
  if (a2 < 255) {
    a2 /= 255;
    r2 = blend(r2, a2);
    g2 = blend(g2, a2);
    b2 = blend(b2, a2);
  }

  const y1 = rgb2y(r1, g1, b1);
  const y2 = rgb2y(r2, g2, b2);
  const y = y1 - y2;
  if (yOnly) return y;

  const i = rgb2i(r1, g1, b1) - rgb2i(r2, g2, b2);
  const q = rgb2q(r1, g1, b1) - rgb2q(r2, g2, b2);
  const delta = 0.5053 * y * y + 0.299 * i * i + 0.1957 * q * q;
  return y1 > y2 ? -delta : delta;
}

function hasManySiblings(img, x1, y1, width, height) {
  const x0 = Math.max(x1 - 1, 0);
  const y0 = Math.max(y1 - 1, 0);
  const x2 = Math.min(x1 + 1, width - 1);
  const y2 = Math.min(y1 + 1, height - 1);
  const pos = (y1 * width + x1) * 4;
  let zeroes = x1 === x0 || x1 === x2 || y1 === y0 || y1 === y2 ? 1 : 0;

  for (let x = x0; x <= x2; x++) {
    for (let y = y0; y <= y2; y++) {
      if (x === x1 && y === y1) continue;
      const p = (y * width + x) * 4;
      if (
        img[pos] === img[p] &&
        img[pos + 1] === img[p + 1] &&
        img[pos + 2] === img[p + 2] &&
        img[pos + 3] === img[p + 3]
      ) {
        zeroes++;
        if (zeroes > 2) return true;
      }
    }
  }
  return false;
}

function antialiased(img, x1, y1, width, height, img2) {
  const x0 = Math.max(x1 - 1, 0);
  const y0 = Math.max(y1 - 1, 0);
  const x2 = Math.min(x1 + 1, width - 1);
  const y2 = Math.min(y1 + 1, height - 1);
  const pos = (y1 * width + x1) * 4;
  let zeroes = x1 === x0 || x1 === x2 || y1 === y0 || y1 === y2 ? 1 : 0;
  let min = 0;
  let max = 0;
  let minX = 0;
  let minY = 0;
  let maxX = 0;
  let maxY = 0;

  for (let x = x0; x <= x2; x++) {
    for (let y = y0; y <= y2; y++) {
      if (x === x1 && y === y1) continue;
      const delta = colorDelta(img, img, pos, (y * width + x) * 4, true);
      if (delta === 0) {
        zeroes++;
        if (zeroes > 2) return false;
      } else if (delta < min) {
        min = delta;
        minX = x;
        minY = y;
      } else if (delta > max) {
        max = delta;
        maxX = x;
        maxY = y;
      }
    }
  }

  if (min === 0 || max === 0) return false;

  return (
    (hasManySiblings(img, minX, minY, width, height) &&
      hasManySiblings(img2, minX, minY, width, height)) ||
    (hasManySiblings(img, maxX, maxY, width, height) &&
      hasManySiblings(img2, maxX, maxY, width, height))
  );
}

/**
 * Anti-alias-aware YIQ pixel comparator (pixelmatch algorithm).
 * Returns `{ diffPixels, aaPixels, totalPixels, diffPercent, diffImage }`.
 */
export function diffImages(refImg, actualImg, options = {}) {
  const threshold = options.threshold ?? 0.1;
  const includeAA = options.includeAA ?? false;
  const width = Math.max(refImg.width, actualImg.width);
  const height = Math.max(refImg.height, actualImg.height);

  const normalize = (img) => {
    if (img.width === width && img.height === height) return img.data;
    const out = new Uint8Array(width * height * 4);
    out.fill(255);
    for (let y = 0; y < img.height; y++) {
      const srcOff = y * img.width * 4;
      const dstOff = y * width * 4;
      out.set(img.data.subarray(srcOff, srcOff + img.width * 4), dstOff);
    }
    return out;
  };

  const d1 = normalize(refImg);
  const d2 = normalize(actualImg);
  const diffData = new Uint8Array(width * height * 4);
  const maxDelta = 35215 * threshold * threshold;

  let diffPixels = 0;
  let aaPixels = 0;

  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const pos = (y * width + x) * 4;
      const delta = colorDelta(d1, d2, pos, pos, false);

      if (Math.abs(delta) > maxDelta) {
        const isAA =
          !includeAA &&
          (antialiased(d1, x, y, width, height, d2) || antialiased(d2, x, y, width, height, d1));
        if (isAA) {
          aaPixels++;
          // Soft amber tint for AA pixels
          diffData[pos] = 255;
          diffData[pos + 1] = 210;
          diffData[pos + 2] = 64;
          diffData[pos + 3] = 255;
        } else {
          diffPixels++;
          // High-contrast magenta/red heatmap for real visual diff
          diffData[pos] = 235;
          diffData[pos + 1] = 42;
          diffData[pos + 2] = 92;
          diffData[pos + 3] = 255;
        }
      } else {
        // Muted grayscale ghost of reference image for easy spatial orientation
        const yVal = Math.round(rgb2y(d1[pos], d1[pos + 1], d1[pos + 2]));
        const muted = Math.round(255 - (255 - yVal) * 0.22);
        diffData[pos] = muted;
        diffData[pos + 1] = muted;
        diffData[pos + 2] = muted;
        diffData[pos + 3] = 255;
      }
    }
  }

  const totalPixels = width * height;
  const diffPercent = Number(((diffPixels / totalPixels) * 100).toFixed(3));
  return {
    width,
    height,
    diffPixels,
    aaPixels,
    totalPixels,
    diffPercent,
    sizeMismatch: refImg.width !== actualImg.width || refImg.height !== actualImg.height,
    diffImage: { width, height, data: diffData },
    normalizedRef: { width, height, data: d1 },
    normalizedActual: { width, height, data: d2 },
  };
}

/**
 * Composes a 3-panel side-by-side PNG: [Tauri Reference | GPUI Actual | Diff Heatmap]
 * with 8px dark neutral separators so visual regressions jump out immediately.
 */
export function composeThreePanelSheet(refImg, actualImg, diffImg) {
  const w = refImg.width;
  const h = refImg.height;
  const gap = 8;
  const outW = w * 3 + gap * 2;
  const outData = new Uint8Array(outW * h * 4);

  // Fill separator gutters with neutral slate
  for (let i = 0; i < outData.length; i += 4) {
    outData[i] = 40;
    outData[i + 1] = 40;
    outData[i + 2] = 44;
    outData[i + 3] = 255;
  }

  const blit = (src, offsetX) => {
    for (let y = 0; y < h; y++) {
      const srcStart = y * w * 4;
      const dstStart = (y * outW + offsetX) * 4;
      outData.set(src.data.subarray(srcStart, srcStart + w * 4), dstStart);
    }
  };

  blit(refImg, 0);
  blit(actualImg, w + gap);
  blit(diffImg, (w + gap) * 2);

  return { width: outW, height: h, data: outData };
}

/**
 * Computes diff percentage inside a specific pixel rectangle `{ x, y, width, height }`.
 */
export function computeRegionDiff(refImg, actualImg, rect, options = {}) {
  const x0 = Math.max(0, Math.floor(rect.x));
  const y0 = Math.max(0, Math.floor(rect.y));
  const x1 = Math.min(refImg.width, Math.ceil(rect.x + rect.width));
  const y1 = Math.min(refImg.height, Math.ceil(rect.y + rect.height));
  const w = Math.max(0, x1 - x0);
  const h = Math.max(0, y1 - y0);
  if (w === 0 || h === 0) {
    return { diffPixels: 0, totalPixels: 0, diffPercent: 0 };
  }

  const crop = (img) => {
    const out = new Uint8Array(w * h * 4);
    for (let y = 0; y < h; y++) {
      const srcStart = ((y0 + y) * img.width + x0) * 4;
      const dstStart = y * w * 4;
      out.set(img.data.subarray(srcStart, srcStart + w * 4), dstStart);
    }
    return { width: w, height: h, data: out };
  };

  const res = diffImages(crop(refImg), crop(actualImg), options);
  return {
    diffPixels: res.diffPixels,
    totalPixels: res.totalPixels,
    diffPercent: res.diffPercent,
  };
}
