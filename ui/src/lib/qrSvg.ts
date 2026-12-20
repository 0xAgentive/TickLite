// Minimal zero-dependency QR Code SVG generator (ISO/IEC 18004, Byte Mode, ECC Level L, Versions 1..10).
// Handles offline device pairing URIs (`ticklite://pair?...`) up to 271 UTF-8 bytes with zero external requests.

const GF_EXP = new Uint8Array(512);
const GF_LOG = new Uint8Array(256);
(() => {
  let x = 1;
  for (let i = 0; i < 255; i++) {
    GF_EXP[i] = x;
    GF_LOG[x] = i;
    x <<= 1;
    if (x & 0x100) x ^= 0x11d;
  }
  for (let i = 255; i < 512; i++) GF_EXP[i] = GF_EXP[i - 255];
})();

function gfMul(a: number, b: number): number {
  if (a === 0 || b === 0) return 0;
  return GF_EXP[GF_LOG[a] + GF_LOG[b]];
}

function rsGeneratorPoly(deg: number): Uint8Array {
  let poly = new Uint8Array([1]);
  for (let i = 0; i < deg; i++) {
    const next = new Uint8Array(poly.length + 1);
    const root = GF_EXP[i];
    for (let j = 0; j < poly.length; j++) {
      next[j] ^= poly[j];
      next[j + 1] ^= gfMul(poly[j], root);
    }
    poly = next;
  }
  return poly;
}

function rsComputeEc(data: Uint8Array, ecLen: number): Uint8Array {
  const gen = rsGeneratorPoly(ecLen);
  const res = new Uint8Array(ecLen);
  for (let i = 0; i < data.length; i++) {
    const factor = data[i] ^ res[0];
    res.copyWithin(0, 1);
    res[ecLen - 1] = 0;
    if (factor !== 0) {
      for (let j = 0; j < ecLen; j++) {
        res[j] ^= gfMul(gen[j + 1], factor);
      }
    }
  }
  return res;
}

interface VersionSpec {
  version: number;
  dataCodewords: number;
  ecPerBlock: number;
  blocks: [number, number][]; // [count, dataCodewordsPerBlock]
  align: number[];
}

// ISO/IEC 18004 ECC Level L specs for versions 1..10
const VERSION_SPECS: VersionSpec[] = [
  { version: 1, dataCodewords: 19, ecPerBlock: 7, blocks: [[1, 19]], align: [] },
  { version: 2, dataCodewords: 34, ecPerBlock: 10, blocks: [[1, 34]], align: [6, 18] },
  { version: 3, dataCodewords: 55, ecPerBlock: 15, blocks: [[1, 55]], align: [6, 22] },
  { version: 4, dataCodewords: 80, ecPerBlock: 20, blocks: [[1, 80]], align: [6, 26] },
  { version: 5, dataCodewords: 108, ecPerBlock: 26, blocks: [[1, 108]], align: [6, 30] },
  { version: 6, dataCodewords: 136, ecPerBlock: 18, blocks: [[2, 68]], align: [6, 34] },
  { version: 7, dataCodewords: 156, ecPerBlock: 20, blocks: [[2, 78]], align: [6, 22, 38] },
  { version: 8, dataCodewords: 194, ecPerBlock: 24, blocks: [[2, 97]], align: [6, 24, 42] },
  { version: 9, dataCodewords: 232, ecPerBlock: 30, blocks: [[2, 116]], align: [6, 26, 46] },
  { version: 10, dataCodewords: 274, ecPerBlock: 18, blocks: [[2, 68], [2, 69]], align: [6, 28, 50] },
];

function bchEncode(value: number, poly: number, dataBits: number, totalBits: number): number {
  let rem = value << (totalBits - dataBits);
  for (let i = dataBits - 1; i >= 0; i--) {
    if ((rem >> (i + totalBits - dataBits)) & 1) {
      rem ^= poly << i;
    }
  }
  return (value << (totalBits - dataBits)) | rem;
}

