(function initDocPdfOpenTypeFont(root, factory) {
  const api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else Object.defineProperty(root, 'DocPdfOpenTypeFont', { value: Object.freeze(api), configurable: false, writable: false });
})(typeof globalThis !== 'undefined' ? globalThis : this, function createDocPdfOpenTypeFont() {
  'use strict';

  function u16(value) { return [(value >>> 8) & 255, value & 255]; }
  function i16(value) { const v = value < 0 ? 0x10000 + value : value; return u16(v); }
  function u32(value) { return [(value >>> 24) & 255, (value >>> 16) & 255, (value >>> 8) & 255, value & 255]; }
  function i32(value) { return u32(value >>> 0); }
  function strBytes(value) { return [...String(value || '')].map((char) => char.charCodeAt(0) & 255); }
  function concat(parts) {
    const arrays = parts.map((part) => part instanceof Uint8Array ? part : Uint8Array.from(part));
    const out = new Uint8Array(arrays.reduce((sum, item) => sum + item.length, 0));
    let offset = 0;
    for (const item of arrays) { out.set(item, offset); offset += item.length; }
    return out;
  }
  function pad4(bytes) {
    const padding = (4 - (bytes.length % 4)) % 4;
    return padding ? concat([bytes, new Uint8Array(padding)]) : bytes;
  }
  function checksum(bytes) {
    const padded = pad4(bytes);
    let sum = 0;
    for (let index = 0; index < padded.length; index += 4) {
      const value = ((padded[index] << 24) | (padded[index + 1] << 16) | (padded[index + 2] << 8) | padded[index + 3]) >>> 0;
      sum = (sum + value) >>> 0;
    }
    return sum >>> 0;
  }
  function setU32(bytes, offset, value) {
    bytes[offset] = (value >>> 24) & 255;
    bytes[offset + 1] = (value >>> 16) & 255;
    bytes[offset + 2] = (value >>> 8) & 255;
    bytes[offset + 3] = value & 255;
  }

  function indexBytes(items) {
    const entries = items.map((item) => item instanceof Uint8Array ? item : Uint8Array.from(item));
    if (!entries.length) return Uint8Array.from([0, 0]);
    const total = entries.reduce((sum, item) => sum + item.length, 0);
    const maxOffset = total + 1;
    const offSize = maxOffset <= 0xff ? 1 : maxOffset <= 0xffff ? 2 : maxOffset <= 0xffffff ? 3 : 4;
    const offsets = [];
    let cursor = 1;
    offsets.push(cursor);
    for (const item of entries) { cursor += item.length; offsets.push(cursor); }
    const encodedOffsets = [];
    for (const offset of offsets) {
      for (let shift = (offSize - 1) * 8; shift >= 0; shift -= 8) encodedOffsets.push((offset >>> shift) & 255);
    }
    return concat([u16(entries.length), [offSize], encodedOffsets, ...entries]);
  }

  function dictNumber(value) {
    const number = Math.round(Number(value) || 0);
    if (number >= -107 && number <= 107) return [number + 139];
    if (number >= 108 && number <= 1131) { const v = number - 108; return [247 + (v >> 8), v & 255]; }
    if (number >= -1131 && number <= -108) { const v = -number - 108; return [251 + (v >> 8), v & 255]; }
    if (number >= -32768 && number <= 32767) return [28, ...i16(number)];
    return [29, ...i32(number)];
  }

  function charNumber(value) {
    const number = Math.round(Number(value) || 0);
    if (number >= -107 && number <= 107) return [number + 139];
    if (number >= 108 && number <= 1131) { const v = number - 108; return [247 + (v >> 8), v & 255]; }
    if (number >= -1131 && number <= -108) { const v = -number - 108; return [251 + (v >> 8), v & 255]; }
    return [28, ...i16(Math.max(-32768, Math.min(32767, number)))];
  }

  function glyphCharString(glyph) {
    const out = [...charNumber(glyph?.w ?? 600)];
    const tokens = String(glyph?.p || '').trim().split(/\s+/).filter(Boolean);
    let index = 0;
    let x = 0;
    let y = 0;
    let hasPath = false;
    const number = () => Number(tokens[index++]);
    while (index < tokens.length) {
      const start = index;
      const values = [];
      while (index < tokens.length && /^-?\d+(?:\.\d+)?$/.test(tokens[index])) values.push(number());
      const op = tokens[index++];
      if (op === 'm' && values.length >= 2) {
        const nx = values[0], ny = values[1];
        out.push(...charNumber(nx - x), ...charNumber(ny - y), 21);
        x = nx; y = ny; hasPath = true;
      } else if (op === 'l' && values.length >= 2) {
        for (let v = 0; v + 1 < values.length; v += 2) {
          const nx = values[v], ny = values[v + 1];
          out.push(...charNumber(nx - x), ...charNumber(ny - y), 5);
          x = nx; y = ny;
        }
      } else if (op === 'c' && values.length >= 6) {
        for (let v = 0; v + 5 < values.length; v += 6) {
          const x1 = values[v], y1 = values[v + 1], x2 = values[v + 2], y2 = values[v + 3], x3 = values[v + 4], y3 = values[v + 5];
          out.push(...charNumber(x1 - x), ...charNumber(y1 - y), ...charNumber(x2 - x1), ...charNumber(y2 - y1), ...charNumber(x3 - x2), ...charNumber(y3 - y2), 8);
          x = x3; y = y3;
        }
      } else if (op === 'h') {
        // Type 2 closes contours implicitly at the next moveto/endchar.
      } else if (!op && start === index) {
        break;
      }
    }
    if (!hasPath) out.push(...charNumber(0), ...charNumber(0), 21);
    out.push(14);
    return Uint8Array.from(out);
  }

  function buildCff(fontName, glyphs, bbox) {
    const glyphNames = glyphs.slice(1).map((_, index) => `g${index + 1}`);
    const nameIndex = indexBytes([strBytes(fontName)]);
    const stringIndex = indexBytes(glyphNames.map(strBytes));
    const globalSubrs = indexBytes([]);
    const charset = concat([[0], ...glyphNames.map((_, index) => u16(391 + index))]);
    const encoding = Uint8Array.from([0, glyphNames.length, ...glyphNames.map((_, index) => index + 1)]);
    const charStrings = indexBytes(glyphs.map(glyphCharString));
    const header = Uint8Array.from([1, 0, 4, 4]);
    let topDict = Uint8Array.from([]);
    let topIndex = indexBytes([topDict]);
    for (let iteration = 0; iteration < 8; iteration += 1) {
      const base = header.length + nameIndex.length + topIndex.length + stringIndex.length + globalSubrs.length;
      const charsetOffset = base;
      const encodingOffset = charsetOffset + charset.length;
      const charStringsOffset = encodingOffset + encoding.length;
      const next = Uint8Array.from([
        ...bbox.flatMap(dictNumber), 5,
        ...dictNumber(charsetOffset), 15,
        ...dictNumber(encodingOffset), 16,
        ...dictNumber(charStringsOffset), 17
      ]);
      const nextIndex = indexBytes([next]);
      if (nextIndex.length === topIndex.length && next.length === topDict.length) { topDict = next; topIndex = nextIndex; break; }
      topDict = next; topIndex = nextIndex;
    }
    return concat([header, nameIndex, topIndex, stringIndex, globalSubrs, charset, encoding, charStrings]);
  }

  function utf16be(value) {
    const out = [];
    for (const char of String(value || '')) {
      const cp = char.codePointAt(0);
      if (cp <= 0xffff) out.push((cp >>> 8) & 255, cp & 255);
      else {
        const scalar = cp - 0x10000;
        const high = 0xd800 + (scalar >>> 10), low = 0xdc00 + (scalar & 0x3ff);
        out.push((high >>> 8) & 255, high & 255, (low >>> 8) & 255, low & 255);
      }
    }
    return Uint8Array.from(out);
  }

  function buildNameTable(family, subfamily, fullName, postScriptName) {
    const values = new Map([[1, family], [2, subfamily], [4, fullName], [6, postScriptName]]);
    const records = [];
    const storage = [];
    let offset = 0;
    for (const [nameId, value] of values) {
      const bytes = utf16be(value);
      records.push([...u16(3), ...u16(1), ...u16(0x0409), ...u16(nameId), ...u16(bytes.length), ...u16(offset)]);
      storage.push(bytes);
      offset += bytes.length;
    }
    return concat([u16(0), u16(records.length), u16(6 + records.length * 12), ...records, ...storage]);
  }

  function buildCmap(points) {
    const entries = points.map((codePoint, index) => ({ codePoint, gid: index + 1 })).filter((entry) => entry.codePoint <= 0xffff).sort((a, b) => a.codePoint - b.codePoint);
    const segCount = entries.length + 1;
    const segCountX2 = segCount * 2;
    const power = 2 ** Math.floor(Math.log2(Math.max(1, segCount)));
    const searchRange = power * 2;
    const entrySelector = Math.log2(power);
    const rangeShift = segCountX2 - searchRange;
    const endCodes = entries.map((item) => item.codePoint).concat(0xffff);
    const startCodes = [...endCodes];
    const deltas = entries.map((item) => (item.gid - item.codePoint) & 0xffff).concat(1);
    const offsets = new Array(segCount).fill(0);
    const length = 16 + segCount * 8;
    const format4 = concat([
      u16(4), u16(length), u16(0), u16(segCountX2), u16(searchRange), u16(entrySelector), u16(rangeShift),
      ...endCodes.map(u16), u16(0), ...startCodes.map(u16), ...deltas.map(u16), ...offsets.map(u16)
    ]);
    const offset = 4 + 8 * 2;
    return concat([u16(0), u16(2), u16(0), u16(3), u32(offset), u16(3), u16(1), u32(offset), format4]);
  }

  function buildHead(bbox, unitsPerEm, bold, italic) {
    const macStyle = (bold ? 1 : 0) | (italic ? 2 : 0);
    return Uint8Array.from([
      ...u32(0x00010000), ...u32(0x00010000), ...u32(0), ...u32(0x5f0f3cf5), ...u16(0), ...u16(unitsPerEm),
      ...new Array(16).fill(0), ...i16(bbox[0]), ...i16(bbox[1]), ...i16(bbox[2]), ...i16(bbox[3]),
      ...u16(macStyle), ...u16(8), ...i16(2), ...i16(0), ...i16(0)
    ]);
  }

  function buildHhea(face, widths) {
    const maxWidth = Math.max(...widths, 600);
    const bbox = face.bbox || [-1000, -500, 2000, 1200];
    return Uint8Array.from([
      ...u32(0x00010000), ...i16(face.ascent || 900), ...i16(face.descent || -250), ...i16(0), ...u16(maxWidth),
      ...i16(bbox[0]), ...i16(0), ...i16(bbox[2]), ...i16(1), ...i16(0), ...i16(0),
      ...new Array(8).fill(0), ...i16(0), ...u16(widths.length)
    ]);
  }

  function buildOs2(face, widths, points, bold, italic) {
    const avg = Math.round(widths.reduce((sum, value) => sum + value, 0) / Math.max(1, widths.length));
    const first = Math.min(...points.filter((value) => value <= 0xffff), 0xffff);
    const last = Math.max(...points.filter((value) => value <= 0xffff), 0);
    const fsSelection = (italic ? 1 : 0) | (bold ? 32 : 0) | (!bold && !italic ? 64 : 0);
    const panose = [2, 11, bold ? 8 : 5, 3, 2, 2, 4, 2, 2, 4];
    return Uint8Array.from([
      ...u16(0), ...i16(avg), ...u16(bold ? 700 : 400), ...u16(5), ...u16(0),
      ...new Array(20).fill(0), ...i16(0), ...i16(0), ...i16(0), ...panose,
      ...new Array(16).fill(0), ...strBytes('DOCF'), ...u16(fsSelection), ...u16(first), ...u16(last),
      ...i16(face.ascent || 900), ...i16(face.descent || -250), ...i16(0), ...u16(Math.max(0, face.ascent || 900)), ...u16(Math.max(0, -(face.descent || -250)))
    ]);
  }

  function buildPost(italic, fixed) {
    const angle = italic ? -12 : 0;
    return Uint8Array.from([...u32(0x00030000), ...i32(angle << 16), ...i16(-100), ...i16(50), ...u32(fixed ? 1 : 0), ...new Array(16).fill(0)]);
  }

  function tableRecord(tag, bytes, offset) {
    return concat([strBytes(tag), u32(checksum(bytes)), u32(offset), u32(bytes.length)]);
  }

  function buildOpenType(face, points, glyphs, options) {
    const fontName = options.postScriptName;
    const cff = buildCff(fontName, glyphs, face.bbox || [-1000, -500, 2000, 1200]);
    const widths = glyphs.map((glyph) => Math.max(0, Math.min(65535, Math.round(glyph?.w ?? 600))));
    const hmtx = concat(widths.map((width) => [...u16(width), ...i16(0)]));
    const tables = new Map([
      ['CFF ', cff],
      ['OS/2', buildOs2(face, widths, points, options.bold, options.italic)],
      ['cmap', buildCmap(points)],
      ['head', buildHead(face.bbox || [-1000, -500, 2000, 1200], face.unitsPerEm || 1000, options.bold, options.italic)],
      ['hhea', buildHhea(face, widths)],
      ['hmtx', hmtx],
      ['maxp', Uint8Array.from([...u32(0x00005000), ...u16(glyphs.length)])],
      ['name', buildNameTable(options.family, options.subfamily, options.fullName, fontName)],
      ['post', buildPost(options.italic, options.fixed)]
    ]);
    const tags = [...tables.keys()].sort();
    const numTables = tags.length;
    const power = 2 ** Math.floor(Math.log2(numTables));
    const searchRange = power * 16;
    const entrySelector = Math.log2(power);
    const rangeShift = numTables * 16 - searchRange;
    let offset = 12 + numTables * 16;
    const records = [];
    const bodies = [];
    const offsets = new Map();
    for (const tag of tags) {
      const bytes = tables.get(tag);
      offsets.set(tag, offset);
      records.push(tableRecord(tag, bytes, offset));
      const padded = pad4(bytes);
      bodies.push(padded);
      offset += padded.length;
    }
    const font = concat([strBytes('OTTO'), u16(numTables), u16(searchRange), u16(entrySelector), u16(rangeShift), ...records, ...bodies]);
    const adjustment = (0xb1b0afba - checksum(font)) >>> 0;
    setU32(font, offsets.get('head') + 8, adjustment);
    return font;
  }

  function deterministicPrefix(faceName, points) {
    let hash = 2166136261;
    const text = `${faceName}:${points.join(',')}`;
    for (let index = 0; index < text.length; index += 1) { hash ^= text.charCodeAt(index); hash = Math.imul(hash, 16777619); }
    const alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ';
    let value = hash >>> 0;
    let result = '';
    for (let index = 0; index < 6; index += 1) { result += alphabet[value % 26]; value = Math.floor(value / 26); }
    return result;
  }

  function buildSubset(faceName, face, points, glyphResolver) {
    const unique = [...new Set(points.map(Number))];
    const prefix = deterministicPrefix(faceName, unique);
    const style = faceName === 'bold' ? 'Bold' : faceName === 'italic' ? 'Italic' : faceName === 'mono' ? 'Mono' : 'Regular';
    const family = faceName === 'mono' ? 'Document DejaVu Sans Mono' : 'Document DejaVu Sans';
    const postScriptName = `${prefix}+${family.replace(/\s+/g, '')}-${style}`;
    const glyphs = [{ w: 600, p: '' }, ...unique.map((codePoint) => glyphResolver(faceName, codePoint) || { w: 600, p: '' })];
    const bytes = buildOpenType(face, unique, glyphs, {
      family,
      subfamily: style,
      fullName: `${family} ${style}`,
      postScriptName,
      bold: faceName === 'bold',
      italic: faceName === 'italic',
      fixed: faceName === 'mono'
    });
    return Object.freeze({
      schemaVersion: 'DocPdfOpenTypeSubsetV1',
      bytes,
      postScriptName,
      family,
      style,
      glyphNames: unique.map((_, index) => `g${index + 1}`),
      widths: glyphs.slice(1).map((glyph) => glyph.w ?? 600),
      bbox: [...(face.bbox || [-1000, -500, 2000, 1200])],
      ascent: face.ascent || 900,
      descent: face.descent || -250,
      unitsPerEm: face.unitsPerEm || 1000,
      subsetCodePoints: unique
    });
  }

  return Object.freeze({ schemaVersion: 'DocPdfOpenTypeSubsetBuilderV1', buildSubset });
});

