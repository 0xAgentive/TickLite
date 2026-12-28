(function initDocPdfFormat(root, factory) {
  const brandingApi = root.DocPdfBranding || (typeof require === 'function' ? require('./branding.js') : null);
  const fidelityApi = root.DocPdfContentFidelity || (typeof require === 'function' ? require('./content-fidelity.js') : null);
  const api = factory(brandingApi, fidelityApi);
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.DocPdfFormat = api;
})(typeof globalThis !== 'undefined' ? globalThis : this, function createDocPdfFormat(brandingApi, fidelityApi) {
  'use strict';

  const fidelity = () => fidelityApi || globalThis.DocPdfContentFidelity || (typeof require === 'function' ? require('./content-fidelity.js') : null);

  // Decode only during presentation parsing. Fenced/inline source code is
  // verbatim; decoded angle brackets are never reinterpreted as HTML markup.
  function decodeHtmlEntities(value) {
    const named = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'", nbsp: '\u00a0' };
    return String(value ?? '').replace(/&(#x[0-9a-f]+|#\d+|amp|lt|gt|quot|apos|nbsp);/gi, (entity, name) => {
      if (name[0] !== '#') return named[name.toLowerCase()] ?? entity;
      const cp = /^#x/i.test(name) ? parseInt(name.slice(2), 16) : Number(name.slice(1));
      return cp > 0 && cp <= 0x10ffff && !(cp >= 0xd800 && cp <= 0xdfff) ? String.fromCodePoint(cp) : '\ufffd';
    });
  }
  function normalizeCellBreaks(value) {
    return String(value ?? '').replace(/\r\n?/g, '\n').replace(/(`+)([\s\S]*?)\1|<br\s*\/?>/gi, match => match[0] === '`' ? match : '\n');
  }
  function parseHtmlTable(value) {
    const rows = [], occupancy = [];
    let rowIndex = 0;
    const inline = text => String(text).replace(/<br\s*\/?>/gi, '\n')
      .replace(/<\/(?:p|div|li)\s*>\s*(?=<|\S)/gi, '\n')
      .replace(/<(strong|b)\b[^>]*>([\s\S]*?)<\/\1\s*>/gi, '**$2**')
      .replace(/<(em|i)\b[^>]*>([\s\S]*?)<\/\1\s*>/gi, '*$2*')
      .replace(/<code\b[^>]*>([\s\S]*?)<\/code\s*>/gi, (_m, body) => {
        const ticks = '`'.repeat(Math.max(1, ...Array.from(body.matchAll(/`+/g), m => m[0].length + 1)));
        return ticks + decodeHtmlEntities(body.replace(/<[^>]*>/g, '')) + ticks;
      }).replace(/<[^>]*>/g, '').trim();
    for (const match of String(value).matchAll(/<tr\b[^>]*>([\s\S]*?)<\/tr\s*>/gi)) {
      const row = []; let column = 0;
      const fillOccupied = () => {
        while ((occupancy[column] || 0) > rowIndex) { row[column] = ''; column++; }
      };
      for (const cell of match[1].matchAll(/<(td|th)\b([^>]*)>([\s\S]*?)<\/\1\s*>/gi)) {
        fillOccupied();
        const attr = name => {
          const found = cell[2].match(new RegExp('\\b' + name + '\\s*=\\s*["\\\']?(\\d+)', 'i'));
          return Math.min(100, Math.max(1, Number(found?.[1]) || 1));
        };
        const colspan = attr('colspan'), rowspan = attr('rowspan');
        row[column] = inline(cell[3]);
        for (let c = 0; c < colspan; c++) {
          if (c) row[column + c] = '';
          occupancy[column + c] = rowIndex + rowspan;
        }
        column += colspan;
      }
      fillOccupied();
      if (row.length) { rows.push(row); rowIndex++; }
    }
    const columns = Math.max(0, ...rows.map(row => row.length));
    return rows.map(row => Array.from({ length: columns }, (_, i) => row[i] ?? ''));
  }
  function serializeTableCell(value) {
    // Pipe-table cells require a canonical HTML hard break in Markdown source.
    // Physical newlines would create a new row, so only AST cells use LF.
    return normalizeCellBreaks(value).replace(/\n/g, '<br>');
  }
  function normalizePresentationMarkdown(value, options = {}) {
    let raw = String(value ?? '').replace(/\r\n?/g, '\n');
    const fid = fidelity();
    if (options.convertMath !== false && fid && typeof fid.convertMarkdownMathToReadable === 'function') {
      raw = fid.convertMarkdownMathToReadable(raw);
    }
    const fitOptions = { allowWbr: options.allowWbr === true };
    const lines = raw.split('\n');
    const out = []; let fence = null;
    for (let i = 0; i < lines.length; i++) {
      const line = lines[i];
      if (fence) {
        out.push(line);
        const close = line.match(/^ {0,3}(`+|~+)[ \t]*$/);
        if (close && close[1][0] === fence[0] && close[1].length >= fence.length) fence = null;
        continue;
      }
      const open = line.match(/^ {0,3}(`{3,}|~{3,})(.*)$/);
      if (open) { fence = open[1]; out.push(line); continue; }
      if (/^\s*<table\b/i.test(line)) {
        const html = [line];
        while (!/<\/table\s*>/i.test(html[html.length - 1]) && i + 1 < lines.length) html.push(lines[++i]);
        const rows = parseHtmlTable(html.join('\n'));
        if (rows.length) {
          const encode = row => '| ' + row.map(cell => {
            const fit = fid?.normalizeTableCellForPrintFit ? fid.normalizeTableCellForPrintFit(cell, fitOptions) : cell;
            return serializeTableCell(fit).replace(/(?<!\\)\|/g, '\\|');
          }).join(' | ') + ' |';
          out.push(encode(rows[0]), '| ' + rows[0].map(() => '---').join(' | ') + ' |', ...rows.slice(1).map(encode));
          continue;
        }
        out.push(...html); continue;
      }
      // Leave entities escaped in Markdown source: decoding belongs to its text
      // parser, otherwise &lt;br&gt; becomes an unintended new hard break.
      if (line.includes('|')) {
        const trimmed = line.trim();
        if (/^\|?\s*:?-{3,}:?\s*(\|\s*:?-{3,}:?\s*)+\|?$/.test(trimmed)) {
          out.push(line);
        } else if (/^\|.*\|\s*$/.test(trimmed)) {
          const cells = splitMarkdownTableRow(trimmed);
          const normalized = cells.map(cell => {
            const fit = fid?.normalizeTableCellForPrintFit ? fid.normalizeTableCellForPrintFit(cell, fitOptions) : cell;
            return serializeTableCell(fit).replace(/(?<!\\)\|/g, '\\|');
          });
          out.push('| ' + normalized.join(' | ') + ' |');
        } else {
          out.push(serializeTableCell(line));
        }
      } else {
        out.push(line);
      }
    }
    return out.join('\n');
  }

  function normalizePlatformKey(value, fallback = 'ai') {
    const raw = String(value || fallback).trim().toLowerCase();
    const aliases = {
      'chatgpt': 'chatgpt',
      'chat.openai.com': 'chatgpt',
      'google ai studio': 'googleaistudio',
      'ai studio': 'googleaistudio',
      'googleaistudio': 'googleaistudio',
      'gemini': 'gemini',
      'claude': 'claude',
      'deepseek': 'deepseek',
      'microsoft copilot': 'copilot',
      'github copilot': 'githubcopilot',
      'perplexity': 'perplexity',
      'grok': 'grok',
      'notebooklm': 'notebooklm',
      'poe': 'poe',
      'kimi': 'kimi'
    };
    if (aliases[raw]) return aliases[raw];
    return raw
      .normalize('NFKD')
      .replace(/[^a-z0-9]+/g, '')
      .slice(0, 48) || fallback;
  }

  function normalizeLanguage(value) {
    return String(value || '').toLowerCase().startsWith('ru') ? 'ru' : 'en';
  }

  function normalizeTimestampValue(value) {
    if (value == null || value === '') return value;
    if (value instanceof Date) return value;
    if (typeof value === 'number') {
      if (!Number.isFinite(value)) return value;
      const absolute = Math.abs(value);
      return absolute > 0 && absolute < 100_000_000_000 ? value * 1000 : value;
    }
    const text = String(value).trim();
    if (/^[+-]?\d+(?:\.\d+)?$/.test(text)) {
      const numeric = Number(text);
      if (Number.isFinite(numeric)) return normalizeTimestampValue(numeric);
    }
    return value;
  }

  // A source date is never inferred from export time or from an adjacent message.
  function getMessageTimestamp(message) {
    for (const value of [message?.timestamp, message?.createdAt, message?.created_at, message?.create_time]) {
      if (value == null || value === '' || typeof value === 'boolean') continue;
      const date = new Date(normalizeTimestampValue(value));
      if (Number.isFinite(date.getTime())) return date.toISOString();
    }
    return '';
  }

  function formatMessageTime(value) {
    if (value == null || value === '') return '';
    if (typeof value === 'string') {
      const trimmed = value.trim();
      if (/^\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}$/.test(trimmed)) return trimmed;
      if (/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}/.test(trimmed)) {
        const parsed = new Date(trimmed);
        if (!Number.isNaN(parsed.getTime())) return formatLocalDate(parsed);
      }
    }
    const date = new Date(normalizeTimestampValue(value));
    return Number.isNaN(date.getTime()) ? '' : formatLocalDate(date);
  }

  function formatLocalDate(date) {
    const pad = (number) => String(number).padStart(2, '0');
    return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
  }

  function formatExportDate(value, language = 'en') {
    const date = new Date(normalizeTimestampValue(value || Date.now()));
    const safe = Number.isNaN(date.getTime()) ? new Date() : date;
    const pad = (number) => String(number).padStart(2, '0');
    if (normalizeLanguage(language) === 'ru') {
      return `${pad(safe.getDate())}.${pad(safe.getMonth() + 1)}.${safe.getFullYear()}, ${pad(safe.getHours())}:${pad(safe.getMinutes())}`;
    }
    return `${safe.getFullYear()}-${pad(safe.getMonth() + 1)}-${pad(safe.getDate())} ${pad(safe.getHours())}:${pad(safe.getMinutes())}`;
  }

  function getMessageBlocks(message, includeThinking = true, language = 'en') {
    return getMarkdownMessageBlocks(message, {}, includeThinking, language);
  }

  function platformDisplayName(conversation, message) {
    const isDeepResearch = Boolean(
      conversation?.isDeepResearch ||
      message?.isDeepResearch ||
      String(conversation?.site || '').toLowerCase().includes('deep research') ||
      String(message?.displayModel || '').toLowerCase().includes('deep research') ||
      String(conversation?.extractionModeKey || '').toLowerCase().includes('deepresearch')
    );
    if (isDeepResearch) {
      return 'Gemini (Deep Research)';
    }
    const value = String(message?.displayModel || conversation?.site || message?.model || 'AI').replace(/\s+/g, ' ').trim();
    const aliases = {
      chatgpt: 'ChatGPT',
      googleaistudio: 'Google AI Studio',
      gemini: 'Gemini',
      claude: 'Claude',
      deepseek: 'DeepSeek',
      copilot: 'Microsoft Copilot',
      perplexity: 'Perplexity',
      grok: 'Grok',
      notebooklm: 'NotebookLM',
      poe: 'Poe',
      kimi: 'Kimi'
    };
    return aliases[value.toLowerCase()] || value || 'AI';
  }

  function preciseModelLabel(message, conversation = null) {
    const generic = new Set([
      '', 'ai', 'assistant', 'model', 'chatgpt', 'gemini', 'google ai studio', 'googleaistudio',
      'claude', 'deepseek', 'copilot', 'microsoft copilot', 'perplexity', 'grok', 'notebooklm', 'poe', 'kimi'
    ]);
    const candidates = [message?.modelId, message?.displayModel, message?.model]
      .map((value) => String(value || '').replace(/\s+/g, ' ').trim())
      .filter(Boolean);
    const platform = String(conversation?.site || '').replace(/\s+/g, ' ').trim().toLowerCase();
    for (const candidate of candidates) {
      const lowered = candidate.toLowerCase();
      if (generic.has(lowered) || (platform && lowered === platform)) continue;
      if (/\d|[-_.](?:pro|mini|max|flash|sonnet|opus|haiku|turbo|preview|thinking|deep research)\b/i.test(candidate)) return candidate;
      if (message?.modelId && candidate === String(message.modelId).trim()) return candidate;
    }
    return '';
  }

  function collectModelIds(conversation) {
    const output = [];
    const seen = new Set();
    const isDeepResearch = Boolean(
      conversation?.isDeepResearch ||
      conversation?.messages?.some((m) => m?.isDeepResearch || String(m?.displayModel || '').toLowerCase().includes('deep research')) ||
      String(conversation?.site || '').toLowerCase().includes('deep research')
    );
    if (isDeepResearch) {
      output.push('Deep Research');
      seen.add('deep research');
    }
    for (const message of Array.isArray(conversation?.messages) ? conversation.messages : []) {
      const label = preciseModelLabel(message, conversation);
      if (!label) continue;
      const key = label.toLowerCase();
      if (seen.has(key)) continue;
      seen.add(key);
      output.push(label);
    }
    return output.slice(0, 12);
  }

  function messageModelLabel(message, conversation) {
    return preciseModelLabel(message, conversation) || platformDisplayName(conversation, message);
  }


  const INTERNAL_REFERENCE_ID_RE = /\bturn\d+(?:file|search|view|news|fetch|image|product|finance|sports|forecast|time)\d+\b/gi;
  const TRACKING_QUERY_KEYS = new Set([
    'utm_source', 'utm_medium', 'utm_campaign', 'utm_term', 'utm_content', 'utm_id',
    'gclid', 'dclid', 'fbclid', 'msclkid', 'mc_cid', 'mc_eid'
  ]);

  function cleanTrackingUrl(value) {
    const raw = String(value || '').trim().replace(/^<|>$/g, '');
    if (!/^https?:\/\//i.test(raw)) return raw;
    try {
      const url = new URL(raw);
      for (const key of [...url.searchParams.keys()]) {
        if (TRACKING_QUERY_KEYS.has(key.toLowerCase())) url.searchParams.delete(key);
      }
      if (/^(?:www\.)?(?:youtube\.com|youtu\.be)$/i.test(url.hostname)) {
        url.searchParams.delete('si');
        if (url.searchParams.get('feature') === 'shared') url.searchParams.delete('feature');
      }
      return url.toString().replace(/\?$/, '').replace(/\/$/, (match) => url.pathname === '/' && !url.search && !url.hash ? match : match);
    } catch (_) {
      return raw;
    }
  }

  function stripInternalReferenceArtifacts(value) {
    let text = String(value || '');
    text = text
      .replace(/\uE200[\s\S]*?\uE201/g, '')
      .replace(/\uE200(?:filecite|cite)\uE202turn\d+(?:file|search|view|news|fetch|image|product|finance|sports|forecast|time)\d+(?:\uE202turn\d+(?:file|search|view|news|fetch|image|product|finance|sports|forecast|time)\d+)*(?:\uE201)?/gi, '')
      .replace(/\[(?:cite_start|cite_end)\]/gi, '')
      .replace(/\[cite:\s*[^\]]+\]/gi, '')
      .replace(/(?:filecite|cite)\s*[:：]?\s*turn\d+(?:file|search|view|news|fetch|image|product|finance|sports|forecast|time)\d+/gi, '')
      .replace(/【\s*turn\d+(?:file|search|view|news|fetch|image|product|finance|sports|forecast|time)\d+\s*】/gi, '')
      .replace(INTERNAL_REFERENCE_ID_RE, '')
      .replace(/[\uE200\uE201\uE202]/g, '');

    // Collapse source-card wrappers to a normal link when the host exported a favicon card.
    text = text.replace(/\[!\\?\[[^\]]*\\?\]\([^\n)]*\)\s*([^\]]*)\]\((https?:\/\/[^\s)]+)\)/gi, (_match, label, href) => {
      const cleanedHref = cleanTrackingUrl(href);
      let title = String(label || '').replace(/^\s*[+·]\s*/, '').replace(/\+\d+\s*$/, '').trim();
      if (!title) {
        try { title = new URL(cleanedHref).hostname.replace(/^www\./i, ''); } catch (_) { title = 'Source'; }
      }
      return `[${title}](${cleanedHref})`;
    });

    // Remove tracking parameters without changing the visible link label.
    text = text.replace(/(https?:\/\/[^\s<>\])]+)/gi, (url) => cleanTrackingUrl(url));

    // A citation often arrives as "([Title](url))". Parentheses add visual noise and no meaning.
    text = text.replace(/\(\s*(\[[^\]\n]+\]\((?:<)?https?:\/\/[^\n]+?\)(?:>)?)\s*\)/g, '$1');
    text = text.replace(/\(\s*\)/g, '');
    return text;
  }

  function removeLeadingToolInvocation(value) {
    const lines = String(value || '').split('\n');
    const first = lines.findIndex((line) => line.trim());
    if (first < 0) return '';
    lines[first] = lines[first]
      .replace(/^\s*@(?:Поиск в сети|Search the web|Web Search|Browse)(?=\s|:|—|-|$)[\s:—-]*/i, '')
      .replace(/^\s*\/(?:search|browse)(?=\s|:|—|-|$)[\s:—-]*/i, '');
    if (!lines[first].trim()) lines.splice(first, 1);
    return lines.join('\n');
  }

  function normalizeMarkdownSpacing(value) {
    const lines = String(value || '').replace(/\r\n?/g, '\n').split('\n');
    const output = [];
    let inFence = false;
    let previousType = 'blank';

    const pushBlank = () => {
      if (output.length && output[output.length - 1] !== '') output.push('');
    };
    const classify = (line) => {
      const trimmed = line.trim();
      if (!trimmed) return 'blank';
      if (/^(?:```|~~~)/.test(trimmed)) return 'fence';
      if (/^#{1,6}\s+/.test(trimmed)) return 'heading';
      if (/^(?:[-*_]\s*){3,}$/.test(trimmed)) return 'hr';
      if (/^>\s?/.test(trimmed)) return 'quote';
      if (/^\s*(?:[-+*]|\d+[.)])\s+/.test(line)) return 'list';
      if (/^\s*\|.*\|\s*$/.test(line)) return 'table';
      return 'paragraph';
    };

    for (let line of lines) {
      const trimmed = line.trim();
      if (/^(?:```|~~~)/.test(trimmed)) {
        if (!inFence && previousType !== 'blank') pushBlank();
        output.push(line.replace(/[ \t]+$/g, ''));
        inFence = !inFence;
        previousType = 'fence';
        if (!inFence) pushBlank();
        continue;
      }
      if (inFence) {
        output.push(line);
        continue;
      }

      line = line
        .replace(/^(\s*)[•●▪◦]\s+/, '$1- ')
        .replace(/^(\s*)[–—]\s+/, '$1- ')
        .replace(/^(\s*)(\d+)[)]\s+/, '$1$2. ')
        .replace(/^(\s*#{1,6})([^#\s])/, '$1 $2')
        .replace(/[ \t]+$/g, '');

      const type = classify(line);
      if (type === 'blank') {
        pushBlank();
        previousType = 'blank';
        continue;
      }

      if (type === 'heading' || type === 'hr') {
        if (previousType !== 'blank') pushBlank();
        output.push(line.trimEnd());
        pushBlank();
      } else if (type === 'list') {
        if (!['blank', 'list'].includes(previousType)) pushBlank();
        output.push(line.trimEnd());
      } else if (type === 'quote') {
        if (!['blank', 'quote'].includes(previousType)) pushBlank();
        output.push(line.trimEnd());
      } else if (type === 'table') {
        if (!['blank', 'table'].includes(previousType)) pushBlank();
        output.push(line.trimEnd());
      } else {
        if (['list', 'quote', 'table', 'hr'].includes(previousType)) pushBlank();
        output.push(line.trimEnd());
      }
      previousType = type;
    }

    return output.join('\n').replace(/\n{3,}/g, '\n\n').trim();
  }

  function cleanHeading(value, fallback) {
    return String(value || fallback || 'AI conversation')
      .replace(/^\s*#{1,6}\s*/, '')
      .replace(/[\r\n]+/g, ' ')
      .replace(/\s+/g, ' ')
      .trim()
      .slice(0, 240) || fallback || 'AI conversation';
  }

  function stripRedundantMessageHeading(value, role, modelName = '') {
    const text = String(value || '').replace(/^\uFEFF/, '').replace(/\r\n?/g, '\n');
    const lines = text.split('\n');
    let first = lines.findIndex((line) => line.trim());
    if (first < 0) return '';
    const normalized = lines[first].trim().replace(/^#{1,6}\s*/, '').replace(/[:：]\s*$/, '').trim();
    const lower = normalized.toLowerCase();

    if (role === 'user') {
      const prefixes = ['ваш запрос', 'вы спросили', 'ваш вопрос', 'запрос пользователя', 'your prompt', 'you asked', 'your question', 'user prompt'];
      if (prefixes.includes(lower)) {
        lines.splice(first, 1);
      }
    } else if (role === 'assistant') {
      const model = String(modelName || '').trim().toLowerCase();
      const knownModels = ['gemini', 'chatgpt', 'google ai studio', 'claude', 'deepseek', 'copilot', 'perplexity', 'grok', 'notebooklm', 'poe', 'kimi'];
      const names = [...new Set([model, ...knownModels].filter(Boolean))];
      const exact = new Set(['ответ модели', 'ответ ассистента', 'model response', 'assistant response']);
      for (const name of names) {
        exact.add(`ответ ${name}`);
        exact.add(`${name} response`);
        exact.add(`${name} answer`);
      }
      if (exact.has(lower)) lines.splice(first, 1);
    }

    return lines.join('\n').replace(/^\s*\n+/, '').trim();
  }

  const TABLE_ROW_LABELS = [
    'Отношение к закону', 'Суть деятельности', 'Сильные стороны', 'Слабые стороны',
    'Главная угроза', 'Преимущества', 'Недостатки', 'Масштабируемость',
    'Безопасность', 'Ограничения', 'Доказательства', 'Характеристика',
    'Альтруизм', 'Стратегия', 'Стоимость', 'Скорость', 'Качество', 'Контроль',
    'Результат', 'Источник', 'Подход', 'Метод', 'Модель', 'Параметр', 'Риск', 'Цель',
    'Relationship to law', 'Core activity', 'Strengths', 'Weaknesses', 'Main threat',
    'Advantages', 'Disadvantages', 'Scalability', 'Security', 'Limitations', 'Evidence',
    'Characteristic', 'Strategy', 'Cost', 'Speed', 'Quality', 'Control', 'Outcome',
    'Source', 'Approach', 'Method', 'Model', 'Parameter', 'Risk', 'Goal'
  ].sort((left, right) => right.length - left.length);

  function splitConcatenatedTablePair(value) {
    const text = String(value || '').trim();
    if (text.length < 8) return null;
    const candidates = [];
    for (let index = 1; index < text.length; index += 1) {
      const previous = text[index - 1];
      const next = text[index];
      const previousCanEnd = /[\p{Ll}\p{N})\]}>»”’]/u.test(previous);
      const nextCanStart = /\p{Lu}/u.test(next);
      if (!previousCanEnd || !nextCanStart) continue;
      const left = text.slice(0, index).trim();
      const right = text.slice(index).trim();
      if (left.length < 4 || right.length < 4) continue;
      const balance = Math.abs(left.length - right.length);
      const parenthesisBonus = previous === ')' ? -8 : 0;
      candidates.push({ left, right, score: balance + parenthesisBonus });
    }
    candidates.sort((left, right) => left.score - right.score);
    return candidates[0] ? [candidates[0].left, candidates[0].right] : null;
  }

  function escapeMarkdownTableCell(value) {
    return String(value || '').replace(/\|/g, '\\|').replace(/\s+/g, ' ').trim();
  }

  function repairFlattenedComparisonTables(value) {
    const lines = String(value || '').split('\n');
    const output = [];
    let index = 0;
    let inFence = false;

    while (index < lines.length) {
      const heading = lines[index];
      const headingTrimmed = heading.trim();
      output.push(heading);
      if (/^(?:```|~~~)/.test(headingTrimmed)) {
        inFence = !inFence;
        index += 1;
        continue;
      }
      if (inFence || !/^#{1,6}\s+.*(?:таблиц|table|comparison)/i.test(headingTrimmed)) {
        index += 1;
        continue;
      }

      let headerIndex = index + 1;
      while (headerIndex < lines.length && !lines[headerIndex].trim()) headerIndex += 1;
      const headerLine = lines[headerIndex]?.trim() || '';
      const headerMatch = headerLine.match(/^(Критерий|Criterion|Параметр|Parameter)(.+)$/i);
      const headerPair = headerMatch ? splitConcatenatedTablePair(headerMatch[2]) : null;
      if (!headerMatch || !headerPair) {
        index += 1;
        continue;
      }

      const rows = [];
      let cursor = headerIndex + 1;
      let lastConsumed = headerIndex;
      while (cursor < lines.length) {
        const raw = lines[cursor];
        const trimmed = raw.trim();
        if (!trimmed) {
          cursor += 1;
          continue;
        }
        if (/^#{1,6}\s+/.test(trimmed) || /^(?:```|~~~|---+$)/.test(trimmed)) break;
        const lowered = trimmed.toLocaleLowerCase();
        const label = TABLE_ROW_LABELS.find((candidate) => lowered.startsWith(candidate.toLocaleLowerCase()));
        if (!label) break;
        const pair = splitConcatenatedTablePair(trimmed.slice(label.length));
        if (!pair) break;
        rows.push([trimmed.slice(0, label.length), pair[0], pair[1]]);
        lastConsumed = cursor;
        cursor += 1;
      }

      if (rows.length < 2) {
        index += 1;
        continue;
      }

      output.push('');
      output.push(`| ${escapeMarkdownTableCell(headerMatch[1])} | ${escapeMarkdownTableCell(headerPair[0])} | ${escapeMarkdownTableCell(headerPair[1])} |`);
      output.push('| --- | --- | --- |');
      for (const row of rows) {
        output.push(`| ${escapeMarkdownTableCell(row[0])} | ${escapeMarkdownTableCell(row[1])} | ${escapeMarkdownTableCell(row[2])} |`);
      }
      index = lastConsumed + 1;
      while (index < lines.length && !lines[index].trim()) index += 1;
      if (index < lines.length) output.push('');
    }

    return output.join('\n').replace(/\n{3,}/g, '\n\n').trim();
  }

  function normalizeMarkdownContent(value, _options = {}) {
    // Only line endings are normalized. Content-looking host tokens, headings,
    // whitespace, code, and references belong to the source, not the UI.
    return String(value ?? '').replace(/\r\n?/g, '\n');
  }

  function splitMarkdownTableRow(value) {
    const text = String(value || '').trim().replace(/^\||\|$/g, '');
    const cells = [];
    let current = '';
    let escaped = false;
    let codeTicks = 0;
    for (let index = 0; index < text.length; index += 1) {
      const char = text[index];
      if (escaped) {
        current += char;
        escaped = false;
      } else if (char === '\\' && (codeTicks === 0 || text[index + 1] === '|')) {
        escaped = true;
        current += char;
      } else if (char === '`') {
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
      } else if (char === '|' && codeTicks === 0) {
        cells.push(current.trim());
        current = '';
      } else {
        current += char;
      }
    }
    cells.push(current.trim());
    return cells;
  }

  function parseMarkdownBlocks(value) {
    const lines = normalizePresentationMarkdown(value, { allowWbr: false }).split('\n');
    const blocks = [];
    let index = 0;

    const isTableSeparator = (line) => {
      const cells = splitMarkdownTableRow(line);
      return cells.length > 1 && cells.every((cell) => /^:?-{3,}:?$/.test(cell.replace(/\s+/g, '')));
    };
    const isStructural = (line, nextLine = '') => {
      const trimmed = String(line || '').trim();
      return !trimmed
        || /^(?:```|~~~)/.test(trimmed)
        || /^#{1,6}\s+/.test(trimmed)
        || /^(?:[-*_]\s*){3,}$/.test(trimmed)
        || /^>\s?/.test(trimmed)
        || /^\s*(?:[-+*]|\d+[.)])\s+/.test(line)
        || (trimmed.includes('|') && isTableSeparator(nextLine));
    };

    while (index < lines.length) {
      const line = lines[index];
      const trimmed = line.trim();
      if (!trimmed) {
        index += 1;
        continue;
      }

      const fence = trimmed.match(/^(`{3,}|~{3,})[ \t]*([^\s`]*)/);
      if (fence) {
        const marker = fence[1];
        const closingFence = new RegExp(`^[ \\t]*${marker[0]}{${marker.length},}[ \\t]*$`);
        const content = [];
        index += 1;
        while (index < lines.length && !closingFence.test(lines[index])) {
          content.push(lines[index]);
          index += 1;
        }
        if (index < lines.length) index += 1;
        blocks.push({ type: 'code', language: fence[2] || '', info: trimmed.slice(marker.length).trim(), text: content.join('\n') });
        continue;
      }

      const heading = trimmed.match(/^(#{1,6})\s+(.+)$/);
      if (heading) {
        blocks.push({ type: 'heading', level: heading[1].length, text: heading[2].trim() });
        index += 1;
        continue;
      }

      if (/^(?:[-*_]\s*){3,}$/.test(trimmed)) {
        blocks.push({ type: 'hr' });
        index += 1;
        continue;
      }

      if (trimmed.includes('|') && isTableSeparator(lines[index + 1] || '')) {
        const rows = [splitMarkdownTableRow(line)];
        const alignments=splitMarkdownTableRow(lines[index+1]).map(cell=>cell.trim().startsWith(':')&&cell.trim().endsWith(':')?'center':cell.trim().endsWith(':')?'right':'left');
        index += 2;
        while (index < lines.length && lines[index].trim() && lines[index].includes('|')) {
          rows.push(splitMarkdownTableRow(lines[index]));
          index += 1;
        }
        const columns = Math.max(...rows.map((row) => row.length));
        const fid = fidelity();
        blocks.push({
          type: 'table',
          alignments,
          rows: rows.map((row) => [
            ...row.map((cell) => {
              const fit = fid?.normalizeTableCellForPrintFit ? fid.normalizeTableCellForPrintFit(cell) : cell;
              return normalizeCellBreaks(fit).replace(/\\\|/g, '|');
            }),
            ...Array(Math.max(0, columns - row.length)).fill('')
          ]),
          headerRows: 1
        });
        continue;
      }

      if (/^>\s?/.test(trimmed)) {
        const quote = [];
        while (index < lines.length && /^>\s?/.test(lines[index].trim())) {
          quote.push(lines[index].trim().replace(/^>\s?/, ''));
          index += 1;
        }
        blocks.push({ type: 'quote', text: quote.join('\n').trim() });
        continue;
      }

      const listMatch = line.match(/^(\s*)([-+*]|\d+[.)])\s+(.+)$/);
      if (listMatch) {
        const ordered = /^\d/.test(listMatch[2]);
        const items = [];
        while (index < lines.length) {
          const current = lines[index].match(/^(\s*)([-+*]|\d+[.)])\s+(.+)$/);
          if (!current || /^\d/.test(current[2]) !== ordered) break;
          const item = { text: current[3].trim(), ordinal: ordered ? parseInt(current[2],10) : undefined, level: Math.floor((current[1] || '').replace(/\t/g, '    ').length / 2) };
          index += 1;
          while (index < lines.length && lines[index].trim() && !isStructural(lines[index], lines[index + 1] || '') && /^\s{2,}/.test(lines[index])) {
            item.text += ` ${lines[index].trim()}`;
            index += 1;
          }
          items.push(item);
        }
        blocks.push({ type: 'list', ordered, items });
        continue;
      }

      const paragraph = [line.trim()];
      index += 1;
      while (index < lines.length && !isStructural(lines[index], lines[index + 1] || '')) {
        paragraph.push(lines[index].trim());
        index += 1;
      }
      blocks.push({ type: 'paragraph', text: paragraph.join('\n').trim() });
    }

    return blocks;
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

  function parseInlineMarkdown(value, inherited = {}) {
    const text = String(value || '');
    const spans = [];
    const push = (segment, style = inherited) => {
      if (!segment) return;
      const last = spans[spans.length - 1];
      const next = { text: style.code ? segment : decodeHtmlEntities(segment), bold: Boolean(style.bold), italic: Boolean(style.italic), code: Boolean(style.code), href: style.href || '' };
      if (last && !last.mathAst && last.bold === next.bold && last.italic === next.italic && last.code === next.code && last.href === next.href) last.text += next.text;
      else spans.push(next);
    };

    let index = 0;
    while (index < text.length) {
      const mathOpen = text.startsWith('$$',index) ? '$$' : text.startsWith('\\(',index) ? '\\(' : text.startsWith('\\[',index) ? '\\[' : text[index]==='$' ? '$' : null;
      if (mathOpen) {
        const close=mathOpen==='\\('?'\\)':mathOpen==='\\['?'\\]':mathOpen;
        let end=text.indexOf(close,index+mathOpen.length);
        while(end>=0 && text[end-1]==='\\' && close[0]!=='\\')end=text.indexOf(close,end+close.length);
        if(end>=0){
          const inner=text.slice(index+mathOpen.length,end),fid=fidelity();
          if(fid && (mathOpen!=='$'||fid.isMathContent(inner))){
            const ast=fid.parseMathToAst(inner);
            spans.push({text:fid.mathAstToText(ast),mathAst:ast,rawSource:inner,bold:Boolean(inherited.bold),italic:false,code:false,href:inherited.href||''});
            index=end+close.length;continue;
          }
        }
      }
      const hardBreak = text.slice(index).match(/^<br\s*\/?>/i);
      if (hardBreak) { push('\n'); index += hardBreak[0].length; continue; }
      const wordBreak = text.slice(index).match(/^<wbr\s*\/?>/i);
      if (wordBreak) { index += wordBreak[0].length; continue; }
      if (text[index] === '\\' && index + 1 < text.length && /[!"#$%&'()*+,./:;<=>?@\[\]\\^_`{|}~-]/.test(text[index + 1])) {
        push(text[index + 1]);
        index += 2;
        continue;
      }
      if (text[index] === '`') {
        const delimiter = text.slice(index).match(/^`+/)[0];
        let end = text.indexOf(delimiter, index + delimiter.length);
        while (end >= 0 && (text[end - 1] === '`' || text[end + delimiter.length] === '`')) end = text.indexOf(delimiter, end + delimiter.length);
        if (end >= index + delimiter.length) {
          push(text.slice(index + delimiter.length, end), { ...inherited, code: true });
          index = end + delimiter.length;
          continue;
        }
        push(delimiter); index += delimiter.length; continue;
      }
      if (text.startsWith('**', index) || (text.startsWith('__', index) && !/[\p{L}\p{N}]/u.test(text[index - 1] || ''))) {
        const delimiter = text.slice(index, index + 2);
        const end = text.indexOf(delimiter, index + 2);
        if (end > index + 2) {
          spans.push(...parseInlineMarkdown(text.slice(index + 2, end), { ...inherited, bold: true }));
          index = end + 2;
          continue;
        }
      }
      if ((text[index] === '*' || (text[index] === '_' && !/[\p{L}\p{N}]/u.test(text[index - 1] || ''))) && text[index + 1] !== text[index]) {
        const delimiter = text[index];
        const end = text.indexOf(delimiter, index + 1);
        if (end > index + 1) {
          spans.push(...parseInlineMarkdown(text.slice(index + 1, end), { ...inherited, italic: true }));
          index = end + 1;
          continue;
        }
      }
      if (text[index] === '[') {
        const closeLabel = text.indexOf('](', index + 1);
        if (closeLabel > index + 1) {
          const closeUrl = linkDestinationEnd(text, closeLabel + 2);
          if (closeUrl > closeLabel + 2) {
            const label = text.slice(index + 1, closeLabel);
            const href = cleanTrackingUrl(text.slice(closeLabel + 2, closeUrl).replace(/^<|>$/g, ''));
            spans.push(...parseInlineMarkdown(label, { ...inherited, href }));
            index = closeUrl + 1;
            continue;
          }
        }
      }
      if (text[index] === '<' && /^<https?:\/\//i.test(text.slice(index))) {
        const end = text.indexOf('>', index + 1);
        if (end > index + 1) {
          const href = cleanTrackingUrl(text.slice(index + 1, end));
          push(href, { ...inherited, href });
          index = end + 1;
          continue;
        }
      }


      let next = index + 1;
      while (next < text.length && !['\\', '`', '*', '_', '[', '<', '$'].includes(text[next])) next += 1;
      push(text.slice(index, next));
      index = next;
    }
    return spans;
  }

  function inlinePlainText(value) {
    return parseInlineMarkdown(value).map((span) => span.text).join('');
  }

  function renderThinkingBlock(content, language) {
    const label = normalizeLanguage(language) === 'ru' ? 'Размышление модели' : 'Model reasoning';
    const quoted = String(content || '').split('\n').map((line) => line ? `> ${line}` : '>').join('\n');
    return `> **${label}**\n>\n${quoted}`;
  }

  function referenceMarkdown(name, url, image = false) {
    const label = String(name || url || '').replace(/([\\`*_[\]])/g, '\\$1');
    const href = String(url || '');
    if ((/^https?:\/\//i.test(href) || (image && /^data:image\/(?:png|jpeg|webp);base64,[a-z0-9+/=]+$/i.test(href))) && !/[\r\n<>]/.test(href)) return `${image ? '!' : ''}[${label}](<${href}>)`;
    if (!href || href === name) return label;
    const fence = '`'.repeat(Math.max(3, ...Array.from(href.matchAll(/`+/g), match => match[0].length + 1)));
    return `${label}\n\n${fence}text\n${href}\n${fence}`;
  }

  function getMarkdownMessageBlocks(message, conversation, includeThinking, language) {
    const blocks = [];
    if (Array.isArray(message?.segments) && message.segments.length) {
      for (const segment of message.segments) {
        if (!segment) continue;
        const type = String(segment.type || 'text').toLowerCase();
        const content = normalizeMarkdownContent(segment.content);
        const name = String(segment.name || '');
        const url = String(segment.url || '');
        if (type === 'thinking') {
          if (includeThinking && content) blocks.push(renderThinkingBlock(content, language));
        } else if (['text', 'markdown'].includes(type)) {
          if (content) blocks.push(content);
        } else if (['formula', 'math', 'latex'].includes(type)) {
          if (content) {
            blocks.push(`$$${content}$$`);
          }
        } else {
          // Keep typed citations, attachment names, unknown provider structures,
          // and their detail. No reference is claimed to contain captured bytes.
          const label = name || (['image', 'image_url'].includes(type) ? (language === 'ru' ? 'Изображение' : 'Image') : '');
          if (label || url) blocks.push(referenceMarkdown(label, url || (/^(?:https?:\/\/|data:image\/|blob:)/i.test(content) ? content : ''), ['image', 'image_url'].includes(type)));
          if (content && content !== url && content !== label) blocks.push(content);
        }
      }
    } else if (message?.content != null && String(message.content) !== '') {
      blocks.push(normalizeMarkdownContent(message.content));
    }
    return blocks.length ? blocks : [normalizeLanguage(language) === 'ru' ? '*(Нет содержимого)*' : '*(No content)*'];
  }

  function groupConversationTurns(messages) {
    const list = Array.isArray(messages) ? messages : [];
    if (!list.some((message) => message?.role === 'user')) return list.map((message) => [message]);
    const groups = [];
    let current = null;
    for (const message of list) {
      if (message?.role === 'user') {
        current = [message];
        groups.push(current);
      } else if (current) {
        current.push(message);
      } else {
        groups.push([message]);
      }
    }
    return groups.filter((group) => group.length);
  }

  function messageCountLabel(count, language) {
    if (normalizeLanguage(language) !== 'ru') return `${count} ${count === 1 ? 'message' : 'messages'}`;
    const mod10 = count % 10;
    const mod100 = count % 100;
    const word = mod10 === 1 && mod100 !== 11 ? 'сообщение'
      : mod10 >= 2 && mod10 <= 4 && (mod100 < 12 || mod100 > 14) ? 'сообщения'
        : 'сообщений';
    return `${count} ${word}`;
  }

  function roleLabel(message, conversation, language) {
    if (message?.role === 'user') return normalizeLanguage(language) === 'ru' ? 'Вы' : 'You';
    if (message?.role === 'assistant') {
      const name = platformDisplayName(conversation, message);
      return name.replace(/\s*\([^)]*\)$/, '').trim() || name;
    }
    return normalizeLanguage(language) === 'ru' ? 'Сообщение' : 'Message';
  }

  // Presentation hierarchy only: title H1, numbered messages H2, source H3+.
  // Raw message content and its source heading levels remain untouched in JSON.
  function messagePresentationLabel(message, conversation, language, index = 0) {
    const label = roleLabel(message, conversation, language);
    if (conversation?.messages?.length === 1 && conversation?.presentationScope?.mode === 'latest_answer') return label;
    return `${Math.max(0, Number(index) || 0) + 1}. ${label}`;
  }

  function rebaseMessageHeadings(value) {
    const lines = String(value ?? '').split('\n');
    const output = [];
    let fence = null;
    for (let index = 0; index < lines.length; index += 1) {
      const line = lines[index];
      if (fence) {
        output.push(line);
        const close = line.match(/^ {0,3}(`+|~+)[ \t]*$/);
        if (close && close[1][0] === fence[0] && close[1].length >= fence.length) fence = null;
        continue;
      }
      const open = line.match(/^ {0,3}(`{3,}|~{3,})(.*)$/);
      if (open && !(open[1][0] === '`' && open[2].includes('`'))) {
        fence = open[1];
        output.push(line);
        continue;
      }
      const heading = line.match(/^( {0,3})(#{1,6})([ \t]+.*|)$/);
      if (heading) {
        output.push(`${heading[1]}${'#'.repeat(Math.min(6, heading[2].length + 2))}${heading[3]}`);
        continue;
      }
      const underline = lines[index + 1]?.match(/^ {0,3}(=+|-+)[ \t]*$/);
      if (underline && line.trim() && !/^(?: {4}|\t| {0,3}[>#*+\-])/.test(line) && (index === 0 || !lines[index - 1].trim())) {
        output.push(`${underline[1][0] === '=' ? '###' : '####'} ${line.trimStart()}`);
        index += 1;
        continue;
      }
      output.push(line);
    }
    // An unfinished source fence must not swallow the next generated message header.
    if (fence) output.push(fence);
    return output.join('\n');
  }

  function exportFilterMetadataLine(conversation, language) {
    const filter = conversation?.exportFilter;
    if (!filter?.label) return '';
    const label = normalizeLanguage(language) === 'ru' ? 'Период' : 'Date range';
    const countLabel = normalizeLanguage(language) === 'ru'
      ? `${Number(filter.exportedMessages || 0)} из ${Number(filter.sourceMessages || 0)} сообщений`
      : `${Number(filter.exportedMessages || 0)} of ${Number(filter.sourceMessages || 0)} messages`;
    return `> **${label}:** ${filter.label} · ${countLabel}`;
  }

  function messageBranchHeading(message, previousMessage, conversation, language = 'en') {
    const branchIndex = Number(message?.branchIndex);
    if (!Number.isInteger(branchIndex) || branchIndex < 0) return '';
    if (previousMessage && Number(previousMessage.branchIndex) === branchIndex) return '';
    const ru = normalizeLanguage(language) === 'ru';
    if (branchIndex === 0) return conversation?.branchGroups?.length > 1 ? (ru ? 'Активная ветка' : 'Active branch') : '';
    const originIndex = (conversation?.messages || []).findIndex(item => item?.id === message?.branchOriginMessageId);
    const origin = originIndex >= 0 ? (ru ? ` · от сообщения ${originIndex + 1}` : ` · from message ${originIndex + 1}`) : '';
    return `${ru ? 'Альтернативная ветка' : 'Alternative branch'} ${branchIndex}${origin}`;
  }

  function preparationNotice(conversation, language = 'en') {
    const ru = normalizeLanguage(language) === 'ru';
    const preparation = conversation?.exportPreparation;
    const notes = [];
    const countScope=preparation?.provenanceScope;
    if(countScope?.kind==='prepared_snapshot')notes.push(ru
      ? `Показатели обработки относятся к подготовленному снимку: ${countScope.preparedMessageCount} сообщений; выбрано для экспорта: ${countScope.selectedMessageCount} сообщений.`
      : `Transformation counts describe the prepared snapshot: ${countScope.preparedMessageCount} messages; selected output: ${countScope.selectedMessageCount} messages.`);
    const hidden = Number(preparation?.attachments?.hidden || 0);
    if (hidden > 0) notes.push(`${ru ? 'Скрыто ссылок на недоступные вложения' : 'Hidden attachment references'}: ${hidden}.`);
    if (preparation?.redactions?.enabled) notes.push(ru
      ? 'Применено локальное скрытие выбранных данных. Автоматическая обработка не гарантирует полной анонимности.'
      : 'Selected data was redacted locally. Automatic processing does not guarantee full anonymity.');
    if (conversation?.incrementalExport?.state === 'changes') notes.push(ru
      ? 'Включены только новые и изменённые сообщения после предыдущего успешного экспорта.'
      : 'Only new and changed messages since the previous successful export are included.');
    return notes.join(' ');
  }

  function computeDocumentStructureStats(messages, language, includeThinking = true) {
    let tables = 0;
    let headings = 0;
    for (const msg of messages || []) {
      const raw = getMessageBlocks(msg, includeThinking, language).join('\n\n');
      const lines = raw.split('\n');
      let inFence = false;
      for (let i = 0; i < lines.length; i++) {
        const trimmed = lines[i].trim();
        if (/^(?:```|~~~)/.test(trimmed)) { inFence = !inFence; continue; }
        if (inFence) continue;
        if (/^#{1,6}\s+/.test(trimmed)) headings += 1;
        if (trimmed.includes('|') && lines[i + 1] && /^\s*\|?\s*:?-{3,}:?/.test(lines[i + 1].trim())) tables += 1;
        else if (/^<table\b/i.test(trimmed)) tables += 1;
      }
    }
    const ru = normalizeLanguage(language) === 'ru';
    const enCount = (n, singular, plural) => `${n} ${n === 1 ? singular : plural}`;
    if (tables > 0 && headings > 0) return ru ? `${tables} табл. · ${headings} разд.` : `${enCount(tables, 'table', 'tables')} · ${enCount(headings, 'section', 'sections')}`;
    if (tables > 0) return ru ? `${tables} табл.` : enCount(tables, 'table', 'tables');
    if (headings > 0) return ru ? `${headings} разд.` : enCount(headings, 'section', 'sections');
    return ru ? 'Стандартная структура' : 'Standard structure';
  }

  function extractDocumentHeadings(messages, includeThinking, language) {
    const headings = [];
    for (const msg of messages || []) {
      const raw = getMessageBlocks(msg, includeThinking, language).join('\n\n');
      const lines = raw.split('\n');
      let inFence = false;
      for (const line of lines) {
        const trimmed = line.trim();
        if (/^(?:```|~~~)/.test(trimmed)) { inFence = !inFence; continue; }
        if (inFence) continue;
        const match = trimmed.match(/^(#{2,4})\s+(.+)$/);
        if (match) {
          const level = match[1].length;
          const text = match[2].trim().replace(/\s*#+\s*$/, '');
          headings.push({ level, text });
        }
      }
    }
    return headings;
  }

  function stripMarkdownForPreview(value) {
    let text = String(value || '');
    if (!text) return '';
    // Keep inner code text readable while dropping fence markers
    text = text.replace(/```[^\r\n]*\r?\n?([\s\S]*?)```/g, (_, inner) => ` ${String(inner || '').replace(/\s+/g, ' ').trim()} `);
    // Images -> alt label, links -> link text
    text = text.replace(/!\[([^\]]*)\]\([^)]*\)/g, '$1');
    text = text.replace(/\[([^\]]+)\]\((?:<[^>]+>|[^)]+)\)/g, '$1');
    // Remove heading markers and blockquote prefixes line-by-line
    text = text.split('\n').map((line) => line.replace(/^\s{0,3}(?:>\s?)+/, '').replace(/^\s{0,3}#{1,6}\s+/, '')).join('\n');
    // Strip inline emphasis, strikethrough, inline code ticks
    text = text.replace(/`([^`\n]+)`/g, '$1');
    text = text.replace(/\*\*([^*\n]+)\*\*/g, '$1').replace(/__([^_\n]+)__/g, '$1');
    text = text.replace(/(?<!\w)\*([^*\n]+)\*(?!\w)/g, '$1').replace(/(?<!\w)_([^_\n]+)_(?!\w)/g, '$1');
    text = text.replace(/~~([^~\n]+)~~/g, '$1');
    // Clean dangling bold/quote markers left over after truncation
    text = text.replace(/^\s*(?:\*{1,2}|_{1,2})+\s*/, '').replace(/\s*(?:\*{1,2}|_{1,2})+\s*$/, '');
    return text.replace(/\s+/g, ' ').trim();
  }

  function extractLeadingAttachments(text) {
    let rest = String(text || '');
    let count = 0;
    const labels = [];
    const headerRe = /^(?:\s*>\s*)?(?:📎\s*)?\*\*Attached Context Files \((\d+)\):\*\*\s*([^\n]*)(?:\r?\n){0,2}/i;
    const headerMatch = rest.match(headerRe);
    if (headerMatch) {
      const parsedCount = Number.parseInt(headerMatch[1], 10);
      count += Number.isFinite(parsedCount) && parsedCount > 0 ? parsedCount : 1;
      const listPart = String(headerMatch[2] || '').trim();
      if (listPart) labels.push(listPart);
      rest = rest.slice(headerMatch[0].length);
    }
    rest = rest.replace(/^(?:📎\s*\[Attached:\s*([^\]]+)\]\s*(?:\r?\n)*)+/gim, (full) => {
      const items = [...full.matchAll(/\[Attached:\s*([^\]]+)\]/gi)];
      count += items.length;
      for (const m of items) if (m[1]) labels.push(m[1].trim());
      return '';
    });
    return { rest: rest.trim(), count, label: labels.join(', ') };
  }

  function extractThinkingFromRawContent(raw) {
    const text = String(raw || '');
    if (!text) return { thinkingRaw: '', answerRaw: '' };
    const lines = text.split('\n');
    const thinkingParts = [];
    const answerLines = [];
    let i = 0;
    const isThinkingQuoteHeader = (line) => /^\s*>\s*\*\*(?:Thoughts|Thinking|Model reasoning|Размышление модели|Размышления|Reasoning)\*\*\s*$/i.test(line);
    while (i < lines.length) {
      if (isThinkingQuoteHeader(lines[i])) {
        const block = [];
        i += 1;
        while (i < lines.length && /^\s*>/.test(lines[i])) {
          const stripped = lines[i].replace(/^\s*>\s?/, '');
          if (stripped.trim()) block.push(stripped);
          i += 1;
        }
        if (block.length) thinkingParts.push(block.join('\n'));
        else thinkingParts.push('Thinking');
        continue;
      }
      if (i === 0 && /^\s*Thinking\s*$/i.test(lines[i]) && lines[i + 1] !== undefined && lines[i + 1].trim() === '') {
        // Legacy segmentsToMarkdown format: "Thinking\n\n<reasoning>..."
        // Only treat the first paragraph block (or until a clear non-thought heading/break) if no structured segments exist.
        const restLines = lines.slice(2);
        let splitAt = restLines.findIndex((l, idx) => idx > 0 && /^---\s*$/.test(l.trim()));
        if (splitAt < 0) {
          // Heuristic: split at first blank line followed by a non-bold/non-reasoning paragraph if multiple paragraphs exist
          const paragraphs = restLines.join('\n').split(/\n{2,}/).map((p) => p.trim()).filter(Boolean);
          if (paragraphs.length > 1 && /^\*\*/.test(paragraphs[0])) {
            let thinkEnd = 1;
            while (thinkEnd < paragraphs.length - 1 && /^\*\*/.test(paragraphs[thinkEnd])) thinkEnd += 1;
            thinkingParts.push(paragraphs.slice(0, thinkEnd).join('\n\n'));
            answerLines.push(paragraphs.slice(thinkEnd).join('\n\n'));
          } else {
            thinkingParts.push(restLines.join('\n').trim());
          }
          break;
        } else {
          thinkingParts.push(restLines.slice(0, splitAt).join('\n').trim());
          answerLines.push(...restLines.slice(splitAt + 1));
          break;
        }
      }
      answerLines.push(lines[i]);
      i += 1;
    }
    return {
      thinkingRaw: thinkingParts.join('\n\n').trim(),
      answerRaw: answerLines.join('\n').trim()
    };
  }

  function extractMessagePreviewParts(message) {
    const attachmentTypes = new Set(['attachment', 'file', 'generated_file', 'artifact', 'image', 'image_url']);
    const hiddenTypes = new Set(['hidden', 'placeholder', 'tool_call', 'tool_request']);
    let thinkingRaw = '';
    let answerRaw = '';
    let attachmentCount = 0;
    const attachmentLabels = [];

    if (Array.isArray(message?.segments) && message.segments.length) {
      const thinkingSegs = [];
      const answerSegs = [];
      for (const seg of message.segments) {
        if (!seg || typeof seg !== 'object') continue;
        const type = String(seg.type || 'text').toLowerCase();
        if (hiddenTypes.has(type)) continue;
        if (type === 'thinking') {
          const t = String(seg.content || '').trim();
          if (t) thinkingSegs.push(t);
        } else if (attachmentTypes.has(type)) {
          attachmentCount += 1;
          const lbl = String(seg.name || seg.alt || seg.caption || '').trim();
          if (lbl) attachmentLabels.push(lbl);
        } else {
          const c = String(seg.content || '').trim();
          if (c) answerSegs.push(c);
        }
      }
      thinkingRaw = thinkingSegs.join('\n\n').trim();
      answerRaw = answerSegs.join('\n\n').trim();
    } else {
      const parsed = extractThinkingFromRawContent(message?.content || '');
      thinkingRaw = parsed.thinkingRaw;
      answerRaw = parsed.answerRaw;
    }

    const att = extractLeadingAttachments(answerRaw);
    answerRaw = att.rest;
    if (att.count > 0) {
      attachmentCount += att.count;
      if (att.label) attachmentLabels.push(att.label);
    }

    // If raw content still carries embedded attachment markers (e.g. appended in user msg)
    if (/\bAttached:\s*/i.test(answerRaw) && answerRaw.includes('📎')) {
      const inlineAtts = [...answerRaw.matchAll(/📎\s*\[Attached:\s*([^\]]+)\]/gi)];
      if (inlineAtts.length) {
        attachmentCount += inlineAtts.length;
        for (const m of inlineAtts) if (m[1]) attachmentLabels.push(m[1].trim());
        answerRaw = answerRaw.replace(/📎\s*\[Attached:\s*[^\]]+\]/gi, '').trim();
      }
    }

    const answerText = stripMarkdownForPreview(answerRaw);
    const thinkingText = stripMarkdownForPreview(thinkingRaw);
    const thinkingChars = thinkingRaw.length;
    const hasThinking = thinkingChars > 0 || message?.thinking === true;
    return {
      answerText,
      thinkingText,
      thinkingChars,
      hasThinking,
      isThinkingOnly: hasThinking && !answerText.trim(),
      attachmentCount,
      attachmentLabel: attachmentLabels.join(', ')
    };
  }

  function buildMarkdown(conversation, options = {}) {
    const isPro = options.isPro === true || options.format === 'pro_markdown';
    const showBranding = brandingApi.resolveDocumentBranding({ ...options, isPro });
    const includeMetadata = options.includeMetadata !== false;
    const includeThinking = options.includeThinking !== false;
    const language = normalizeLanguage(options.language || 'en');
    const messages = Array.isArray(conversation?.messages) ? conversation.messages : [];
    if (!messages.length) return '';

    const title = cleanHeading(conversation?.title, language === 'ru' ? 'AI-диалог' : 'AI conversation');
    const site = platformDisplayName(conversation, messages.find((message) => message?.role === 'assistant'));
    const output = [];

    if (options.includeYamlFrontmatter === true) {
      const models = collectModelIds(conversation);
      const modelStr = models.length ? models.join(', ') : site;
      const cleanUrl = conversation?.url ? cleanTrackingUrl(String(conversation.url).trim()) : '';
      const _rawExportDate = new Date(normalizeTimestampValue(conversation?.exportedAt));
      const exportIso = Number.isNaN(_rawExportDate.getTime()) ? new Date().toISOString() : _rawExportDate.toISOString();
      const yamlLines = [
        '---',
        `title: ${JSON.stringify(title)}`,
        ...(cleanUrl ? [`source_url: ${JSON.stringify(cleanUrl)}`] : []),
        `platform: ${JSON.stringify(site)}`,
        `model: ${JSON.stringify(modelStr)}`,
        `exported_at: "${exportIso}"`,
        `message_count: ${messages.length}`,
        'tags:',
        '  - ai-export',
        ...(showBranding ? ['  - DocPdf'] : []),
        '---'
      ];
      output.push(yamlLines.join('\n'));
    }

    output.push(`# ${title}`);
    const notice = preparationNotice(conversation, language);
    if (notice) output.push(`> ${notice}`);

    const convertMath = typeof options.convertMath === 'boolean' ? options.convertMath : !isPro;
    if (isPro) {
      if (includeMetadata) {
        const cleanUrl = conversation?.url ? cleanTrackingUrl(String(conversation.url).trim()) : '';
        const sourceCell = cleanUrl ? `[${site}](<${cleanUrl}>)` : site;
        const models = collectModelIds(conversation);
        const modelCell = '`' + (models.length ? models.join(', ') : site) + '`';
        const msgCell = '`' + messages.length + '`';
        const structCell = '`' + computeDocumentStructureStats(messages, language, includeThinking) + '`';
        const dateRaw = normalizeTimestampValue(conversation?.exportedAt || Date.now());
        const dateObj = new Date(dateRaw);
        const dateSafe = Number.isNaN(dateObj.getTime()) ? new Date() : dateObj;
        const dateCell = '`' + formatLocalDate(dateSafe).slice(0, 16) + '`';

        const passportTable = language === 'ru'
          ? [
              '| Источник / Платформа | Модель | Сообщений | Структура документа | Дата компиляции |',
              '| :--- | :--- | :--- | :--- | :--- |',
              `| ${sourceCell} | ${modelCell} | ${msgCell} | ${structCell} | ${dateCell} |`
            ].join('\n')
          : [
              '| Source / Platform | Model | Messages | Document Structure | Compilation Date |',
              '| :--- | :--- | :--- | :--- | :--- |',
              `| ${sourceCell} | ${modelCell} | ${msgCell} | ${structCell} | ${dateCell} |`
            ].join('\n');
        output.push(passportTable);
      }

      if (showBranding) {
        output.push(`> **Exported with:** [DocPdf AI Exporter](${brandingApi.PRODUCT_URL})`);
      }

      const headings = extractDocumentHeadings(messages, includeThinking, language);
      if (headings.length >= 3) {
        const minLevel = Math.min(...headings.map(h => h.level));
        const tocItems = headings.map(h => {
          const indent = '  '.repeat(Math.max(0, h.level - minLevel));
          const slug = h.text.toLowerCase()
            .replace(/<[^>]+>/g, '')
            .replace(/[^\p{L}\p{N}\s-]/gu, '')
            .trim()
            .replace(/\s+/g, '-');
          return `${indent}- [${h.text}](#${slug})`;
        });
        output.push(`## ${language === 'ru' ? 'Содержание' : 'Contents'}\n\n${tocItems.join('\n')}`);
      }

      output.push('---');

      const normalizeMd = (block) => normalizePresentationMarkdown(block, { allowWbr: options.allowWbr !== false, convertMath });
      const isSingleAssistant = messages.length === 1 && (messages[0]?.role === 'assistant' || messages[0]?.role === 'model');

      if (isSingleAssistant) {
        const msg = messages[0];
        output.push(...getMarkdownMessageBlocks(msg, conversation, includeThinking, language).map(normalizeMd));
      } else {
        const groups = groupConversationTurns(messages);
        let previousMessage = null;
        let processed = 0;
        groups.forEach((group) => {
          for (const message of group) {
            if (previousMessage) output.push('---');
            const branchHeading = messageBranchHeading(message, previousMessage, conversation, language);
            if (branchHeading) output.push(`## ${branchHeading}`);
            previousMessage = message;

            if (message.role === 'user') {
              const userLabel = language === 'ru' ? 'Запрос (You)' : 'Request (You)';
              const userContent = getMarkdownMessageBlocks(message, conversation, includeThinking, language).map(normalizeMd).join('\n\n');
              const quoted = userContent.split('\n').map(l => l ? `> ${l}` : '>').join('\n');
              output.push(`> **${processed + 1}. ${userLabel}:**\n${quoted}`);
            } else {
              output.push(`## ${messagePresentationLabel(message, conversation, language, processed)}`);
              if (options.includeMessageTimestamps !== false) {
                const timestamp = formatMessageTime(getMessageTimestamp(message));
                if (timestamp) output.push(`*${timestamp}*`);
              }
              output.push(...getMarkdownMessageBlocks(message, conversation, includeThinking, language).map(normalizeMd).map(rebaseMessageHeadings));
            }
            processed += 1;
          }
        });
      }

      if (showBranding) {
        output.push(`---\n*Compiled locally with [DocPdf AI Exporter · DocPdflabs.com](${brandingApi.PRODUCT_URL})*`);
      }
    } else {
      const normalizeMd = (block) => normalizePresentationMarkdown(block, { allowWbr: options.allowWbr !== false, convertMath });
      if (includeMetadata) {
        const labels = language === 'ru'
          ? { platform: 'Платформа', exported: 'Экспортировано', messages: 'Сообщений', exportedWith: 'Экспортировано с помощью' }
          : { platform: 'Platform', exported: 'Exported', messages: 'Messages', exportedWith: 'Exported with' };
        const cleanUrl = conversation?.url ? cleanTrackingUrl(String(conversation.url).trim()) : '';
        const sourcePart = cleanUrl ? ` · **${language === 'ru' ? 'Источник' : 'Source'}:** [${language === 'ru' ? 'Открыть диалог' : 'Open conversation'}](<${cleanUrl}>)` : '';
        const filterPart = exportFilterMetadataLine(conversation, language);
        const filterStr = filterPart ? ` · ${filterPart.replace(/^>\s*/, '')}` : '';
        const exportedWithPart = showBranding ? ` · **${labels.exportedWith}:** [DocPdf AI Exporter](${brandingApi.PRODUCT_URL})` : '';
        const metaLine = `> **${labels.platform}:** ${site}${sourcePart} · **${labels.exported}:** ${formatExportDate(conversation?.exportedAt, language)} · **${labels.messages}:** ${messages.length}${filterStr}${exportedWithPart}`;
        output.push(metaLine);
      } else if (showBranding) {
        output.push(`> **Exported with:** [DocPdf AI Exporter](${brandingApi.PRODUCT_URL})`);
      }

      output.push('---');

      const groups = groupConversationTurns(messages);
      let previousMessage = null;
      let processed = 0;
      groups.forEach((group) => {
        for (const message of group) {
          if (previousMessage) output.push('---');
          const branchHeading = messageBranchHeading(message, previousMessage, conversation, language);
          if (branchHeading) output.push(`## ${branchHeading}`);
          previousMessage = message;
          output.push(`## ${messagePresentationLabel(message, conversation, language, processed)}`);
          if (options.includeMessageTimestamps !== false) {
            const timestamp = formatMessageTime(getMessageTimestamp(message));
            if (timestamp) output.push(`*${timestamp}*`);
          }
          output.push(...getMarkdownMessageBlocks(message, conversation, includeThinking, language).map(normalizeMd).map(rebaseMessageHeadings));
          processed += 1;
        }
      });

      if (showBranding) {
        output.push(`---\n*Compiled locally with [DocPdf AI Exporter · DocPdflabs.com](${brandingApi.PRODUCT_URL})*`);
      }
    }

    return `${output.join('\n\n')}\n`;
  }


  async function cooperativeYield() {
    if (typeof globalThis.scheduler?.yield === 'function') {
      await globalThis.scheduler.yield();
      return;
    }
    await new Promise((resolve) => setTimeout(resolve, 0));
  }

  async function buildMarkdownAsync(conversation, options = {}) {
    const isPro = options.isPro === true || options.format === 'pro_markdown';
    const showBranding = brandingApi.resolveDocumentBranding({ ...options, isPro });
    const includeMetadata = options.includeMetadata !== false;
    const includeThinking = options.includeThinking !== false;
    const language = normalizeLanguage(options.language || 'en');
    const messages = Array.isArray(conversation?.messages) ? conversation.messages : [];
    if (!messages.length) return '';

    const title = cleanHeading(conversation?.title, language === 'ru' ? 'AI-диалог' : 'AI conversation');
    const site = platformDisplayName(conversation, messages.find((message) => message?.role === 'assistant'));
    const output = [];

    if (options.includeYamlFrontmatter === true) {
      const models = collectModelIds(conversation);
      const modelStr = models.length ? models.join(', ') : site;
      const cleanUrl = conversation?.url ? cleanTrackingUrl(String(conversation.url).trim()) : '';
      const _rawExportDate = new Date(normalizeTimestampValue(conversation?.exportedAt));
      const exportIso = Number.isNaN(_rawExportDate.getTime()) ? new Date().toISOString() : _rawExportDate.toISOString();
      const yamlLines = [
        '---',
        `title: ${JSON.stringify(title)}`,
        ...(cleanUrl ? [`source_url: ${JSON.stringify(cleanUrl)}`] : []),
        `platform: ${JSON.stringify(site)}`,
        `model: ${JSON.stringify(modelStr)}`,
        `exported_at: "${exportIso}"`,
        `message_count: ${messages.length}`,
        'tags:',
        '  - ai-export',
        ...(showBranding ? ['  - DocPdf'] : []),
        '---'
      ];
      output.push(yamlLines.join('\n'));
    }

    output.push(`# ${title}`);
    const notice = preparationNotice(conversation, language);
    if (notice) output.push(`> ${notice}`);

    const convertMath = typeof options.convertMath === 'boolean' ? options.convertMath : !isPro;
    if (isPro) {
      if (includeMetadata) {
        const cleanUrl = conversation?.url ? cleanTrackingUrl(String(conversation.url).trim()) : '';
        const sourceCell = cleanUrl ? `[${site}](<${cleanUrl}>)` : site;
        const models = collectModelIds(conversation);
        const modelCell = '`' + (models.length ? models.join(', ') : site) + '`';
        const msgCell = '`' + messages.length + '`';
        const structCell = '`' + computeDocumentStructureStats(messages, language, includeThinking) + '`';
        const dateRaw = normalizeTimestampValue(conversation?.exportedAt || Date.now());
        const dateObj = new Date(dateRaw);
        const dateSafe = Number.isNaN(dateObj.getTime()) ? new Date() : dateObj;
        const dateCell = '`' + formatLocalDate(dateSafe).slice(0, 16) + '`';

        const passportTable = language === 'ru'
          ? [
              '| Источник / Платформа | Модель | Сообщений | Структура документа | Дата компиляции |',
              '| :--- | :--- | :--- | :--- | :--- |',
              `| ${sourceCell} | ${modelCell} | ${msgCell} | ${structCell} | ${dateCell} |`
            ].join('\n')
          : [
              '| Source / Platform | Model | Messages | Document Structure | Compilation Date |',
              '| :--- | :--- | :--- | :--- | :--- |',
              `| ${sourceCell} | ${modelCell} | ${msgCell} | ${structCell} | ${dateCell} |`
            ].join('\n');
        output.push(passportTable);
      }

      if (showBranding) {
        output.push(`> **Exported with:** [DocPdf AI Exporter](${brandingApi.PRODUCT_URL})`);
      }

      const headings = extractDocumentHeadings(messages, includeThinking, language);
      if (headings.length >= 3) {
        const minLevel = Math.min(...headings.map(h => h.level));
        const tocItems = headings.map(h => {
          const indent = '  '.repeat(Math.max(0, h.level - minLevel));
          const slug = h.text.toLowerCase()
            .replace(/<[^>]+>/g, '')
            .replace(/[^\p{L}\p{N}\s-]/gu, '')
            .trim()
            .replace(/\s+/g, '-');
          return `${indent}- [${h.text}](#${slug})`;
        });
        output.push(`## ${language === 'ru' ? 'Содержание' : 'Contents'}\n\n${tocItems.join('\n')}`);
      }

      output.push('---');

      const normalizeMd = (block) => normalizePresentationMarkdown(block, { allowWbr: options.allowWbr !== false, convertMath });
      const isSingleAssistant = messages.length === 1 && (messages[0]?.role === 'assistant' || messages[0]?.role === 'model');

      if (isSingleAssistant) {
        const msg = messages[0];
        output.push(...getMarkdownMessageBlocks(msg, conversation, includeThinking, language).map(normalizeMd));
      } else {
        const groups = groupConversationTurns(messages);
        let previousMessage = null;
        let processed = 0;
        for (let groupIndex = 0; groupIndex < groups.length; groupIndex += 1) {
          for (const message of groups[groupIndex]) {
            if (previousMessage) output.push('---');
            const branchHeading = messageBranchHeading(message, previousMessage, conversation, language);
            if (branchHeading) output.push(`## ${branchHeading}`);
            previousMessage = message;

            if (message.role === 'user') {
              const userLabel = language === 'ru' ? 'Запрос (You)' : 'Request (You)';
              const userContent = getMarkdownMessageBlocks(message, conversation, includeThinking, language).map(normalizeMd).join('\n\n');
              const quoted = userContent.split('\n').map(l => l ? `> ${l}` : '>').join('\n');
              output.push(`> **${processed + 1}. ${userLabel}:**\n${quoted}`);
            } else {
              output.push(`## ${messagePresentationLabel(message, conversation, language, processed)}`);
              if (options.includeMessageTimestamps !== false) {
                const timestamp = formatMessageTime(getMessageTimestamp(message));
                if (timestamp) output.push(`*${timestamp}*`);
              }
              output.push(...getMarkdownMessageBlocks(message, conversation, includeThinking, language).map(normalizeMd).map(rebaseMessageHeadings));
            }
            processed += 1;
            if (processed % 8 === 0 || processed === messages.length) {
              options.onProgress?.({ processed, total: messages.length, progress: messages.length ? processed / messages.length : 1 });
              await cooperativeYield();
            }
          }
        }
      }

      if (showBranding) {
        output.push(`---\n*Compiled locally with [DocPdf AI Exporter · DocPdflabs.com](${brandingApi.PRODUCT_URL})*`);
      }
    } else {
      const normalizeMd = (block) => normalizePresentationMarkdown(block, { allowWbr: options.allowWbr !== false, convertMath });
      if (includeMetadata) {
        const labels = language === 'ru'
          ? { platform: 'Платформа', exported: 'Экспортировано', messages: 'Сообщений', exportedWith: 'Экспортировано с помощью' }
          : { platform: 'Platform', exported: 'Exported', messages: 'Messages', exportedWith: 'Exported with' };
        const cleanUrl = conversation?.url ? cleanTrackingUrl(String(conversation.url).trim()) : '';
        const sourcePart = cleanUrl ? ` · **${language === 'ru' ? 'Источник' : 'Source'}:** [${language === 'ru' ? 'Открыть диалог' : 'Open conversation'}](<${cleanUrl}>)` : '';
        const filterPart = exportFilterMetadataLine(conversation, language);
        const filterStr = filterPart ? ` · ${filterPart.replace(/^>\s*/, '')}` : '';
        const exportedWithPart = showBranding ? ` · **${labels.exportedWith}:** [DocPdf AI Exporter](${brandingApi.PRODUCT_URL})` : '';
        const metaLine = `> **${labels.platform}:** ${site}${sourcePart} · **${labels.exported}:** ${formatExportDate(conversation?.exportedAt, language)} · **${labels.messages}:** ${messages.length}${filterStr}${exportedWithPart}`;
        output.push(metaLine);
      } else if (showBranding) {
        output.push(`> **Exported with:** [DocPdf AI Exporter](${brandingApi.PRODUCT_URL})`);
      }

      output.push('---');
      const groups = groupConversationTurns(messages);
      let previousMessage = null;
      let processed = 0;
      for (let groupIndex = 0; groupIndex < groups.length; groupIndex += 1) {
        for (const message of groups[groupIndex]) {
          if (previousMessage) output.push('---');
          const branchHeading = messageBranchHeading(message, previousMessage, conversation, language);
          if (branchHeading) output.push(`## ${branchHeading}`);
          previousMessage = message;
          output.push(`## ${messagePresentationLabel(message, conversation, language, processed)}`);
          if (options.includeMessageTimestamps !== false) {
            const timestamp = formatMessageTime(getMessageTimestamp(message));
            if (timestamp) output.push(`*${timestamp}*`);
          }
          output.push(...getMarkdownMessageBlocks(message, conversation, includeThinking, language).map(normalizeMd).map(rebaseMessageHeadings));
          processed += 1;
          if (processed % 8 === 0 || processed === messages.length) {
            options.onProgress?.({ processed, total: messages.length, progress: messages.length ? processed / messages.length : 1 });
            await cooperativeYield();
          }
        }
      }

      if (showBranding) {
        output.push(`---\n*Compiled locally with [DocPdf AI Exporter · DocPdflabs.com](${brandingApi.PRODUCT_URL})*`);
      }
    }

    return `${output.join('\n\n')}\n`;
  }

  function markdownToPlain(value) {
    const blocks = parseMarkdownBlocks(value);
    const output = [];
    for (const block of blocks) {
      if (block.type === 'heading' || block.type === 'paragraph') output.push(inlinePlainText(block.text));
      else if (block.type === 'quote') output.push(block.text.split('\n').map((line) => `│ ${inlinePlainText(line)}`).join('\n'));
      else if (block.type === 'list') {
        block.items.forEach((item, index) => output.push(`${'  '.repeat(item.level || 0)}${block.ordered ? `${index + 1}.` : '•'} ${inlinePlainText(item.text)}`));
      } else if (block.type === 'table') {
        block.rows.forEach((row) => output.push(row.map((cell) => inlinePlainText(cell)).join('  |  ')));
      } else if (block.type === 'code') output.push(block.text);
      else if (block.type === 'hr') output.push('────────────────────────────────────────');
    }
    return output.join('\n\n');
  }

  function buildText(conversation, options = {}) {
    const isPro = options.isPro === true || options.format === 'pro_markdown';
    const showBranding=brandingApi.resolveDocumentBranding({...options,isPro});
    const plain = markdownToPlain(buildMarkdown(conversation, { ...options, isPro: true, includeBranding:false, convertMath: true }));
    if (showBranding && brandingApi?.getFreeDocHeaderTxt && brandingApi?.getFreeDocFooterTxt) {
      return `${brandingApi.getFreeDocHeaderTxt('txt')}${plain}\n${brandingApi.getFreeDocFooterTxt('txt')}\n`;
    }
    return `${plain}\n`;
  }

  async function buildTextAsync(conversation, options = {}) {
    const isPro = options.isPro === true || options.format === 'pro_markdown';
    const showBranding=brandingApi.resolveDocumentBranding({...options,isPro});
    const plain = markdownToPlain(await buildMarkdownAsync(conversation, { ...options, isPro: true, includeBranding:false, convertMath: true }));
    if (showBranding && brandingApi?.getFreeDocHeaderTxt && brandingApi?.getFreeDocFooterTxt) {
      return `${brandingApi.getFreeDocHeaderTxt('txt')}${plain}\n${brandingApi.getFreeDocFooterTxt('txt')}\n`;
    }
    return `${plain}\n`;
  }

  return Object.freeze({
    decodeHtmlEntities, normalizeCellBreaks, normalizePresentationMarkdown, parseHtmlTable, serializeTableCell,
    normalizePlatformKey,
    normalizeTimestampValue,
    getMessageTimestamp,
    messageBranchHeading,
    messagePresentationLabel,
    rebaseMessageHeadings,
    formatMessageTime,
    formatLocalDate,
    formatExportDate,
    getMessageBlocks,
    stripRedundantMessageHeading,
    stripInternalReferenceArtifacts,
    cleanTrackingUrl,
    normalizeMarkdownContent,
    normalizeMarkdownSpacing,
    parseMarkdownBlocks,
    parseInlineMarkdown,
    repairFlattenedComparisonTables,
    groupConversationTurns,
    collectModelIds,
    messageModelLabel,
    preparationNotice,
    extractMessagePreviewParts,
    buildMarkdown,
    buildMarkdownAsync,
    buildText,
    buildTextAsync
  });
});

