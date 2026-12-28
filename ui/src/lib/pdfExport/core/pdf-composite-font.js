(function initDocPdfPdfCompositeFont(root, factory) {
  const api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else Object.defineProperty(root, 'DocPdfPdfCompositeFont', { value: Object.freeze(api), configurable: false, writable: false });
})(typeof globalThis !== 'undefined' ? globalThis : this, function createDocPdfPdfCompositeFont() {
  'use strict';

  function pdfName(value) {
    return String(value || '').replace(/[^A-Za-z0-9_.+\-]/g, '_').slice(0, 80) || 'DocPdf';
  }

  function unicodeHex(codePoint) {
    if (codePoint <= 0xffff) return codePoint.toString(16).padStart(4, '0').toUpperCase();
    const scalar = codePoint - 0x10000;
    return `${(0xd800 + (scalar >> 10)).toString(16).padStart(4, '0')}${(0xdc00 + (scalar & 0x3ff)).toString(16).padStart(4, '0')}`.toUpperCase();
  }

  function toUnicodeCmap(resourceName, points) {
    const entries = points.map((codePoint, index) => `<${(index + 1).toString(16).padStart(4, '0').toUpperCase()}> <${unicodeHex(codePoint)}>`);
    const sections = [];
    for (let index = 0; index < entries.length; index += 100) {
      const chunk = entries.slice(index, index + 100);
      sections.push(`${chunk.length} beginbfchar\n${chunk.join('\n')}\nendbfchar`);
    }
    return `/CIDInit /ProcSet findresource begin
12 dict begin
begincmap
/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def
/CMapName /Document-${resourceName}-UCS def
/CMapType 2 def
1 begincodespacerange
<0000> <FFFF>
endcodespacerange
${sections.join('\n')}
endcmap
CMapName currentdict /CMap defineresource pop
end
end`;
  }

  function buildCompositeFont(options) {
    const { writer, resourceName, faceName, face, points, glyphResolver, openTypeApi } = options;
    if (!writer?.add || !writer?.addStream || !openTypeApi?.buildSubset || !Array.isArray(points) || !points.length) {
      const error = new Error('PDF_FONT_CONSTRUCTION_FAILED');
      error.code = 'PDF_FONT_CONSTRUCTION_FAILED';
      throw error;
    }
    const subset = openTypeApi.buildSubset(faceName, face, points, glyphResolver);
    const baseFont = pdfName(subset.postScriptName);
    const widths = points.map((codePoint) => String(glyphResolver(faceName, codePoint)?.w ?? 600));
    const fontFileId = writer.addStream('<< /Subtype /OpenType', subset.bytes);
    const flags = faceName === 'mono' ? 33 : (faceName === 'italic' ? 96 : 32);
    const descriptorId = writer.add(`<< /Type /FontDescriptor /FontName /${baseFont} /Flags ${flags} /FontBBox [${subset.bbox.join(' ')}] /ItalicAngle ${faceName === 'italic' ? -12 : 0} /Ascent ${subset.ascent} /Descent ${subset.descent} /CapHeight ${subset.ascent} /StemV ${faceName === 'bold' ? 110 : 80} /FontFile3 ${fontFileId} 0 R >>`);
    const descendantId = writer.add(`<< /Type /Font /Subtype /CIDFontType0 /BaseFont /${baseFont} /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor ${descriptorId} 0 R /DW 1000 /W [1 [${widths.join(' ')}]] >>`);
    const cmapId = writer.addStream('<<', toUnicodeCmap(resourceName, points));
    const fontId = writer.add(`<< /Type /Font /Subtype /Type0 /BaseFont /${baseFont} /Encoding /Identity-H /DescendantFonts [${descendantId} 0 R] /ToUnicode ${cmapId} 0 R >>`);
    return Object.freeze({ fontId, subset, descendantId, cmapId, resourceName });
  }

  return Object.freeze({ schemaVersion: 'DocPdfPdfCompositeFontV1', buildCompositeFont, toUnicodeCmap, unicodeHex });
});

