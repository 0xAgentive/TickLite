(function initDocPdfFidelityMarkdown(root, factory) {
  const fidelityApi = root.DocPdfContentFidelity || (typeof module === 'object' && module.exports && typeof require === 'function' ? require('./content-fidelity.js') : null);
  const formatApi = root.DocPdfFormat || (typeof module === 'object' && module.exports && typeof require === 'function' ? require('./format.js') : null);
  const api = factory(fidelityApi, formatApi);
  if (typeof module === 'object' && module.exports) module.exports = api;
  else Object.defineProperty(root, 'DocPdfFidelityMarkdown', { value: Object.freeze(api), configurable: false, writable: false });
})(typeof globalThis !== 'undefined' ? globalThis : this, function createDocPdfFidelityMarkdown(fidelityApi, formatApi) {
  'use strict';

  const presentationFormat = () => formatApi || globalThis.DocPdfFormat;
  if (!fidelityApi) throw new Error('DOCPDF_CONTENT_FIDELITY_REQUIRED');

  function splitTableRow(value) {
    let text = String(value || '');
    if (text.startsWith('|')) text = text.slice(1);
    if (text.endsWith('|')) text = text.slice(0, -1);
    const cells = [];
    let current = '';
    let escaped = false;
    let codeTicks = 0;
    for (let index = 0; index < text.length; index += 1) {
      const character = text[index];
      if (escaped) {
        current += character === '|' ? character : '\\' + character;
        escaped = false;
      } else if (character === '\\' && (codeTicks === 0 || text[index + 1] === '|')) {
        escaped = true;
      } else if (character === '`') {
        let len = 1;
        while (text[index + len] === '`') len += 1;
        current += text.slice(index, index + len);
        if (codeTicks === 0) {
          const delimiter = text.slice(index, index + len);
          let close = text.indexOf(delimiter, index + len);
          while (close >= 0 && (text[close - 1] === '`' || text[close + len] === '`')) {
            close = text.indexOf(delimiter, close + len);
          }
          if (close >= 0) codeTicks = len;
        } else if (codeTicks === len) {
          codeTicks = 0;
        }
        index += len - 1;
      } else if (character === '|' && codeTicks === 0) {
        cells.push(current.replace(/^\s+|\s+$/g, ''));
        current = '';
      } else {
        current += character;
      }
    }
    if (escaped) current += '\\';
    cells.push(current.replace(/^\s+|\s+$/g, ''));
    return cells;
  }

  function isTableSeparator(line) {
    const cells = splitTableRow(line);
    return cells.length > 1 && cells.every((cell) => /^:?-{3,}:?$/.test(cell.replace(/[ \t]/g, '')));
  }

  function linkDestinationEnd(text, start) {
    if (text[start] === '<') {
      const end = text.indexOf('>', start + 1);
      return end >= 0 && text[end + 1] === ')' ? end + 1 : -1;
    }
    let depth = 1;
    for (let index = start; index < text.length; index += 1) {
      if (text[index] === '\\') { index += 1; continue; }
      if (text[index] === '(') depth += 1;
      else if (text[index] === ')' && --depth === 0) return index;
    }
    return -1;
  }

  function parseInlineFidelity(value, inherited = {}) {
    const text = fidelityApi.verbatimContentText(value, { maxLength: 2_000_000, sourceLocator: 'inline' });
    // Both export paths use the same inline parser: underscores, autolinks,
    // entities and literal code cannot acquire format-specific semantics.
    return presentationFormat().parseInlineMarkdown(text, inherited);
  }

  function structuralKind(lines, index) {
    const line = lines[index] || '';
    const trimmed = line.trim();
    if (!trimmed) return 'blank';
    if (/^(?:`{3,}|~{3,})/.test(trimmed)) return 'fence';
    if (/^<table\b/i.test(trimmed)) return 'html_table';
    if (/^#{1,6}[ \t]+/.test(trimmed)) return 'heading';
    if (/^(?:[-*_][ \t]*){3,}$/.test(trimmed)) return 'hr';
    if (/^>[ \t]?/.test(trimmed)) return 'quote';
    if (/^\$\$|^\\\[/.test(trimmed)) return 'formula';
    if (/^[ \t]*(?:[-+*]|\d+[.)])[ \t]+/.test(line)) return 'list';
    if (line.includes('|') && isTableSeparator(lines[index + 1] || '')) return 'table';
    return 'paragraph';
  }

  function parseFidelityMarkdown(value) {
    const normalized = fidelityApi.verbatimContentText(value, { maxLength: 2_000_000, sourceLocator: 'markdown' });
    const lines = normalized.split('\n');
    const blocks = [];
    let index = 0;
    while (index < lines.length) {
      const kind = structuralKind(lines, index);
      const line = lines[index];
      const trimmed = line.trim();
      if (kind === 'blank') {
        index += 1;
        continue;
      }
      if (kind === 'fence') {
        const opening = trimmed.match(/^(`{3,}|~{3,})[ \t]*([^ \t`]*)?.*$/);
        const marker = opening[1];
        const language = String(opening[2] || '');
        const content = [];
        index += 1;
        while (index < lines.length && !new RegExp(`^[ \\t]*${marker[0]}{${marker.length},}[ \\t]*$`).test(lines[index])) {
          content.push(lines[index]);
          index += 1;
        }
        if (index < lines.length) index += 1;
        blocks.push({ type: 'code', language, info: trimmed.slice(marker.length).trim(), text: content.join('\n') });
        continue;
      }
      if (kind === 'html_table') {
        const html = [line]; index++;
        while (!/<\/table\s*>/i.test(html[html.length - 1]) && index < lines.length) html.push(lines[index++]);
        const rows = presentationFormat().parseHtmlTable(html.join('\n'));
        if (rows.length) blocks.push({ type: 'table', rows, headerRows: 1 });
        else blocks.push({ type: 'paragraph', spans: parseInlineFidelity(html.join('\n')) });
        continue;
      }
      if (kind === 'heading') {
        const heading = trimmed.match(/^(#{1,6})[ \t]+([\s\S]*)$/);
        blocks.push({ type: 'heading', level: heading[1].length, spans: parseInlineFidelity(heading[2]) });
        index += 1;
        continue;
      }
      if (kind === 'hr') {
        blocks.push({ type: 'hr' });
        index += 1;
        continue;
      }
      if (kind === 'table') {
        const rows = [splitTableRow(line)];
        const alignments=splitTableRow(lines[index+1]).map(cell=>cell.trim().startsWith(':')&&cell.trim().endsWith(':')?'center':cell.trim().endsWith(':')?'right':'left');
        index += 2;
        while (index < lines.length && lines[index].trim() && lines[index].includes('|')) {
          rows.push(splitTableRow(lines[index]));
          index += 1;
        }
        const width = Math.max(...rows.map((row) => row.length));
        blocks.push({ type: 'table', alignments, rows: rows.map((row) => [...row.map((cell) => {
          const fit = fidelityApi.normalizeTableCellForPrintFit ? fidelityApi.normalizeTableCellForPrintFit(cell) : cell;
          return presentationFormat().normalizeCellBreaks(fit);
        }), ...Array(width - row.length).fill('')]), headerRows: 1 });
        continue;
      }
      if (kind === 'quote') {
        const quote = [];
        while (index < lines.length && structuralKind(lines, index) === 'quote') {
          quote.push(lines[index].trimStart().replace(/^>[ \t]?/, ''));
          index += 1;
        }
        blocks.push({ type: 'quote', spans: parseInlineFidelity(quote.join('\n')) });
        continue;
      }
      if (kind === 'formula') {
        const isBracket = trimmed.startsWith('\\[');
        const closingPattern = isBracket ? /\\\]/ : /\$\$/;
        if (isBracket && trimmed.startsWith('\\[') && trimmed.length > 2 && trimmed.endsWith('\\]')) {
          const inner = trimmed.slice(2, -2).trim();
          const compiled = fidelityApi.compileLatexToReadableUnicode(inner, { isBlock: true });
          blocks.push({ type: 'formula', sourceText: compiled, rawSource: inner, mathAst: fidelityApi.parseMathToAst(inner), spans: [{text:compiled}] });
          index += 1;
          continue;
        }
        if (!isBracket && trimmed.startsWith('$$') && trimmed.length > 2 && trimmed.endsWith('$$') && trimmed !== '$$') {
          const inner = trimmed.slice(2, -2).trim();
          const compiled = fidelityApi.compileLatexToReadableUnicode(inner, { isBlock: true });
          blocks.push({ type: 'formula', sourceText: compiled, rawSource: inner, mathAst: fidelityApi.parseMathToAst(inner), spans: [{text:compiled}] });
          index += 1;
          continue;
        }
        const formulaLines = [trimmed.slice(2)];
        index += 1;
        while (index < lines.length && !closingPattern.test(lines[index])) {
          formulaLines.push(lines[index]);
          index += 1;
        }
        if (index < lines.length) {
          const closingLine = lines[index];
          const closeIdx = isBracket ? closingLine.indexOf('\\]') : closingLine.indexOf('$$');
          if (closeIdx >= 0) formulaLines.push(closingLine.slice(0, closeIdx));
          index += 1;
        }
        const inner = formulaLines.join('\n').trim();
        const compiled = fidelityApi.compileLatexToReadableUnicode(inner, { isBlock: true });
        blocks.push({ type: 'formula', sourceText: compiled, rawSource: inner, mathAst: fidelityApi.parseMathToAst(inner), spans: [{text:compiled}] });
        continue;
      }
      if (kind === 'list') {
        const first = line.match(/^([ \t]*)([-+*]|\d+[.)])[ \t]+([\s\S]*)$/);
        const ordered = /^\d/.test(first[2]);
        const items = [];
        while (index < lines.length) {
          const current = lines[index].match(/^([ \t]*)([-+*]|\d+[.)])[ \t]+([\s\S]*)$/);
          if (!current || /^\d/.test(current[2]) !== ordered) break;
          const level=Math.floor(current[1].replace(/\t/g,'    ').length/2), content=[current[3]];
          index++;
          while(index<lines.length && structuralKind(lines,index)==='paragraph' && /^[ \t]{2,}/.test(lines[index])) content.push(lines[index++].trimStart());
          items.push({level,ordinal:ordered?parseInt(current[2],10):undefined,spans:parseInlineFidelity(content.join(' '))});
        }
        blocks.push({ type: 'list', ordered, items });
        continue;
      }
      const paragraph = [line];
      index += 1;
      while (index < lines.length && structuralKind(lines, index) === 'paragraph') {
        paragraph.push(lines[index]);
        index += 1;
      }
      blocks.push({ type: 'paragraph', spans: parseInlineFidelity(paragraph.join('\n')) });
    }
    return blocks;
  }

  return Object.freeze({ schemaVersion: 'FidelityMarkdownV1', parseFidelityMarkdown, parseInlineFidelity, splitTableRow });
});

