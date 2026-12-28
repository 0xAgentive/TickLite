(function initDocPdfCodeLineFragments(root, factory) {
  const api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else Object.defineProperty(root, 'DocPdfCodeLineFragments', { value: Object.freeze(api), configurable: false, writable: false });
})(typeof globalThis !== 'undefined' ? globalThis : this, function createDocPdfCodeLineFragments() {
  'use strict';
  // Offsets refer to the original UTF-16 source, never to synthetic insets.
  const segmenter = typeof Intl?.Segmenter === 'function' ? new Intl.Segmenter('und', { granularity: 'grapheme' }) : null;
  const delimiter = /[\/\\\-_.?&=:]/u;
  function invariant(message) {
    const error = new Error(`PDF_CODE_FRAGMENT_INVARIANT_FAILED: ${message}`);
    error.code = 'PDF_CODE_FRAGMENT_INVARIANT_FAILED';
    return error;
  }
  function graphemes(value) { return segmenter ? Array.from(segmenter.segment(value), item => item.segment) : Array.from(value); }
  function naturalParts(value) {
    const parts = []; let current = '';
    const str = String(value ?? '');
    for (let i = 0; i < str.length; i++) {
      const scalar = str[i];
      if (delimiter.test(scalar)) {
        if (current) parts.push(current);
        parts.push(scalar);
        current = '';
      } else if (i > 0 && /[a-z]/u.test(str[i - 1]) && /[A-Z]/u.test(scalar)) {
        if (current) parts.push(current);
        current = scalar;
      } else {
        current += scalar;
      }
    }
    if (current) parts.push(current);
    return parts;
  }
  function breakLongToken(value, maxWidth, measure) {
    const text = String(value ?? '');
    if (!(maxWidth > 0) || typeof measure !== 'function') throw invariant('invalid layout inputs');
    if (measure(text) <= maxWidth) return [text];
    const lines = []; let current = '';
    for (const part of naturalParts(text)) {
      if (current && measure(current + part) > maxWidth) { lines.push(current); current = ''; }
      if (measure(part) <= maxWidth) { current += part; continue; }
      for (const cluster of graphemes(part)) {
        if (measure(cluster) > maxWidth + 0.001) throw invariant('one grapheme exceeds the line width');
        if (current && measure(current + cluster) > maxWidth) { lines.push(current); current = ''; }
        current += cluster;
      }
    }
    if (current || !lines.length) lines.push(current);
    return lines;
  }
  function sameStyle(a = {}, b = {}) {
    return Boolean(a.bold) === Boolean(b.bold) && Boolean(a.italic) === Boolean(b.italic)
      && a.mathAst === b.mathAst && a.mathScale === b.mathScale && Boolean(a.code) === Boolean(b.code) && Boolean(a.noPill) === Boolean(b.noPill) && (a.href || '') === (b.href || '');
  }
  function append(parts, next) {
    if (!next.text) return;
    const last = parts[parts.length - 1];
    if (last && sameStyle(last.style, next.style)) last.text += next.text;
    else parts.push({ ...next, style: { ...(next.style || {}) } });
  }
  function sliceParts(parts, start, end) {
    const result = []; let offset = 0;
    for (const part of parts) {
      const lo = Math.max(0, start - offset), hi = Math.min(part.text.length, end - offset);
      if (lo < hi) append(result, { ...part, text: part.text.slice(lo, hi) });
      offset += part.text.length;
      if (offset >= end) break;
    }
    return result;
  }
  function partsWidth(parts, measure, codePadding = 0) {
    return parts.reduce((sum, part) => sum + measure(part.text, part.style || {}) + (part.style?.code && !part.style.noPill ? codePadding * 2 : 0), 0);
  }
  function joined(a, b) {
    const result = a.map(part => ({ ...part }));
    for (const part of b) append(result, part);
    return result;
  }
  function wrapStyledSpans(spans, maxWidth, measure, options = {}) {
    if (!(maxWidth > 0) || typeof measure !== 'function') throw invariant('invalid rich layout inputs');
    const codePadding = Number(options.codePadding) || 0;
    // Words spanning emphasis or font changes remain one lexical token.
    const groups = [];
    for (const span of spans || []) {
      const style = span.style || { bold: span.bold, italic: span.italic, code: span.code, href: span.href || '', mathAst:span.mathAst, mathScale:span.mathScale };
      if (style.mathAst) { groups.push({kind:'math',parts:[{text:String(span.text ?? ''),style}]}); continue; }
      const rawText = String(span.text ?? '').replace(/\r\n?/g, '\n');
      const expandedText = style.code ? expandTabs(rawText, 4) : rawText.replace(/\t/g, '    ');
      for (const piece of expandedText.match(/\n|[^\S\n]+|[^\s]+/gu) || []) {
        const kind = piece === '\n' ? 'newline' : /^\s+$/u.test(piece) ? 'space' : 'word';
        const last = groups[groups.length - 1];
        if (kind !== 'newline' && last?.kind === kind) append(last.parts, { text: piece, style });
        else groups.push({ kind, parts: [{ text: piece, style }] });
      }
    }
    const lines = []; let line = [], pending = [];
    const width = parts => partsWidth(parts, measure, codePadding);
    const flush = () => { lines.push(line); line = []; pending = []; };
    for (let group of groups) {
      if (group.kind === 'newline') { flush(); continue; }
      if (group.kind === 'space') { if (line.length) pending = group.parts; continue; }
      const candidate = joined(joined(line, pending), group.parts);
      if (width(candidate) <= maxWidth + 0.001) { line = candidate; pending = []; continue; }
      if (line.length) flush();
      if (width(group.parts) <= maxWidth + 0.001) { line = group.parts.map(part => ({ ...part })); continue; }
      if (group.kind === 'math') {
        const plainParts = group.parts.map(p => {
          const s = { ...(p.style || {}) };
          delete s.mathAst;
          delete s.mathScale;
          return { ...p, style: s };
        });
        group = { kind: 'word', parts: plainParts };
      }
      const text = group.parts.map(part => part.text).join(''); let offset = 0;
      for (const part of naturalParts(text)) {
        const end = offset + part.length, styled = sliceParts(group.parts, offset, end);
        if (line.length && width(joined(line, styled)) > maxWidth + 0.001) flush();
        if (width(styled) <= maxWidth + 0.001) line = joined(line, styled);
        else {
          let at = offset;
          for (const cluster of graphemes(part)) {
            const fragment = sliceParts(group.parts, at, at + cluster.length);
            if (width(fragment) > maxWidth + 0.001) throw invariant('one styled grapheme exceeds the line width');
            if (line.length && width(joined(line, fragment)) > maxWidth + 0.001) flush();
            line = joined(line, fragment); at += cluster.length;
          }
        }
        offset = end;
      }
    }
    if (line.length || !lines.length || groups[groups.length - 1]?.kind === 'newline') lines.push(line);
    return lines;
  }
  function expandTabs(value, tabSize = 4) {
    let column = 0, text = '';
    for (const cluster of graphemes(String(value ?? ''))) {
      const expanded = cluster === '\t' ? ' '.repeat(tabSize - column % tabSize) : cluster;
      text += expanded; column += cluster === '\t' ? expanded.length : 1;
    }
    return text;
  }
  function fragmentCodeLine(sourceLine, maxWidth, measure, tabSize = 4) {
    const source = String(sourceLine ?? '');
    if (!(maxWidth > 0) || typeof measure !== 'function') throw invariant('invalid layout inputs');
    const stop = Number.isInteger(tabSize) && tabSize > 0 ? tabSize : 4;
    if (!source) return [{ logicalLineId: 'line-1', fragmentIndex: 0, sourceStart: 0, sourceEnd: 0, visibleText: '', copyText: '', softWrap: false, continuationIndent: '' }];
    const units = []; let offset = 0, column = 0;
    for (const cluster of graphemes(source)) {
      const visible = cluster === '\t' ? ' '.repeat(stop - column % stop) : cluster;
      units.push({ start: offset, end: offset + cluster.length, text: visible });
      offset += cluster.length; column += cluster === '\t' ? visible.length : 1;
    }
    const preferredIndent = expandTabs(source.match(/^[ \t]*/u)[0], stop) + '  ';
    const fragments = []; let start = 0, end = 0, visible = '', indent = '';
    const flush = () => {
      if (end <= start) return;
      fragments.push({ logicalLineId: 'line-1', fragmentIndex: fragments.length, sourceStart: start, sourceEnd: end,
        visibleText: indent + visible, copyText: source.slice(start, end), softWrap: end < source.length, continuationIndent: indent });
      start = end; visible = ''; indent = preferredIndent;
    };
    const fitIndent = tokenWidth => {
      if (tokenWidth > maxWidth) return;
      // Reduce a pathological synthetic inset instead of splitting a fitting word.
      while (indent && measure(indent) + tokenWidth > maxWidth + 0.001) indent = indent.slice(0, -1);
    };
    const consume = part => {
      const partText = part.map(unit => unit.text).join('');
      if (visible && measure(indent + visible + partText) > maxWidth + 0.001) flush();
      fitIndent(measure(partText));
      if (measure(indent + partText) <= maxWidth + 0.001) { visible += partText; end = part[part.length - 1].end; return; }
      for (const unit of part) {
        if (visible && measure(indent + visible + unit.text) > maxWidth + 0.001) flush();
        fitIndent(measure(unit.text));
        if (measure(indent + unit.text) > maxWidth + 0.001) throw invariant('one code cell exceeds the line width');
        visible += unit.text; end = unit.end;
      }
    };
    let index = 0;
    while (index < units.length) {
      const begin = index, space = /^[ \t]+$/u.test(source.slice(units[index].start, units[index].end));
      while (index < units.length && /^[ \t]+$/u.test(source.slice(units[index].start, units[index].end)) === space) index++;
      const token = units.slice(begin, index), tokenText = token.map(unit => unit.text).join('');
      if (measure(tokenText) <= maxWidth + 0.001 || space) consume(token);
      else {
        let part = [];
        for (const unit of token) {
          if (delimiter.test(unit.text)) { if (part.length) consume(part); consume([unit]); part = []; }
          else part.push(unit);
        }
        if (part.length) consume(part);
      }
    }
    flush(); assertFragmentMap(source, fragments); return fragments;
  }
  function assertFragmentMap(sourceLine, fragments) {
    const source = String(sourceLine ?? '');
    if (!Array.isArray(fragments) || !fragments.length) throw invariant('fragment list is empty');
    const boundaries = new Set([0]); let offset = 0;
    for (const cluster of graphemes(source)) { offset += cluster.length; boundaries.add(offset); }
    let expectedStart = 0, reconstructed = '';
    fragments.forEach((fragment, index) => {
      if (fragment.fragmentIndex !== index) throw invariant(`fragment index at ${index}`);
      if (fragment.sourceStart !== expectedStart) throw invariant(`gap or overlap before fragment ${index}`);
      if (!boundaries.has(fragment.sourceStart) || !boundaries.has(fragment.sourceEnd)) throw invariant(`non-grapheme boundary at ${index}`);
      if (fragment.sourceEnd < fragment.sourceStart) throw invariant(`negative range at ${index}`);
      if (fragment.copyText !== source.slice(fragment.sourceStart, fragment.sourceEnd)) throw invariant(`copyText mismatch at ${index}`);
      if (fragment.softWrap !== (fragment.sourceEnd < source.length)) throw invariant(`softWrap mismatch at ${index}`);
      expectedStart = fragment.sourceEnd; reconstructed += fragment.copyText;
    });
    if (expectedStart !== source.length || reconstructed !== source) throw invariant('source reconstruction mismatch');
    return true;
  }
  function proportionalColumnWidths(rows, totalWidth, measure, options = {}) {
    const columns = Math.max(1, ...(rows || []).map(row => row.length));
    if (!(totalWidth > 0)) throw invariant('invalid table width');
    if (columns === 1) return [totalWidth];
    const padding = Number(options.padding) || 10;
    const universalMin = totalWidth * Math.min(0.10, 1 / columns), maximum = totalWidth * Math.max(0.55, 1 / columns);
    const headerRow = (rows && rows[0]) || [];
    const minWidths = Array.from({ length: columns }, (_, c) => {
      const header = String(headerRow[c] ?? '').trim();
      let minRatio = Math.min(0.10, 1 / columns);
      if (/\b(?:статус|status|audit|аудит)\b/i.test(header)) {
        minRatio = Math.max(minRatio, 0.14);
      } else if (/^(?:#|id|№|код)\b/i.test(header)) {
        minRatio = Math.max(minRatio, 0.08);
      }
      return totalWidth * minRatio;
    });
    const minSum = minWidths.reduce((sum, w) => sum + w, 0);
    const scaling = minSum > totalWidth * 0.85 ? (totalWidth * 0.85) / minSum : 1;
    const effectiveMins = minWidths.map(w => w * scaling);

    const stats = Array.from({ length: columns }, () => ({ lines: [], longest: 0, length: 0 }));
    for (const row of rows || []) for (let c = 0; c < columns; c++) {
      const text = String(row[c] ?? '').replace(/<br\s*\/?>/gi, '\n'), stat = stats[c];
      stat.length = Math.max(stat.length, Array.from(text).length);
      for (const line of text.split(/\r?\n/u)) stat.lines.push(measure(line));
      for (const word of text.match(/[\p{L}\p{N}]+/gu) || []) {
        for (const subPart of naturalParts(word)) {
          stat.longest = Math.max(stat.longest, measure(subPart));
        }
      }
    }
    const weights = stats.map(stat => {
      const sorted = stat.lines.sort((a, b) => a - b), p75 = sorted[Math.max(0, Math.ceil(sorted.length * 0.75) - 1)] || 0;
      return Math.max(1, stat.longest + padding, Math.sqrt(stat.length) * 7, Math.min(totalWidth * 0.55, p75 * 0.65 + padding));
    });
    // Honor longest-word floors whenever they are jointly feasible. If not,
    // relax only the excess over the column minimum, preserving all bounds.
    const floors = stats.map((stat, c) => Math.min(maximum, Math.max(effectiveMins[c], stat.longest + padding)));
    const excess = floors.reduce((sum, value, c) => sum + value - effectiveMins[c], 0);
    const totalMinEff = effectiveMins.reduce((sum, m) => sum + m, 0);
    const budget = totalWidth - totalMinEff;
    const relaxation = excess > budget && excess > 0 ? budget / excess : 1;
    const widths = floors.map((value, c) => effectiveMins[c] + (value - effectiveMins[c]) * relaxation);
    let remaining = totalWidth - widths.reduce((sum, value) => sum + value, 0);
    let active = widths.map((_, index) => index);
    while (remaining > 0.000001 && active.length) {
      const sum = active.reduce((n, index) => n + weights[index], 0), before = remaining;
      for (const index of active) {
        const take = Math.min(before * weights[index] / sum, maximum - widths[index]);
        widths[index] += take; remaining -= take;
      }
      active = active.filter(index => widths[index] < maximum - 0.000001);
      if (before - remaining < 0.000001) break;
    }
    widths[widths.length - 1] += totalWidth - widths.reduce((sum, width) => sum + width, 0);
    return widths;
  }
  return Object.freeze({ schemaVersion: 'CodeLineFragmentV2', fragmentCodeLine, assertFragmentMap,
    breakLongToken, wrapStyledSpans, partsWidth, proportionalColumnWidths, expandTabs });
});