function encodeQrMatrix(text: string): boolean[][] {
  const bytes = new TextEncoder().encode(text);
  const spec = VERSION_SPECS.find((s) => {
    const countBits = s.version <= 9 ? 8 : 16;
    const totalBits = 4 + countBits + bytes.length * 8;
    return Math.ceil(totalBits / 8) <= s.dataCodewords;
  });
  if (!spec) {
    throw new Error("Pairing URI is too long for inline QR code (max 271 bytes)");
  }

  const bits: number[] = [];
  const pushBits = (val: number, len: number) => {
    for (let i = len - 1; i >= 0; i--) bits.push((val >> i) & 1);
  };

  pushBits(0b0100, 4); // Byte mode
  pushBits(bytes.length, spec.version <= 9 ? 8 : 16);
  for (const b of bytes) pushBits(b, 8);

  const maxBits = spec.dataCodewords * 8;
  pushBits(0, Math.min(4, maxBits - bits.length));
  while (bits.length % 8 !== 0) bits.push(0);

  const data = new Uint8Array(spec.dataCodewords);
  for (let i = 0; i < bits.length / 8; i++) {
    let v = 0;
    for (let j = 0; j < 8; j++) v = (v << 1) | bits[i * 8 + j];
    data[i] = v;
  }
  let padIdx = 0;
  for (let i = bits.length / 8; i < spec.dataCodewords; i++) {
    data[i] = padIdx % 2 === 0 ? 0xec : 0x11;
    padIdx++;
  }

  const dataBlocks: Uint8Array[] = [];
  const ecBlocks: Uint8Array[] = [];
  let offset = 0;
  for (const [count, len] of spec.blocks) {
    for (let c = 0; c < count; c++) {
      const blk = data.slice(offset, offset + len);
      offset += len;
      dataBlocks.push(blk);
      ecBlocks.push(rsComputeEc(blk, spec.ecPerBlock));
    }
  }

  const allCodewords: number[] = [];
  const maxDataLen = Math.max(...dataBlocks.map((b) => b.length));
  for (let i = 0; i < maxDataLen; i++) {
    for (const b of dataBlocks) if (i < b.length) allCodewords.push(b[i]);
  }
  for (let i = 0; i < spec.ecPerBlock; i++) {
    for (const e of ecBlocks) allCodewords.push(e[i]);
  }

  const size = spec.version * 4 + 17;
  const grid: boolean[][] = Array.from({ length: size }, () => Array(size).fill(false));
  const reserved: boolean[][] = Array.from({ length: size }, () => Array(size).fill(false));

  const setMod = (x: number, y: number, dark: boolean, res = true) => {
    if (x < 0 || y < 0 || x >= size || y >= size) return;
    grid[y][x] = dark;
    if (res) reserved[y][x] = true;
  };

  const drawFinder = (ox: number, oy: number) => {
    for (let dy = -1; dy <= 7; dy++) {
      for (let dx = -1; dx <= 7; dx++) {
        const x = ox + dx;
        const y = oy + dy;
        if (x < 0 || y < 0 || x >= size || y >= size) continue;
        const inOuter = dx >= 0 && dx <= 6 && dy >= 0 && dy <= 6;
        const inRing = inOuter && (dx === 0 || dx === 6 || dy === 0 || dy === 6);
        const inCore = dx >= 2 && dx <= 4 && dy >= 2 && dy <= 4;
        setMod(x, y, inRing || inCore, true);
      }
    }
  };

  drawFinder(0, 0);
  drawFinder(size - 7, 0);
  drawFinder(0, size - 7);

  for (let i = 8; i < size - 8; i++) {
    setMod(i, 6, i % 2 === 0, true);
    setMod(6, i, i % 2 === 0, true);
  }

  for (const cy of spec.align) {
    for (const cx of spec.align) {
      if ((cx === 6 && cy === 6) || (cx === 6 && cy === size - 7) || (cx === size - 7 && cy === 6)) {
        continue;
      }
      for (let dy = -2; dy <= 2; dy++) {
        for (let dx = -2; dx <= 2; dx++) {
          const dark = Math.max(Math.abs(dx), Math.abs(dy)) !== 1;
          setMod(cx + dx, cy + dy, dark, true);
        }
      }
    }
  }

  // Reserve format info areas
  for (let i = 0; i < 9; i++) {
    if (i !== 6) {
      reserved[8][i] = true;
      reserved[i][8] = true;
    }
  }
  for (let i = 0; i < 8; i++) {
    reserved[8][size - 1 - i] = true;
    reserved[size - 1 - i][8] = true;
  }
  setMod(8, size - 8, true, true); // Dark module

  // Reserve version info areas for v >= 7
  if (spec.version >= 7) {
    const vInfo = bchEncode(spec.version, 0x1f25, 6, 18);
    for (let i = 0; i < 18; i++) {
      const bit = ((vInfo >> i) & 1) === 1;
      const a = size - 11 + (i % 3);
      const b = Math.floor(i / 3);
      setMod(a, b, bit, true);
      setMod(b, a, bit, true);
    }
  }

  // Place data bits in zig-zag order
  const dataBits: number[] = [];
  for (const cw of allCodewords) {
    for (let i = 7; i >= 0; i--) dataBits.push((cw >> i) & 1);
  }
  let bitPtr = 0;
  let upward = true;
  for (let right = size - 1; right >= 1; right -= 2) {
    if (right === 6) right = 5;
    for (let vert = 0; vert < size; vert++) {
      const y = upward ? size - 1 - vert : vert;
      for (let j = 0; j < 2; j++) {
        const x = right - j;
        if (!reserved[y][x]) {
          grid[y][x] = bitPtr < dataBits.length ? dataBits[bitPtr++] === 1 : false;
        }
      }
    }
    upward = !upward;
  }

  const writeFormat = (mGrid: boolean[][], mask: number) => {
    const fmtRaw = (0b01 << 3) | mask; // ECC L = 01
    const fmt = bchEncode(fmtRaw, 0x537, 5, 15) ^ 0x5412;
    const bitAt = (i: number) => ((fmt >> i) & 1) === 1;
    for (let i = 0; i <= 5; i++) mGrid[8][i] = bitAt(14 - i);
    mGrid[8][7] = bitAt(8);
    mGrid[8][8] = bitAt(7);
    mGrid[7][8] = bitAt(6);
    for (let i = 0; i <= 5; i++) mGrid[5 - i][8] = bitAt(5 - i);
    for (let i = 0; i < 8; i++) mGrid[8][size - 1 - i] = bitAt(i);
    for (let i = 0; i < 7; i++) mGrid[size - 7 + i][8] = bitAt(14 - i);
  };

  const maskFn = (mask: number, x: number, y: number): boolean => {
    switch (mask) {
      case 0: return (x + y) % 2 === 0;
      case 1: return y % 2 === 0;
      case 2: return x % 3 === 0;
      case 3: return (x + y) % 3 === 0;
      case 4: return (Math.floor(y / 2) + Math.floor(x / 3)) % 2 === 0;
      case 5: return ((x * y) % 2) + ((x * y) % 3) === 0;
      case 6: return (((x * y) % 2) + ((x * y) % 3)) % 2 === 0;
      default: return (((x + y) % 2) + ((x * y) % 3)) % 2 === 0;
    }
  };

  const penalty = (g: boolean[][]): number => {
    let score = 0;
    for (let y = 0; y < size; y++) {
      let run = 1;
      for (let x = 1; x < size; x++) {
        if (g[y][x] === g[y][x - 1]) run++;
        else {
          if (run >= 5) score += 3 + (run - 5);
          run = 1;
        }
      }
      if (run >= 5) score += 3 + (run - 5);
    }
    for (let x = 0; x < size; x++) {
      let run = 1;
      for (let y = 1; y < size; y++) {
        if (g[y][x] === g[y - 1][x]) run++;
        else {
          if (run >= 5) score += 3 + (run - 5);
          run = 1;
        }
      }
      if (run >= 5) score += 3 + (run - 5);
    }
    for (let y = 0; y < size - 1; y++) {
      for (let x = 0; x < size - 1; x++) {
        const c = g[y][x];
        if (c === g[y][x + 1] && c === g[y + 1][x] && c === g[y + 1][x + 1]) score += 3;
      }
    }
    return score;
  };

  let bestGrid = grid;
  let bestScore = Infinity;
  for (let mask = 0; mask < 8; mask++) {
    const candidate = grid.map((row, y) =>
      row.map((val, x) => (!reserved[y][x] && maskFn(mask, x, y) ? !val : val)),
    );
    writeFormat(candidate, mask);
    const sc = penalty(candidate);
    if (sc < bestScore) {
      bestScore = sc;
      bestGrid = candidate;
    }
  }
  return bestGrid;
}

export function renderQrSvg(text: string, marginModules = 2): string {
  const matrix = encodeQrMatrix(text);
  const size = matrix.length;
  const total = size + marginModules * 2;
  const paths: string[] = [];
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      if (matrix[y][x]) {
        paths.push(`M${x + marginModules},${y + marginModules}h1v1h-1z`);
      }
    }
  }
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${total} ${total}" shape-rendering="crispEdges"><rect width="${total}" height="${total}" fill="#FFFFFF"/><path d="${paths.join("")}" fill="#070708"/></svg>`;
}
