/* Offline QR Code image-to-text module for Kit Desenvolvedor.
 * Add <script src="devkit-qrcode.js"></script> after devkit.js in devkit.html. */
(function () {
  'use strict';

  // --- GF(256) & Reed-Solomon decoder (QR primitive 0x11d, generator base 0) ---
  const GF_EXP = new Uint8Array(512);
  const GF_LOG = new Uint8Array(256);
  (function initGF() {
    let x = 1;
    for (let i = 0; i < 255; i++) {
      GF_EXP[i] = x;
      GF_LOG[x] = i;
      x <<= 1;
      if (x & 0x100) x ^= 0x11d;
    }
    for (let i = 255; i < 512; i++) {
      GF_EXP[i] = GF_EXP[i - 255];
    }
  })();

  function gfMul(a, b) {
    if (a === 0 || b === 0) return 0;
    return GF_EXP[GF_LOG[a] + GF_LOG[b]];
  }

  function gfInv(a) {
    if (a === 0) throw new Error('GF(256) zero inverse');
    return GF_EXP[255 - GF_LOG[a]];
  }

  function polyEval(p, x) {
    if (x === 0) return p[p.length - 1];
    let y = p[0];
    for (let i = 1; i < p.length; i++) {
      y = gfMul(y, x) ^ p[i];
    }
    return y;
  }

  function polyTrim(p) {
    let i = 0;
    while (i < p.length - 1 && p[i] === 0) i++;
    return i === 0 ? p : p.slice(i);
  }

  function polyAdd(a, b) {
    const len = Math.max(a.length, b.length);
    const out = new Uint8Array(len);
    for (let i = 0; i < a.length; i++) out[len - a.length + i] ^= a[i];
    for (let i = 0; i < b.length; i++) out[len - b.length + i] ^= b[i];
    return polyTrim(out);
  }

  function polyMul(a, b) {
    const out = new Uint8Array(a.length + b.length - 1);
    for (let i = 0; i < a.length; i++) {
      if (a[i] === 0) continue;
      for (let j = 0; j < b.length; j++) {
        out[i + j] ^= gfMul(a[i], b[j]);
      }
    }
    return polyTrim(out);
  }

  function rsDecode(received, ecCount) {
    const poly = new Uint8Array(received);
    const syndromes = new Uint8Array(ecCount);
    let hasError = false;
    for (let i = 0; i < ecCount; i++) {
      const ev = polyEval(poly, GF_EXP[i]);
      syndromes[ecCount - 1 - i] = ev;
      if (ev !== 0) hasError = true;
    }
    if (!hasError) return poly;

    let rLast = new Uint8Array(ecCount + 1);
    rLast[0] = 1;
    let r = polyTrim(syndromes);
    let tLast = new Uint8Array([0]);
    let t = new Uint8Array([1]);
    const half = ecCount >> 1;

    while (r.length - 1 >= half) {
      const rLastLast = rLast;
      const tLastLast = tLast;
      rLast = r;
      tLast = t;

      if (rLast.length === 1 && rLast[0] === 0) return null;
      r = new Uint8Array(rLastLast);
      let q = new Uint8Array(1);
      const denomLeadInv = gfInv(rLast[0]);

      while (r.length >= rLast.length && !(r.length === 1 && r[0] === 0)) {
        const degDiff = r.length - rLast.length;
        const scale = gfMul(r[0], denomLeadInv);
        const term = new Uint8Array(degDiff + 1);
        term[0] = scale;
        q = polyAdd(q, term);

        const scaled = new Uint8Array(rLast.length + degDiff);
        for (let i = 0; i < rLast.length; i++) {
          scaled[i] = gfMul(rLast[i], scale);
        }
        r = polyAdd(r, scaled);
      }

      t = polyAdd(polyMul(q, tLast), tLastLast);
      if (r.length >= rLast.length) return null;
    }

    const sigmaTildeAtZero = t[t.length - 1];
    if (sigmaTildeAtZero === 0) return null;
    const inv = gfInv(sigmaTildeAtZero);

    const sigma = new Uint8Array(t.length);
    for (let i = 0; i < t.length; i++) sigma[i] = gfMul(t[i], inv);
    const omega = new Uint8Array(r.length);
    for (let i = 0; i < r.length; i++) omega[i] = gfMul(r[i], inv);

    const numErrors = sigma.length - 1;
    const errorLocs = [];
    if (numErrors === 1) {
      if (sigma[0] === 0) return null;
      errorLocs.push(sigma[0]);
    } else {
      for (let i = 1; i < 256 && errorLocs.length < numErrors; i++) {
        if (polyEval(sigma, i) === 0) {
          errorLocs.push(gfInv(i));
        }
      }
      if (errorLocs.length !== numErrors) return null;
    }

    for (let i = 0; i < numErrors; i++) {
      const xInv = gfInv(errorLocs[i]);
      let denom = 1;
      for (let j = 0; j < numErrors; j++) {
        if (i === j) continue;
        const term = gfMul(errorLocs[j], xInv);
        const termPlus1 = (term & 1) === 0 ? (term | 1) : (term & ~1);
        denom = gfMul(denom, termPlus1);
      }
      const mag = gfMul(polyEval(omega, xInv), gfInv(denom));
      const pos = poly.length - 1 - GF_LOG[errorLocs[i]];
      if (pos < 0 || pos >= poly.length) return null;
      poly[pos] ^= mag;
    }
    return poly;
  }

  // --- QR Code specification tables (Versions 1..40) ---
  const ALIGNMENT_COORDS = [
    [], [], [6, 18], [6, 22], [6, 26], [6, 30], [6, 34],
    [6, 22, 38], [6, 24, 42], [6, 26, 46], [6, 28, 50], [6, 30, 54], [6, 32, 58], [6, 34, 62],
    [6, 26, 46, 66], [6, 26, 48, 70], [6, 26, 50, 74], [6, 30, 54, 78], [6, 30, 56, 82], [6, 30, 58, 86], [6, 34, 62, 90],
    [6, 28, 50, 72, 94], [6, 26, 50, 74, 98], [6, 30, 54, 78, 102], [6, 28, 54, 80, 106], [6, 32, 58, 84, 110], [6, 30, 58, 86, 114], [6, 34, 62, 90, 118],
    [6, 26, 50, 74, 98, 122], [6, 30, 54, 78, 102, 126], [6, 26, 52, 78, 104, 130], [6, 30, 56, 82, 108, 134], [6, 34, 60, 86, 112, 138], [6, 30, 58, 86, 114, 142], [6, 34, 62, 90, 118, 146],
    [6, 30, 54, 78, 102, 126, 150], [6, 24, 50, 76, 102, 128, 154], [6, 28, 54, 80, 106, 132, 158], [6, 32, 58, 84, 110, 136, 162], [6, 26, 54, 82, 110, 138, 166], [6, 30, 58, 86, 114, 142, 170]
  ];

  // Compact RS block specs: [ecCodewordsPerBlock, [blockCount1, dataCW1], [blockCount2, dataCW2]?]
  // Order per version: [L, M, Q, H] (ecLevel index: 0=M, 1=L, 2=H, 3=Q -> mapped via EC_ORDER)
  const RS_SPECS = [
    null,
    [[7, [1, 19]], [10, [1, 16]], [13, [1, 13]], [17, [1, 9]]],
    [[10, [1, 34]], [16, [1, 28]], [22, [1, 22]], [28, [1, 16]]],
    [[15, [1, 55]], [26, [1, 44]], [18, [2, 17]], [22, [2, 13]]],
    [[20, [1, 80]], [18, [2, 32]], [26, [2, 24]], [16, [4, 9]]],
    [[26, [1, 108]], [24, [2, 43]], [18, [2, 15], [2, 16]], [22, [2, 11], [2, 12]]],
    [[18, [2, 68]], [16, [4, 27]], [24, [4, 19]], [28, [4, 15]]],
    [[20, [2, 78]], [18, [4, 31]], [18, [2, 14], [4, 15]], [26, [4, 13], [1, 14]]],
    [[24, [2, 97]], [22, [2, 38], [2, 39]], [22, [4, 18], [2, 19]], [26, [4, 14], [2, 15]]],
    [[30, [2, 116]], [22, [3, 36], [2, 37]], [20, [4, 16], [4, 17]], [24, [4, 12], [4, 13]]],
    [[18, [2, 68], [2, 69]], [26, [4, 43], [1, 44]], [24, [6, 19], [2, 20]], [28, [6, 15], [2, 16]]],
    [[20, [4, 81]], [30, [1, 50], [4, 51]], [28, [4, 22], [4, 23]], [24, [3, 12], [8, 13]]],
    [[24, [2, 92], [2, 93]], [22, [6, 36], [2, 37]], [26, [4, 20], [6, 21]], [28, [7, 14], [4, 15]]],
    [[26, [4, 107]], [22, [8, 37], [1, 38]], [24, [8, 20], [4, 21]], [22, [12, 11], [4, 12]]],
    [[30, [3, 115], [1, 116]], [24, [4, 40], [5, 41]], [20, [11, 16], [5, 17]], [24, [11, 12], [5, 13]]],
    [[22, [5, 87], [1, 88]], [24, [5, 41], [5, 42]], [30, [5, 24], [7, 25]], [24, [11, 12], [7, 13]]],
    [[24, [5, 98], [1, 99]], [28, [7, 45], [3, 46]], [24, [15, 19], [2, 20]], [30, [3, 15], [13, 16]]],
    [[28, [1, 107], [5, 108]], [28, [10, 46], [1, 47]], [28, [1, 22], [15, 23]], [28, [2, 14], [17, 15]]],
    [[30, [5, 120], [1, 121]], [26, [9, 43], [4, 44]], [28, [17, 22], [1, 23]], [28, [2, 14], [19, 15]]],
    [[28, [3, 113], [4, 114]], [26, [3, 44], [11, 45]], [26, [17, 21], [4, 22]], [26, [9, 13], [16, 14]]],
    [[28, [3, 107], [5, 108]], [26, [3, 41], [13, 42]], [30, [15, 24], [5, 25]], [28, [15, 15], [10, 16]]],
    [[28, [4, 116], [4, 117]], [26, [17, 42]], [28, [17, 22], [6, 23]], [30, [19, 16], [6, 17]]],
    [[28, [2, 111], [7, 112]], [28, [17, 46]], [30, [7, 24], [16, 25]], [24, [34, 13]]],
    [[30, [4, 121], [5, 122]], [28, [4, 47], [14, 48]], [30, [11, 24], [14, 25]], [30, [16, 15], [14, 16]]],
    [[30, [6, 117], [4, 118]], [28, [6, 45], [14, 46]], [30, [11, 24], [16, 25]], [30, [30, 16], [2, 17]]],
    [[26, [8, 106], [4, 107]], [28, [8, 47], [13, 48]], [30, [7, 24], [22, 25]], [30, [22, 15], [13, 16]]],
    [[28, [10, 114], [2, 115]], [28, [19, 46], [4, 47]], [28, [28, 22], [6, 23]], [30, [33, 16], [4, 17]]],
    [[30, [8, 122], [4, 123]], [28, [22, 45], [3, 46]], [30, [8, 23], [26, 24]], [30, [12, 15], [28, 16]]],
    [[30, [3, 117], [10, 118]], [28, [3, 45], [23, 46]], [30, [4, 24], [31, 25]], [30, [11, 15], [31, 16]]],
    [[30, [7, 116], [7, 117]], [28, [21, 45], [7, 46]], [30, [1, 23], [37, 24]], [30, [19, 15], [26, 16]]],
    [[30, [5, 115], [10, 116]], [28, [19, 47], [10, 48]], [30, [15, 24], [25, 25]], [30, [23, 15], [25, 16]]],
    [[30, [13, 115], [3, 116]], [28, [2, 46], [29, 47]], [30, [42, 24], [1, 25]], [30, [23, 15], [28, 16]]],
    [[30, [17, 115]], [28, [10, 46], [23, 47]], [30, [10, 24], [35, 25]], [30, [19, 15], [35, 16]]],
    [[30, [17, 115], [1, 116]], [28, [14, 46], [21, 47]], [30, [29, 24], [19, 25]], [30, [11, 15], [46, 16]]],
    [[30, [13, 115], [6, 116]], [28, [14, 46], [23, 47]], [30, [44, 24], [7, 25]], [30, [59, 16], [1, 17]]],
    [[30, [12, 121], [7, 122]], [28, [12, 47], [26, 48]], [30, [39, 24], [14, 25]], [30, [22, 15], [41, 16]]],
    [[30, [6, 121], [14, 122]], [28, [6, 47], [34, 48]], [30, [46, 24], [10, 25]], [30, [2, 15], [64, 16]]],
    [[30, [17, 122], [4, 123]], [28, [29, 46], [14, 47]], [30, [49, 24], [10, 25]], [30, [24, 15], [46, 16]]],
    [[30, [4, 122], [18, 123]], [28, [13, 46], [32, 47]], [30, [48, 24], [14, 25]], [30, [42, 15], [32, 16]]],
    [[30, [20, 117], [4, 118]], [28, [40, 47], [7, 48]], [30, [43, 24], [22, 25]], [30, [10, 15], [67, 16]]],
    [[30, [19, 118], [6, 119]], [28, [18, 47], [31, 48]], [30, [34, 24], [34, 25]], [30, [20, 15], [61, 16]]]
  ];

  // Format info lookup: [masked15Bits, raw5Bits]
  const FORMAT_LOOKUP = [
    [0x5412, 0x00], [0x5125, 0x01], [0x5E7C, 0x02], [0x5B4B, 0x03],
    [0x45F9, 0x04], [0x40CE, 0x05], [0x4F97, 0x06], [0x4AA0, 0x07],
    [0x77C4, 0x08], [0x72F3, 0x09], [0x7DAA, 0x0A], [0x789D, 0x0B],
    [0x662F, 0x0C], [0x6318, 0x0D], [0x6C41, 0x0E], [0x6976, 0x0F],
    [0x1689, 0x10], [0x13BE, 0x11], [0x1CE7, 0x12], [0x19D0, 0x13],
    [0x0762, 0x14], [0x0255, 0x15], [0x0D0C, 0x16], [0x083B, 0x17],
    [0x355F, 0x18], [0x3068, 0x19], [0x3F31, 0x1A], [0x3A06, 0x1B],
    [0x24B4, 0x1C], [0x2183, 0x1D], [0x2EDA, 0x1E], [0x2BED, 0x1F]
  ];

  // Version info (Versions 7..40)
  const VERSION_DECODE_INFO = [
    0x07C94, 0x085BC, 0x09A99, 0x0A4D3, 0x0BBF6, 0x0C762, 0x0D847, 0x0E60D,
    0x0F928, 0x10B78, 0x1145D, 0x12A17, 0x13532, 0x149A6, 0x15683, 0x168C9,
    0x177EC, 0x18EC4, 0x191E1, 0x1AFAB, 0x1B08E, 0x1CC1A, 0x1D33F, 0x1ED75,
    0x1F250, 0x209D5, 0x216F0, 0x228BA, 0x2379F, 0x24B0B, 0x2542E, 0x26A64,
    0x27541, 0x28C69
  ];

  const ALPHANUM_TABLE = '0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:';

  function bitCount(n) {
    let c = 0;
    while (n) {
      n &= n - 1;
      c++;
    }
    return c;
  }

  function decodeFormatBits(bitsA, bitsB) {
    let bestDist = 4;
    let bestRaw = -1;
    for (let i = 0; i < FORMAT_LOOKUP.length; i++) {
      const target = FORMAT_LOOKUP[i][0];
      if (target === bitsA || target === bitsB) {
        bestRaw = FORMAT_LOOKUP[i][1];
        bestDist = 0;
        break;
      }
      const d1 = bitCount(bitsA ^ target);
      if (d1 < bestDist) {
        bestDist = d1;
        bestRaw = FORMAT_LOOKUP[i][1];
      }
      if (bitsB !== bitsA) {
        const d2 = bitCount(bitsB ^ target);
        if (d2 < bestDist) {
          bestDist = d2;
          bestRaw = FORMAT_LOOKUP[i][1];
        }
      }
    }
    if (bestRaw < 0) return null;
    // 2-bit EC indicator: 00=M, 01=L, 10=H, 11=Q -> map to RS_SPECS index [L=0, M=1, Q=2, H=3]
    const ecRaw = (bestRaw >> 3) & 0x3;
    const ecMap = [1, 0, 3, 2];
    return { ecIndex: ecMap[ecRaw], mask: bestRaw & 0x7 };
  }

  function decodeVersionBits(bits) {
    let bestDist = 4;
    let bestVer = -1;
    for (let i = 0; i < VERSION_DECODE_INFO.length; i++) {
      const d = bitCount(bits ^ VERSION_DECODE_INFO[i]);
      if (d < bestDist) {
        bestDist = d;
        bestVer = i + 7;
      }
    }
    return bestVer;
  }

  function maskCondition(mask, row, col) {
    switch (mask) {
      case 0: return ((row + col) & 1) === 0;
      case 1: return (row & 1) === 0;
      case 2: return col % 3 === 0;
      case 3: return (row + col) % 3 === 0;
      case 4: return (((row >> 1) + Math.floor(col / 3)) & 1) === 0;
      case 5: return ((row * col) % 2) + ((row * col) % 3) === 0;
      case 6: return ((((row * col) % 2) + ((row * col) % 3)) & 1) === 0;
      case 7: return ((((row + col) & 1) + ((row * col) % 3)) & 1) === 0;
      default: return false;
    }
  }

  function buildFunctionMask(version, dim) {
    const fn = new Uint8Array(dim * dim);
    const markRect = (x0, y0, w, h) => {
      const x1 = Math.min(dim, x0 + w);
      const y1 = Math.min(dim, y0 + h);
      for (let y = Math.max(0, y0); y < y1; y++) {
        for (let x = Math.max(0, x0); x < x1; x++) {
          fn[y * dim + x] = 1;
        }
      }
    };
    // Finders + separators + format areas
    markRect(0, 0, 9, 9);
    markRect(dim - 8, 0, 8, 9);
    markRect(0, dim - 8, 9, 8);

    // Alignment patterns
    const centers = ALIGNMENT_COORDS[version];
    for (let i = 0; i < centers.length; i++) {
      for (let j = 0; j < centers.length; j++) {
        const cx = centers[i];
        const cy = centers[j];
        if ((cx < 9 && cy < 9) || (cx >= dim - 8 && cy < 9) || (cx < 9 && cy >= dim - 8)) continue;
        markRect(cx - 2, cy - 2, 5, 5);
      }
    }

    // Timing lines
    markRect(6, 0, 1, dim);
    markRect(0, 6, dim, 1);

    // Version info
    if (version >= 7) {
      markRect(dim - 11, 0, 3, 6);
      markRect(0, dim - 11, 6, 3);
    }
    return fn;
  }

  function readFormatPair(matrix, dim) {
    const get = (x, y) => matrix[y * dim + x];
    let bits1 = 0;
    for (let x = 0; x <= 5; x++) bits1 = (bits1 << 1) | get(x, 8);
    bits1 = (bits1 << 1) | get(7, 8);
    bits1 = (bits1 << 1) | get(8, 8);
    bits1 = (bits1 << 1) | get(8, 7);
    for (let y = 5; y >= 0; y--) bits1 = (bits1 << 1) | get(8, y);

    let bits2 = 0;
    for (let y = dim - 1; y >= dim - 7; y--) bits2 = (bits2 << 1) | get(8, y);
    for (let x = dim - 8; x < dim; x++) bits2 = (bits2 << 1) | get(x, 8);

    return [bits1, bits2];
  }

  function decodeDataBytes(dataBytes, version) {
    let bitPos = 0;
    const totalBits = dataBytes.length * 8;
    const readBits = (n) => {
      if (bitPos + n > totalBits) return -1;
      let val = 0;
      for (let i = 0; i < n; i++) {
        const byteIdx = bitPos >> 3;
        const bitOffset = 7 - (bitPos & 7);
        val = (val << 1) | ((dataBytes[byteIdx] >> bitOffset) & 1);
        bitPos++;
      }
      return val;
    };

    const countBitsForMode = (mode) => {
      if (mode === 1) return version <= 9 ? 10 : version <= 26 ? 12 : 14;
      if (mode === 2) return version <= 9 ? 9 : version <= 26 ? 11 : 13;
      if (mode === 4) return version <= 9 ? 8 : 16;
      if (mode === 8) return version <= 9 ? 8 : version <= 26 ? 10 : 12;
      return 0;
    };

    const chunks = [];
    let eciEncoding = null;

    while (totalBits - bitPos >= 4) {
      const mode = readBits(4);
      if (mode === 0) break;

      if (mode === 3) {
        // Structured append: skip 16-bit sequence + parity header
        if (readBits(16) < 0) return null;
        continue;
      }

      if (mode === 5 || mode === 9) {
        // FNC1 markers
        if (mode === 9 && readBits(8) < 0) return null;
        continue;
      }

      if (mode === 7) {
        // ECI assignment
        const first = readBits(8);
        if (first < 0) return null;
        let eciVal = first;
        if ((first & 0x80) !== 0) {
          if ((first & 0xC0) === 0x80) {
            const second = readBits(8);
            if (second < 0) return null;
            eciVal = ((first & 0x3F) << 8) | second;
          } else if ((first & 0xE0) === 0xC0) {
            const rest = readBits(16);
            if (rest < 0) return null;
            eciVal = ((first & 0x1F) << 16) | rest;
          }
        }
        if (eciVal === 26) eciEncoding = 'utf-8';
        else if (eciVal === 3) eciEncoding = 'iso-8859-1';
        continue;
      }

      const countBits = countBitsForMode(mode);
      if (countBits === 0) return null;
      const count = readBits(countBits);
      if (count < 0) return null;

      if (mode === 1) {
        // Numeric
        let left = count;
        while (left >= 3) {
          const v = readBits(10);
          if (v < 0 || v >= 1000) return null;
          chunks.push(String(v).padStart(3, '0'));
          left -= 3;
        }
        if (left === 2) {
          const v = readBits(7);
          if (v < 0 || v >= 100) return null;
          chunks.push(String(v).padStart(2, '0'));
        } else if (left === 1) {
          const v = readBits(4);
          if (v < 0 || v >= 10) return null;
          chunks.push(String(v));
        }
      } else if (mode === 2) {
        // Alphanumeric
        let left = count;
        while (left >= 2) {
          const v = readBits(11);
          if (v < 0) return null;
          const c1 = Math.floor(v / 45);
          const c2 = v % 45;
          if (c1 >= ALPHANUM_TABLE.length || c2 >= ALPHANUM_TABLE.length) return null;
          chunks.push(ALPHANUM_TABLE[c1] + ALPHANUM_TABLE[c2]);
          left -= 2;
        }
        if (left === 1) {
          const v = readBits(6);
          if (v < 0 || v >= ALPHANUM_TABLE.length) return null;
          chunks.push(ALPHANUM_TABLE[v]);
        }
      } else if (mode === 4) {
        // Byte mode
        const bytes = new Uint8Array(count);
        for (let i = 0; i < count; i++) {
          const b = readBits(8);
          if (b < 0) return null;
          bytes[i] = b;
        }
        if (eciEncoding === 'iso-8859-1') {
          chunks.push(new TextDecoder('iso-8859-1').decode(bytes));
        } else {
          try {
            chunks.push(new TextDecoder('utf-8', { fatal: true }).decode(bytes));
          } catch (_) {
            chunks.push(new TextDecoder('iso-8859-1').decode(bytes));
          }
        }
      } else if (mode === 8) {
        // Kanji mode (13 bits per double-byte Shift-JIS char)
        const sjis = new Uint8Array(count * 2);
        for (let i = 0; i < count; i++) {
          const twoBytes = readBits(13);
          if (twoBytes < 0) return null;
          let assembled = ((twoBytes / 0x0C0) << 8) | (twoBytes % 0x0C0);
          assembled += assembled < 0x01F00 ? 0x08140 : 0x0C140;
          sjis[i * 2] = (assembled >> 8) & 0xFF;
          sjis[i * 2 + 1] = assembled & 0xFF;
        }
        try {
          chunks.push(new TextDecoder('shift_jis').decode(sjis));
        } catch (_) {
          return null;
        }
      } else {
        return null;
      }
    }

    return chunks.join('');
  }

  function decodeMatrix(matrix, dim) {
    let version = (dim - 17) / 4;
    if (!Number.isInteger(version) || version < 1 || version > 40) return null;

    if (version >= 7) {
      let vBits1 = 0;
      for (let j = 5; j >= 0; j--) {
        for (let i = dim - 9; i >= dim - 11; i--) {
          vBits1 = (vBits1 << 1) | matrix[j * dim + i];
        }
      }
      let vBits2 = 0;
      for (let i = 5; i >= 0; i--) {
        for (let j = dim - 9; j >= dim - 11; j--) {
          vBits2 = (vBits2 << 1) | matrix[j * dim + i];
        }
      }
      const dv = decodeVersionBits(vBits1) > 0 ? decodeVersionBits(vBits1) : decodeVersionBits(vBits2);
      if (dv >= 7 && dv <= 40 && dv * 4 + 17 === dim) {
        version = dv;
      }
    }

    const [f1, f2] = readFormatPair(matrix, dim);
    const fmt = decodeFormatBits(f1, f2);
    if (!fmt) return null;

    const fnMask = buildFunctionMask(version, dim);
    const rawCodewords = [];
    let curByte = 0;
    let bitCountAcc = 0;
    let readingUp = true;

    for (let col = dim - 1; col > 0; col -= 2) {
      if (col === 6) col--;
      for (let step = 0; step < dim; step++) {
        const y = readingUp ? dim - 1 - step : step;
        for (let offset = 0; offset < 2; offset++) {
          const x = col - offset;
          const idx = y * dim + x;
          if (fnMask[idx]) continue;
          let bit = matrix[idx];
          if (maskCondition(fmt.mask, y, x)) bit ^= 1;
          curByte = (curByte << 1) | bit;
          bitCountAcc++;
          if (bitCountAcc === 8) {
            rawCodewords.push(curByte);
            curByte = 0;
            bitCountAcc = 0;
          }
        }
      }
      readingUp = !readingUp;
    }

    const spec = RS_SPECS[version][fmt.ecIndex];
    const ecPerBlock = spec[0];
    const blocks = [];
    for (let g = 1; g < spec.length; g++) {
      const [numBlocks, dataCW] = spec[g];
      for (let b = 0; b < numBlocks; b++) {
        blocks.push({ dataCW, codewords: new Uint8Array(dataCW + ecPerBlock) });
      }
    }

    const maxDataCW = blocks[blocks.length - 1].dataCW;
    let cwIdx = 0;
    for (let i = 0; i < maxDataCW; i++) {
      for (let b = 0; b < blocks.length; b++) {
        if (i < blocks[b].dataCW) {
          if (cwIdx >= rawCodewords.length) return null;
          blocks[b].codewords[i] = rawCodewords[cwIdx++];
        }
      }
    }
    for (let i = 0; i < ecPerBlock; i++) {
      for (let b = 0; b < blocks.length; b++) {
        if (cwIdx >= rawCodewords.length) return null;
        blocks[b].codewords[blocks[b].dataCW + i] = rawCodewords[cwIdx++];
      }
    }

    const allData = [];
    for (let b = 0; b < blocks.length; b++) {
      const corrected = rsDecode(blocks[b].codewords, ecPerBlock);
      if (!corrected) return null;
      for (let i = 0; i < blocks[b].dataCW; i++) {
        allData.push(corrected[i]);
      }
    }

    return decodeDataBytes(allData, version);
  }

  // --- Image binarization ---
  function rgbaToGray(rgba, w, h) {
    const gray = new Uint8Array(w * h);
    for (let i = 0, p = 0; i < gray.length; i++, p += 4) {
      const a = rgba[p + 3];
      let lum = (77 * rgba[p] + 150 * rgba[p + 1] + 29 * rgba[p + 2]) >> 8;
      if (a < 255) {
        // Composite semi-transparent pixels over white background
        lum = ((lum * a) + (255 * (255 - a))) >> 8;
      }
      gray[i] = lum;
    }
    return gray;
  }

  function binarizeHybrid(gray, w, h) {
    const out = new Uint8Array(w * h);
    const blk = 8;
    const subW = Math.max(1, Math.ceil(w / blk));
    const subH = Math.max(1, Math.ceil(h / blk));
    const blackPoints = new Uint8Array(subW * subH);

    for (let by = 0; by < subH; by++) {
      const y0 = Math.min(by * blk, Math.max(0, h - blk));
      for (let bx = 0; bx < subW; bx++) {
        const x0 = Math.min(bx * blk, Math.max(0, w - blk));
        let sum = 0;
        let min = 255;
        let max = 0;
        const yEnd = Math.min(h, y0 + blk);
        const xEnd = Math.min(w, x0 + blk);
        let cnt = 0;
        for (let y = y0; y < yEnd; y++) {
          const row = y * w;
          for (let x = x0; x < xEnd; x++) {
            const v = gray[row + x];
            sum += v;
            if (v < min) min = v;
            if (v > max) max = v;
            cnt++;
          }
        }
        let avg = cnt > 0 ? Math.floor(sum / cnt) : 128;
        if (max - min <= 24) {
          avg = min >> 1;
          if (by > 0 && bx > 0) {
            const neighbor = (
              blackPoints[(by - 1) * subW + bx] +
              2 * blackPoints[by * subW + bx - 1] +
              blackPoints[(by - 1) * subW + bx - 1]
            ) >> 2;
            if (min < neighbor) avg = neighbor;
          }
        }
        blackPoints[by * subW + bx] = avg;
      }
    }

    for (let by = 0; by < subH; by++) {
      const y0 = by * blk;
      const yEnd = Math.min(h, y0 + blk);
      const cy = Math.min(Math.max(by, 2), Math.max(2, subH - 3));
      for (let bx = 0; bx < subW; bx++) {
        const x0 = bx * blk;
        const xEnd = Math.min(w, x0 + blk);
        const cx = Math.min(Math.max(bx, 2), Math.max(2, subW - 3));
        let sum = 0;
        let count = 0;
        for (let dy = -2; dy <= 2; dy++) {
          const ny = cy + dy;
          if (ny < 0 || ny >= subH) continue;
          for (let dx = -2; dx <= 2; dx++) {
            const nx = cx + dx;
            if (nx < 0 || nx >= subW) continue;
            sum += blackPoints[ny * subW + nx];
            count++;
          }
        }
        const thresh = count > 0 ? sum / count : 128;
        for (let y = y0; y < yEnd; y++) {
          const row = y * w;
          for (let x = x0; x < xEnd; x++) {
            out[row + x] = gray[row + x] <= thresh ? 1 : 0;
          }
        }
      }
    }
    return out;
  }

  function binarizeOtsu(gray, w, h) {
    const hist = new Int32Array(256);
    const total = w * h;
    for (let i = 0; i < total; i++) hist[gray[i]]++;

    let sumAll = 0;
    for (let t = 0; t < 256; t++) sumAll += t * hist[t];

    let sumB = 0;
    let wB = 0;
    let maxVar = -1;
    let thresh = 128;

    for (let t = 0; t < 256; t++) {
      wB += hist[t];
      if (wB === 0) continue;
      const wF = total - wB;
      if (wF === 0) break;
      sumB += t * hist[t];
      const mB = sumB / wB;
      const mF = (sumAll - sumB) / wF;
      const between = wB * wF * (mB - mF) * (mB - mF);
      if (between > maxVar) {
        maxVar = between;
        thresh = t;
      }
    }

    const out = new Uint8Array(total);
    for (let i = 0; i < total; i++) out[i] = gray[i] <= thresh ? 1 : 0;
    return out;
  }

  function invertBits(bits) {
    const out = new Uint8Array(bits.length);
    for (let i = 0; i < bits.length; i++) out[i] = bits[i] ^ 1;
    return out;
  }

  // --- Finder & alignment pattern detection ---
  function matchFinderRatio(counts) {
    let total = 0;
    for (let i = 0; i < 5; i++) {
      if (counts[i] === 0) return false;
      total += counts[i];
    }
    if (total < 7) return false;
    const mod = total / 7;
    const maxVar = mod * 0.55;
    return (
      Math.abs(mod - counts[0]) < maxVar &&
      Math.abs(mod - counts[1]) < maxVar &&
      Math.abs(3 * mod - counts[2]) < 3 * maxVar &&
      Math.abs(mod - counts[3]) < maxVar &&
      Math.abs(mod - counts[4]) < maxVar
    );
  }

  function crossCheckAxis(bits, w, h, x0, y0, dx, dy, origCenterCount) {
    const counts = [0, 0, 0, 0, 0];
    let x = x0;
    let y = y0;
    while (x >= 0 && x < w && y >= 0 && y < h && bits[y * w + x] === 1) {
      counts[2]++;
      x -= dx;
      y -= dy;
    }
    if (x < 0 || x >= w || y < 0 || y >= h) return null;
    while (x >= 0 && x < w && y >= 0 && y < h && bits[y * w + x] === 0 && counts[1] <= origCenterCount) {
      counts[1]++;
      x -= dx;
      y -= dy;
    }
    if (counts[1] === 0 || counts[1] > origCenterCount) return null;
    while (x >= 0 && x < w && y >= 0 && y < h && bits[y * w + x] === 1 && counts[0] <= origCenterCount) {
      counts[0]++;
      x -= dx;
      y -= dy;
    }
    if (counts[0] === 0 || counts[0] > origCenterCount) return null;

    x = x0 + dx;
    y = y0 + dy;
    while (x >= 0 && x < w && y >= 0 && y < h && bits[y * w + x] === 1) {
      counts[2]++;
      x += dx;
      y += dy;
    }
    if (x < 0 || x >= w || y < 0 || y >= h) return null;
    while (x >= 0 && x < w && y >= 0 && y < h && bits[y * w + x] === 0 && counts[3] <= origCenterCount) {
      counts[3]++;
      x += dx;
      y += dy;
    }
    if (counts[3] === 0 || counts[3] > origCenterCount) return null;
    while (x >= 0 && x < w && y >= 0 && y < h && bits[y * w + x] === 1 && counts[4] <= origCenterCount) {
      counts[4]++;
      x += dx;
      y += dy;
    }
    if (counts[4] === 0 || counts[4] > origCenterCount) return null;

    if (!matchFinderRatio(counts)) return null;
    const total = counts[0] + counts[1] + counts[2] + counts[3] + counts[4];
    const endCoord = (dx !== 0 ? x : y);
    const center = endCoord - counts[4] - counts[3] - counts[2] / 2;
    return { center, total };
  }

  function findFinderPatterns(bits, w, h, skipRows) {
    const centers = [];
    const step = Math.max(1, skipRows);

    const addCandidate = (cx, cy, mod) => {
      for (let i = 0; i < centers.length; i++) {
        const c = centers[i];
        const dist = Math.hypot(c.x - cx, c.y - cy);
        if (dist < Math.max(8, mod * 2.5) && Math.abs(c.mod - mod) <= Math.max(1.5, c.mod * 0.4)) {
          const n = c.count + 1;
          c.x = (c.x * c.count + cx) / n;
          c.y = (c.y * c.count + cy) / n;
          c.mod = (c.mod * c.count + mod) / n;
          c.count = n;
          return;
        }
      }
      centers.push({ x: cx, y: cy, mod, count: 1 });
    };

    for (let y = step - 1; y < h; y += step) {
      const counts = [0, 0, 0, 0, 0];
      let state = 0;
      const row = y * w;

      for (let x = 0; x < w; x++) {
        if (bits[row + x] === 1) {
          if ((state & 1) === 1) state++;
          counts[state]++;
        } else {
          if ((state & 1) === 0) {
            if (state === 4) {
              if (matchFinderRatio(counts)) {
                const total = counts[0] + counts[1] + counts[2] + counts[3] + counts[4];
                const cx0 = x - counts[4] - counts[3] - counts[2] / 2;
                const vCheck = crossCheckAxis(bits, w, h, Math.round(cx0), y, 0, 1, counts[2]);
                if (vCheck) {
                  const hCheck = crossCheckAxis(bits, w, h, Math.round(cx0), Math.round(vCheck.center), 1, 0, counts[2]);
                  if (hCheck) {
                    const dCheck = crossCheckAxis(bits, w, h, Math.round(hCheck.center), Math.round(vCheck.center), 1, 1, counts[2]);
                    if (dCheck) {
                      const mod = (total + vCheck.total + hCheck.total) / 21;
                      addCandidate(hCheck.center, vCheck.center, mod);
                    }
                  }
                }
                counts[0] = counts[2];
                counts[1] = counts[3];
                counts[2] = counts[4];
                counts[3] = 1;
                counts[4] = 0;
                state = 3;
                continue;
              }
              counts[0] = counts[2];
              counts[1] = counts[3];
              counts[2] = counts[4];
              counts[3] = 1;
              counts[4] = 0;
              state = 3;
            } else {
              state++;
              counts[state]++;
            }
          } else {
            counts[state]++;
          }
        }
      }

      if (state === 4 && matchFinderRatio(counts)) {
        const total = counts[0] + counts[1] + counts[2] + counts[3] + counts[4];
        const cx0 = w - counts[4] - counts[3] - counts[2] / 2;
        const vCheck = crossCheckAxis(bits, w, h, Math.round(cx0), y, 0, 1, counts[2]);
        if (vCheck) {
          const hCheck = crossCheckAxis(bits, w, h, Math.round(cx0), Math.round(vCheck.center), 1, 0, counts[2]);
          if (hCheck) {
            const dCheck = crossCheckAxis(bits, w, h, Math.round(hCheck.center), Math.round(vCheck.center), 1, 1, counts[2]);
            if (dCheck) {
              addCandidate(hCheck.center, vCheck.center, (total + vCheck.total + hCheck.total) / 21);
            }
          }
        }
      }
    }

    return centers;
  }

  function orderFinderTriplet(a, b, c) {
    const ab = Math.hypot(a.x - b.x, a.y - b.y);
    const ac = Math.hypot(a.x - c.x, a.y - c.y);
    const bc = Math.hypot(b.x - c.x, b.y - c.y);

    let tl, p1, p2;
    if (bc >= ab && bc >= ac) {
      tl = a; p1 = b; p2 = c;
    } else if (ac >= ab && ac >= bc) {
      tl = b; p1 = a; p2 = c;
    } else {
      tl = c; p1 = a; p2 = b;
    }

    // Cross product in image coordinates (x right, y down) orders TR vs BL
    const cross = (p1.x - tl.x) * (p2.y - tl.y) - (p1.y - tl.y) * (p2.x - tl.x);
    return cross > 0 ? { tl, tr: p1, bl: p2 } : { tl, tr: p2, bl: p1 };
  }

  function selectBestTriplet(centers) {
    if (centers.length < 3) return null;
    const sorted = centers.slice().sort((a, b) => b.count - a.count).slice(0, 12);
    let best = null;
    let bestScore = Infinity;

    for (let i = 0; i < sorted.length; i++) {
      for (let j = i + 1; j < sorted.length; j++) {
        for (let k = j + 1; k < sorted.length; k++) {
          const c1 = sorted[i];
          const c2 = sorted[j];
          const c3 = sorted[k];
          const maxMod = Math.max(c1.mod, c2.mod, c3.mod);
          const minMod = Math.min(c1.mod, c2.mod, c3.mod);
          if (maxMod > minMod * 1.55) continue;

          const { tl, tr, bl } = orderFinderTriplet(c1, c2, c3);
          const d1 = Math.hypot(tr.x - tl.x, tr.y - tl.y);
          const d2 = Math.hypot(bl.x - tl.x, bl.y - tl.y);
          const dHyp = Math.hypot(tr.x - bl.x, tr.y - bl.y);
          if (d1 < minMod * 10 || d2 < minMod * 10) continue;

          const sideRatio = Math.abs(d1 - d2) / Math.max(d1, d2);
          const hypRatio = Math.abs(dHyp - Math.SQRT2 * ((d1 + d2) / 2)) / dHyp;
          if (sideRatio > 0.25 || hypRatio > 0.25) continue;

          const modDiff = (maxMod - minMod) / minMod;
          const countBonus = 1 / (c1.count + c2.count + c3.count);
          const score = sideRatio + hypRatio + modDiff * 0.5 + countBonus;
          if (score < bestScore) {
            bestScore = score;
            best = { tl, tr, bl };
          }
        }
      }
    }
    return best;
  }

  function findAlignmentCenter(bits, w, h, estX, estY, modSize) {
    const rad = Math.round(modSize * 5);
    const xStart = Math.max(0, Math.round(estX - rad));
    const xEnd = Math.min(w - 1, Math.round(estX + rad));
    const yStart = Math.max(0, Math.round(estY - rad));
    const yEnd = Math.min(h - 1, Math.round(estY + rad));
    const minS = modSize * 0.4;
    const maxS = modSize * 2.2;

    const matchAlign = (c) => (
      c[0] >= minS && c[0] <= maxS &&
      c[1] >= minS && c[1] <= maxS &&
      c[2] >= minS && c[2] <= maxS &&
      Math.abs(c[0] - c[1]) < modSize &&
      Math.abs(c[1] - c[2]) < modSize
    );

    const checkVert = (cx, y0) => {
      const c = [0, 0, 0];
      let y = y0;
      while (y >= yStart && bits[y * w + cx] === 1 && c[1] <= maxS) { c[1]++; y--; }
      while (y >= yStart && bits[y * w + cx] === 0 && c[0] <= maxS) { c[0]++; y--; }
      y = y0 + 1;
      while (y <= yEnd && bits[y * w + cx] === 1 && c[1] <= maxS) { c[1]++; y++; }
      while (y <= yEnd && bits[y * w + cx] === 0 && c[2] <= maxS) { c[2]++; y++; }
      if (!matchAlign(c)) return null;
      return y - c[2] - c[1] / 2;
    };

    let bestPt = null;
    let bestDist = Infinity;

    for (let y = yStart; y <= yEnd; y++) {
      const c = [0, 0, 0];
      let state = 0;
      const row = y * w;
      for (let x = xStart; x <= xEnd; x++) {
        const b = bits[row + x];
        if (state === 0) {
          if (b === 0) c[0]++;
          else if (c[0] > 0) { state = 1; c[1] = 1; }
        } else if (state === 1) {
          if (b === 1) c[1]++;
          else { state = 2; c[2] = 1; }
        } else {
          if (b === 0) c[2]++;
          else {
            if (matchAlign(c)) {
              const cx = x - c[2] - c[1] / 2;
              const cy = checkVert(Math.round(cx), y);
              if (cy !== null) {
                const d = Math.hypot(cx - estX, cy - estY);
                if (d < bestDist) {
                  bestDist = d;
                  bestPt = { x: cx, y: cy };
                }
              }
            }
            c[0] = c[2];
            c[1] = 1;
            c[2] = 0;
            state = 1;
          }
        }
      }
    }
    return bestPt;
  }

  // Projective quad-to-quad homography (unit square -> quad, composed with inverse)
  function squareToQuad(x0, y0, x1, y1, x2, y2, x3, y3) {
    const dx3 = x0 - x1 + x2 - x3;
    const dy3 = y0 - y1 + y2 - y3;
    if (dx3 === 0 && dy3 === 0) {
      return [
        x1 - x0, x2 - x1, x0,
        y1 - y0, y2 - y1, y0,
        0, 0, 1
      ];
    }
    const dx1 = x1 - x2;
    const dx2 = x3 - x2;
    const dy1 = y1 - y2;
    const dy2 = y3 - y2;
    const den = dx1 * dy2 - dx2 * dy1;
    if (Math.abs(den) < 1e-9) return null;
    const a13 = (dx3 * dy2 - dx2 * dy3) / den;
    const a23 = (dx1 * dy3 - dx3 * dy1) / den;
    return [
      x1 - x0 + a13 * x1, x3 - x0 + a23 * x3, x0,
      y1 - y0 + a13 * y1, y3 - y0 + a23 * y3, y0,
      a13, a23, 1
    ];
  }

  function adjoint(m) {
    return [
      m[4] * m[8] - m[5] * m[7], m[2] * m[7] - m[1] * m[8], m[1] * m[5] - m[2] * m[4],
      m[5] * m[6] - m[3] * m[8], m[0] * m[8] - m[2] * m[6], m[2] * m[3] - m[0] * m[5],
      m[3] * m[7] - m[4] * m[6], m[1] * m[6] - m[0] * m[7], m[0] * m[4] - m[1] * m[3]
    ];
  }

  function mul3x3(a, b) {
    const out = new Array(9);
    for (let r = 0; r < 3; r++) {
      for (let c = 0; c < 3; c++) {
        out[r * 3 + c] = a[r * 3] * b[c] + a[r * 3 + 1] * b[c + 3] + a[r * 3 + 2] * b[c + 6];
      }
    }
    return out;
  }

  function sampleGrid(bits, w, h, dim, tl, tr, bl, brSrc, brDst) {
    const fromSrc = squareToQuad(3.5, 3.5, dim - 3.5, 3.5, brSrc.x, brSrc.y, 3.5, dim - 3.5);
    const toDst = squareToQuad(tl.x, tl.y, tr.x, tr.y, brDst.x, brDst.y, bl.x, bl.y);
    if (!fromSrc || !toDst) return null;

    const transform = mul3x3(toDst, adjoint(fromSrc));
    const grid = new Uint8Array(dim * dim);

    for (let y = 0; y < dim; y++) {
      const py = y + 0.5;
      for (let x = 0; x < dim; x++) {
        const px = x + 0.5;
        const denom = transform[6] * px + transform[7] * py + transform[8];
        if (Math.abs(denom) < 1e-9) return null;
        const sx = Math.round((transform[0] * px + transform[1] * py + transform[2]) / denom);
        const sy = Math.round((transform[3] * px + transform[4] * py + transform[5]) / denom);
        if (sx < 0 || sx >= w || sy < 0 || sy >= h) return null;
        grid[y * dim + x] = bits[sy * w + sx];
      }
    }
    return grid;
  }

  function decodeFromTriplet(bits, w, h, triplet) {
    if (!triplet) return null;
    const { tl, tr, bl } = triplet;
    const modSize = (tl.mod + tr.mod + bl.mod) / 3;
    const dTop = Math.hypot(tr.x - tl.x, tr.y - tl.y);
    const dLeft = Math.hypot(bl.x - tl.x, bl.y - tl.y);
    // a QR side is 17 + 4 * version (21, 25, 29...): the valid sides nearest the estimate, closest first
    const est = ((dTop + dLeft) / (2 * modSize)) + 7;
    const below = Math.max(21, Math.min(177, 21 + 4 * Math.floor((est - 21) / 4)));
    const dimsToTry = [below, below + 4, below - 4, below + 8]
      .filter((d) => d >= 21 && d <= 177)
      .sort((a, b) => Math.abs(a - est) - Math.abs(b - est))
      .slice(0, 3);

    for (let d = 0; d < dimsToTry.length; d++) {
      const dim = dimsToTry[d];
      const version = (dim - 17) / 4;
      const brFallback = { x: tr.x + bl.x - tl.x, y: tr.y + bl.y - tl.y };

      if (version >= 2) {
        const frac = (dim - 10) / (dim - 7);
        const estX = tl.x + (tr.x - tl.x) * frac + (bl.x - tl.x) * frac;
        const estY = tl.y + (tr.y - tl.y) * frac + (bl.y - tl.y) * frac;
        const ap = findAlignmentCenter(bits, w, h, estX, estY, modSize);
        if (ap) {
          const grid = sampleGrid(bits, w, h, dim, tl, tr, bl, { x: dim - 6.5, y: dim - 6.5 }, ap);
          if (grid) {
            const text = decodeMatrix(grid, dim);
            if (text !== null) return text;
          }
        }
      }

      const gridFallback = sampleGrid(bits, w, h, dim, tl, tr, bl, { x: dim - 3.5, y: dim - 3.5 }, brFallback);
      if (gridFallback) {
        const text = decodeMatrix(gridFallback, dim);
        if (text !== null) return text;
      }
    }
    return null;
  }

  function tryDecodeBinarized(bits, w, h) {
    const fastSkip = Math.max(1, Math.floor(Math.min(w, h) / 220));
    const centers = findFinderPatterns(bits, w, h, fastSkip);
    const res = decodeFromTriplet(bits, w, h, selectBestTriplet(centers));
    if (res !== null || fastSkip === 1) return res;

    const fineCenters = findFinderPatterns(bits, w, h, 1);
    return decodeFromTriplet(bits, w, h, selectBestTriplet(fineCenters));
  }

  function decodeQRFromRGBA(rgba, w, h) {
    const gray = rgbaToGray(rgba, w, h);

    const hybrid = binarizeHybrid(gray, w, h);
    let res = tryDecodeBinarized(hybrid, w, h);
    if (res !== null) return res;

    const otsu = binarizeOtsu(gray, w, h);
    res = tryDecodeBinarized(otsu, w, h);
    if (res !== null) return res;

    // Retry inverted polarity (white QR code on dark background)
    res = tryDecodeBinarized(invertBits(otsu), w, h);
    if (res !== null) return res;

    res = tryDecodeBinarized(invertBits(hybrid), w, h);
    return res;
  }

  function downscaleGrayRGBA(srcCanvas, maxSide) {
    const scale = Math.min(1, maxSide / Math.max(srcCanvas.width, srcCanvas.height));
    const w = Math.max(1, Math.round(srcCanvas.width * scale));
    const h = Math.max(1, Math.round(srcCanvas.height * scale));
    const c = document.createElement('canvas');
    c.width = w;
    c.height = h;
    const ctx = c.getContext('2d', { willReadFrequently: true });
    ctx.drawImage(srcCanvas, 0, 0, w, h);
    return ctx.getImageData(0, 0, w, h);
  }

  async function decodeQRFromImageSource(sourceCanvas) {
    // Try native BarcodeDetector first if available on this platform
    if (typeof window !== 'undefined' && typeof window.BarcodeDetector === 'function') {
      try {
        const detector = new window.BarcodeDetector({ formats: ['qr_code'] });
        const found = await detector.detect(sourceCanvas);
        if (found && found.length > 0 && found[0].rawValue) {
          return found[0].rawValue;
        }
      } catch (_) {}
    }

    const sizes = [];
    const maxDim = Math.max(sourceCanvas.width, sourceCanvas.height);
    // full size first (a small QR in a big screenshot loses its modules when shrunk), then smaller
    sizes.push(Math.min(maxDim, 2600));
    if (maxDim > 1400) sizes.push(1200);
    if (maxDim > 700) sizes.push(640);
    if (maxDim < 180) sizes.push(maxDim * 2);

    for (let i = 0; i < sizes.length; i++) {
      const target = sizes[i];
      const imgData = target === maxDim
        ? sourceCanvas.getContext('2d', { willReadFrequently: true }).getImageData(0, 0, sourceCanvas.width, sourceCanvas.height)
        : downscaleGrayRGBA(sourceCanvas, target);
      const text = decodeQRFromRGBA(imgData.data, imgData.width, imgData.height);
      if (text !== null) return text;
    }
    return null;
  }

  window.devkitDecodeQRFromRGBA = decodeQRFromRGBA;
  window.devkitDecodeQRMatrix = decodeMatrix;

  if (typeof document === 'undefined') return;

  // --- UI integration into Kit Desenvolvedor ---
  function injectStyles() {
    if (document.getElementById('devkit-qr-style')) return;
    const style = document.createElement('style');
    style.id = 'devkit-qr-style';
    style.textContent = [
      '.qr-drop {',
      '  border: 1.5px dashed var(--line);',
      '  border-radius: 10px;',
      '  background: var(--fill);',
      '  padding: 16px;',
      '  display: flex;',
      '  align-items: center;',
      '  gap: 14px;',
      '  cursor: pointer;',
      '  transition: border-color 0.15s ease, background 0.15s ease;',
      '}',
      '.qr-drop:hover, .qr-drop.is-over {',
      '  border-color: var(--blue);',
      '  background: var(--fill-2);',
      '}',
      '.qr-drop-icon {',
      '  width: 40px;',
      '  height: 40px;',
      '  flex-shrink: 0;',
      '  border-radius: 8px;',
      '  background: var(--fill-2);',
      '  color: var(--blue);',
      '  display: grid;',
      '  place-items: center;',
      '}',
      '.qr-drop-text { flex: 1; min-width: 0; }',
      '.qr-drop-title { font-weight: 600; color: var(--ink); }',
      '.qr-drop-hint { margin-top: 2px; font-size: 12px; color: var(--ink-2); }',
      '.qr-actions-bar { display: flex; align-items: center; justify-content: space-between; gap: 8px; }',
      '.qr-status { font-size: 12.5px; font-weight: 500; color: var(--ink-2); }',
      '.qr-status.is-ok { color: var(--green); }',
      '.qr-status.is-err { color: var(--red); }',
      '.qr-result-row { display: flex; gap: 12px; align-items: stretch; }',
      '.qr-preview-box {',
      '  width: 112px;',
      '  height: 112px;',
      '  flex-shrink: 0;',
      '  border-radius: 8px;',
      '  border: 1px solid var(--line);',
      '  background: var(--win-well);',
      '  display: grid;',
      '  place-items: center;',
      '  overflow: hidden;',
      '}',
      '.qr-preview-canvas { max-width: 100%; max-height: 100%; display: block; }',
      '.qr-output-box { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 6px; }',
      '.qr-output-area {',
      '  flex: 1;',
      '  min-height: 112px;',
      '  width: 100%;',
      '  font-family: var(--mono);',
      '  font-size: 12.5px;',
      '}',
      '.qr-output-foot { display: flex; align-items: center; justify-content: space-between; gap: 8px; }',
      '.qr-char-info { font-size: 12px; color: var(--ink-2); }'
    ].join('\n');
    document.head.appendChild(style);
  }

  function createSvgIcon(paths) {
    const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    svg.setAttribute('viewBox', '0 0 24 24');
    svg.setAttribute('width', '16');
    svg.setAttribute('height', '16');
    svg.setAttribute('fill', 'none');
    svg.setAttribute('stroke', 'currentColor');
    svg.setAttribute('stroke-width', '1.8');
    svg.setAttribute('stroke-linecap', 'round');
    svg.setAttribute('stroke-linejoin', 'round');
    svg.setAttribute('aria-hidden', 'true');
    for (let i = 0; i < paths.length; i++) {
      const [tag, attrs] = paths[i];
      const el = document.createElementNS('http://www.w3.org/2000/svg', tag);
      const keys = Object.keys(attrs);
      for (let k = 0; k < keys.length; k++) el.setAttribute(keys[k], attrs[keys[k]]);
      svg.appendChild(el);
    }
    return svg;
  }

  function mountTool() {
    const nav = document.getElementById('tools-nav');
    const panel = document.getElementById('panel');
    if (!nav || !panel) return;
    if (nav.querySelector('[data-tool="qrcode"]')) return;

    injectStyles();

    // Sidebar button
    const navBtn = document.createElement('button');
    navBtn.className = 'tool-btn';
    navBtn.type = 'button';
    navBtn.dataset.tool = 'qrcode';
    navBtn.appendChild(createSvgIcon([
      ['rect', { x: 3, y: 3, width: 7, height: 7, rx: 1 }],
      ['rect', { x: 14, y: 3, width: 7, height: 7, rx: 1 }],
      ['rect', { x: 3, y: 14, width: 7, height: 7, rx: 1 }],
      ['path', { d: 'M14 14h3v3h-3zM19 14h2v2M14 19h2v2M19 19h2v2' }]
    ]));
    const navLabel = document.createElement('span');
    navLabel.textContent = 'QR Code';
    navBtn.appendChild(navLabel);
    nav.appendChild(navBtn);

    // Panel section
    const section = document.createElement('section');
    section.className = 'tool-section';
    section.dataset.tool = 'qrcode';
    section.hidden = true;

    const head = document.createElement('div');
    head.className = 'tool-head';
    const h2 = document.createElement('h2');
    h2.textContent = 'Leitor de QR Code';
    const desc = document.createElement('p');
    desc.className = 'tool-desc';
    desc.textContent = 'Extraia links, códigos ou textos de uma imagem ou print de QR Code offline.';
    head.appendChild(h2);
    head.appendChild(desc);

    const fileInput = document.createElement('input');
    fileInput.type = 'file';
    fileInput.accept = 'image/*';
    fileInput.className = 'is-hidden';

    const drop = document.createElement('div');
    drop.className = 'qr-drop';
    drop.setAttribute('role', 'button');
    drop.tabIndex = 0;
    drop.setAttribute('aria-label', 'Selecionar, arrastar ou colar imagem de QR Code');

    const dropIcon = document.createElement('div');
    dropIcon.className = 'qr-drop-icon';
    dropIcon.appendChild(createSvgIcon([
      ['rect', { x: 3, y: 3, width: 18, height: 18, rx: 2 }],
      ['circle', { cx: 8.5, cy: 8.5, r: 1.5 }],
      ['polyline', { points: '21 15 16 10 5 21' }]
    ]));

    const dropText = document.createElement('div');
    dropText.className = 'qr-drop-text';
    const dropTitle = document.createElement('div');
    dropTitle.className = 'qr-drop-title';
    dropTitle.textContent = 'Arraste uma imagem, clique para escolher ou cole um print (Ctrl+V)';
    const dropHint = document.createElement('div');
    dropHint.className = 'qr-drop-hint';
    dropHint.textContent = 'PNG, JPG, WebP ou print da tela — processado localmente no dispositivo.';
    dropText.appendChild(dropTitle);
    dropText.appendChild(dropHint);

    drop.appendChild(dropIcon);
    drop.appendChild(dropText);

    const actionsBar = document.createElement('div');
    actionsBar.className = 'qr-actions-bar';
    const statusEl = document.createElement('span');
    statusEl.className = 'qr-status';
    statusEl.setAttribute('aria-live', 'polite');

    const btnGroup = document.createElement('div');
    btnGroup.className = 'btn-group';
    const chooseBtn = document.createElement('button');
    chooseBtn.className = 'btn';
    chooseBtn.type = 'button';
    chooseBtn.textContent = 'Escolher arquivo';

    const pasteImgBtn = document.createElement('button');
    pasteImgBtn.className = 'btn';
    pasteImgBtn.type = 'button';
    pasteImgBtn.textContent = 'Colar imagem';

    const clearBtn = document.createElement('button');
    clearBtn.className = 'btn';
    clearBtn.type = 'button';
    clearBtn.textContent = 'Limpar';

    btnGroup.appendChild(chooseBtn);
    btnGroup.appendChild(pasteImgBtn);
    btnGroup.appendChild(clearBtn);
    actionsBar.appendChild(statusEl);
    actionsBar.appendChild(btnGroup);

    const resultRow = document.createElement('div');
    resultRow.className = 'qr-result-row';

    const previewBox = document.createElement('div');
    previewBox.className = 'qr-preview-box is-hidden';
    const previewCanvas = document.createElement('canvas');
    previewCanvas.className = 'qr-preview-canvas';
    previewBox.appendChild(previewCanvas);

    const outputBox = document.createElement('div');
    outputBox.className = 'qr-output-box';
    const outputArea = document.createElement('textarea');
    outputArea.className = 'qr-output-area';
    outputArea.readOnly = true;
    outputArea.placeholder = 'O conteúdo decodificado do QR Code aparecerá aqui para copiar...';
    outputArea.setAttribute('aria-label', 'Conteúdo do QR Code');
    outputArea.spellcheck = false;

    const outputFoot = document.createElement('div');
    outputFoot.className = 'qr-output-foot';
    const charInfo = document.createElement('span');
    charInfo.className = 'qr-char-info';
    const copyBtn = document.createElement('button');
    copyBtn.className = 'btn-primary';
    copyBtn.type = 'button';
    copyBtn.textContent = 'Copiar';
    outputFoot.appendChild(charInfo);
    outputFoot.appendChild(copyBtn);

    outputBox.appendChild(outputArea);
    outputBox.appendChild(outputFoot);
    resultRow.appendChild(previewBox);
    resultRow.appendChild(outputBox);

    section.appendChild(head);
    section.appendChild(fileInput);
    section.appendChild(drop);
    section.appendChild(actionsBar);
    section.appendChild(resultRow);
    panel.appendChild(section);

    // Tool switching compatibility with devkit.js
    const activateQr = () => {
      const allBtns = nav.querySelectorAll('.tool-btn');
      for (let i = 0; i < allBtns.length; i++) {
        const isQr = allBtns[i] === navBtn;
        allBtns[i].classList.toggle('is-active', isQr);
        if (isQr) allBtns[i].setAttribute('aria-current', 'page');
        else allBtns[i].removeAttribute('aria-current');
      }
      const allSecs = panel.querySelectorAll('.tool-section');
      for (let i = 0; i < allSecs.length; i++) {
        const isQr = allSecs[i] === section;
        allSecs[i].classList.toggle('is-active', isQr);
        allSecs[i].hidden = !isQr;
      }
      panel.scrollTop = 0;
    };

    navBtn.addEventListener('click', activateQr);
    nav.addEventListener('keydown', (e) => {
      if ((e.key === 'ArrowUp' || e.key === 'ArrowDown') && document.activeElement === navBtn) {
        activateQr();
      }
    });

    function setStatus(kind, msg) {
      statusEl.classList.remove('is-ok', 'is-err');
      if (kind === 'ok') statusEl.classList.add('is-ok');
      else if (kind === 'err') statusEl.classList.add('is-err');
      statusEl.textContent = msg;
    }

    async function processBlob(blob) {
      if (!blob) return;
      setStatus('', 'Lendo QR Code...');
      outputArea.value = '';
      charInfo.textContent = '';

      let bitmap = null;
      try {
        bitmap = await createImageBitmap(blob);
        const workCanvas = document.createElement('canvas');
        workCanvas.width = bitmap.width;
        workCanvas.height = bitmap.height;
        const wCtx = workCanvas.getContext('2d', { willReadFrequently: true });
        wCtx.drawImage(bitmap, 0, 0);

        // Render thumbnail preview without blob: or data: URLs
        const thumbScale = Math.min(1, 108 / Math.max(bitmap.width, bitmap.height));
        previewCanvas.width = Math.max(1, Math.round(bitmap.width * thumbScale));
        previewCanvas.height = Math.max(1, Math.round(bitmap.height * thumbScale));
        previewCanvas.getContext('2d').drawImage(bitmap, 0, 0, previewCanvas.width, previewCanvas.height);
        previewBox.classList.remove('is-hidden');

        const decoded = await decodeQRFromImageSource(workCanvas);
        if (decoded !== null) {
          outputArea.value = decoded;
          charInfo.textContent = decoded.length + (decoded.length === 1 ? ' caractere' : ' caracteres');
          setStatus('ok', 'QR Code lido (' + bitmap.width + ' × ' + bitmap.height + ' px)');
        } else {
          setStatus('err', 'Nenhum QR Code válido encontrado nesta imagem.');
        }
      } catch (_) {
        setStatus('err', 'Não foi possível ler o arquivo de imagem.');
      } finally {
        if (bitmap && typeof bitmap.close === 'function') bitmap.close();
      }
    }

    function clearAll() {
      fileInput.value = '';
      outputArea.value = '';
      charInfo.textContent = '';
      previewBox.classList.add('is-hidden');
      setStatus('', '');
    }

    drop.addEventListener('click', () => fileInput.click());
    chooseBtn.addEventListener('click', () => fileInput.click());
    drop.addEventListener('keydown', (e) => {
      if (e.key === 'Enter' || e.key === ' ') {
        e.preventDefault();
        fileInput.click();
      }
    });

    fileInput.addEventListener('change', () => {
      if (fileInput.files && fileInput.files[0]) processBlob(fileInput.files[0]);
    });

    drop.addEventListener('dragover', (e) => {
      e.preventDefault();
      drop.classList.add('is-over');
    });
    drop.addEventListener('dragleave', () => drop.classList.remove('is-over'));
    drop.addEventListener('drop', (e) => {
      e.preventDefault();
      drop.classList.remove('is-over');
      const file = e.dataTransfer && e.dataTransfer.files && e.dataTransfer.files[0];
      if (file) processBlob(file);
    });

    pasteImgBtn.addEventListener('click', async () => {
      if (!navigator.clipboard || !navigator.clipboard.read) {
        setStatus('err', 'Use Ctrl+V para colar um print diretamente.');
        return;
      }
      try {
        const items = await navigator.clipboard.read();
        for (let i = 0; i < items.length; i++) {
          const imgType = items[i].types.find((t) => t.startsWith('image/'));
          if (imgType) {
            const blob = await items[i].getType(imgType);
            await processBlob(blob);
            return;
          }
        }
        setStatus('err', 'Nenhuma imagem encontrada na área de transferência.');
      } catch (_) {
        setStatus('err', 'Use Ctrl+V para colar um print diretamente.');
      }
    });

    document.addEventListener('paste', (e) => {
      if (section.hidden) return;
      const items = e.clipboardData && e.clipboardData.items;
      if (!items) return;
      for (let i = 0; i < items.length; i++) {
        if (items[i].type && items[i].type.startsWith('image/')) {
          const file = items[i].getAsFile();
          if (file) {
            e.preventDefault();
            processBlob(file);
            return;
          }
        }
      }
    });

    clearBtn.addEventListener('click', clearAll);

    copyBtn.addEventListener('click', () => {
      const text = outputArea.value;
      if (!text || !window.devkit || !window.devkit.copy) return;
      window.devkit.copy(text).then((ok) => {
        if (!ok) return;
        copyBtn.textContent = 'Copiado';
        clearTimeout(copyBtn._t);
        copyBtn._t = setTimeout(() => {
          copyBtn.textContent = 'Copiar';
        }, 1200);
      });
    });
  }

  mountTool();
  if (new URLSearchParams(location.search).get('tool') === 'qrcode' && typeof window.devkitSwitchTool === 'function') {
    window.devkitSwitchTool('qrcode');
  }
})();

