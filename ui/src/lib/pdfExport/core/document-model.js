(function initDocPdfDocumentModel(root, factory) {
  const commonJs = typeof module === 'object' && module.exports;
  const api = factory(
    root.DocPdfFormat || (commonJs && typeof require === 'function' ? require('./format.js') : null),
    root.DocPdfContentFidelity || (commonJs && typeof require === 'function' ? require('./content-fidelity.js') : null),
    root.DocPdfFidelityMarkdown || (commonJs && typeof require === 'function' ? require('./fidelity-markdown.js') : null)
  );
  if (commonJs) module.exports = api;
  else Object.defineProperty(root, 'DocPdfDocumentModel', { value: Object.freeze(api), configurable: false, writable: false });
})(typeof globalThis !== 'undefined' ? globalThis : this, function createDocPdfDocumentModel(formatApi, fidelityApi, markdownApi) {
  'use strict';

  if (!fidelityApi || !markdownApi) throw new Error('DOCPDF_FIDELITY_MODULES_REQUIRED');

  const SCOPE_NAMES = [
    'whole_conversation', 'active_branch', 'all_branches', 'latest_answer', 'latest_query_and_answer',
    'assistant_only', 'user_only', 'selected_text', 'manual_selection', 'inline_answer',
    'inline_query_and_answer', 'date_filtered', 'available_visible_content'
  ];
  const SCOPE_LABELS = Object.freeze(Object.fromEntries(SCOPE_NAMES.map((value) => [value, Object.freeze({
    ru: fidelityApi.presentationMetadataLabel({ domain: 'presentation_scope', value }, 'ru'),
    en: fidelityApi.presentationMetadataLabel({ domain: 'presentation_scope', value }, 'en')
  })])));

  function cleanMetadata(value, max = 10_000) {
    return fidelityApi.safeUiLabel(value, { maxLength: max, fallback: '' });
  }

  function publicationText(value, max = 2_000_000) {
    return fidelityApi.verbatimContentText(value, { maxLength: max, sourceLocator: 'legacy-publicationText-call' });
  }

  function safeHttpUrl(value) {
    const original=String(value||'').replace(/\u0000/g,'').trim();
    if(/^(?:data:image\/(?:png|jpeg|jpg|webp);base64,|blob:)/i.test(original))return original.length<=12000000?original:'';
    const raw=original.slice(0,4096);
    if (!raw) return '';
    if (/^(?:data:image\/(?:png|jpeg|jpg|webp);base64,|blob:)/i.test(raw)) return raw;
    try {
      const url = new URL(raw);
      if (!['https:', 'http:'].includes(url.protocol)) return '';
      url.username = '';
      url.password = '';
      return url.toString();
    } catch (_) {
      return '';
    }
  }

  function spansText(spans) {
    return (Array.isArray(spans) ? spans : []).map((span) => String(span?.text || '')).join('');
  }

  function blockSemanticText(block) {
    if (block.type === 'table') return '';
    if (block.spans) return spansText(block.spans);
    if (block.text != null) return String(block.text);
    if (block.sourceText != null) return String(block.sourceText);
    if (block.items) return block.items.map((item) => spansText(item.spans)).join('\n');
    if (block.blocks) return block.blocks.map(blockSemanticText).join('\n');
    return [block.name, block.title, block.caption, block.detail, block.url].filter((value) => value != null && value !== '').join('\n');
  }

  function decorateBlock(block, { sourceKind, fidelityMode, sourceLocator, semanticSource = null }) {
    const sourceSemanticHash = block.type === 'table'
      ? fidelityApi.semanticHashTable(block.rows || [])
      : fidelityApi.semanticHashText(semanticSource == null ? blockSemanticText(block) : semanticSource);
    return { ...block, source: block.source || sourceKind, sourceKind, fidelityMode, sourceSemanticHash, sourceLocator };
  }

  function markdownBlocks(value, sourceKind, sourceLocator) {
    return markdownApi.parseFidelityMarkdown(value).map((block, blockIndex) => decorateBlock(block.type === 'table'
      ? { ...block, cellSpans: block.rows.map(row => row.map(cell => markdownApi.parseInlineFidelity(cell))) } : block, {
      sourceKind,
      fidelityMode: block.type === 'code' ? 'lossless_code' : block.type === 'table' ? 'lossless_table' : 'lossless_text',
      sourceLocator: `${sourceLocator}.blocks[${blockIndex}]`
    }));
  }

  function localeKey(value) {
    return String(value || 'en').toLowerCase().startsWith('ru') ? 'ru' : 'en';
  }

  function segmentProjection(segment, messageIndex, segmentIndex, includeThinking, language) {
    const type = String(segment?.type || 'text').toLowerCase();
    const locator = `messages[${messageIndex}].segments[${segmentIndex}]`;
    const rawContent = segment?.content == null ? '' : String(segment.content);
    const content = fidelityApi.verbatimContentText(rawContent, { maxLength: 2_000_000, sourceLocator: `${locator}.content` });
    const rawName = segment?.name == null ? '' : String(segment.name);
    const name = fidelityApi.safeUiLabel(rawName, { maxLength: 240, fallback: '' });
    const transformations = [
      ...fidelityApi.normalizationRecords(rawContent, `${locator}.content`),
      ...fidelityApi.normalizationRecords(rawName, `${locator}.name`)
    ];

    if (type === 'thinking') {
      if (!includeThinking || !content) return { blocks: [], transformations };
      const nested = markdownBlocks(content, 'thinking', `${locator}.content`);
      return {
        blocks: [decorateBlock({
          type: 'callout', variant: 'thinking', label: language === 'ru' ? 'Размышление модели' : 'Model reasoning', blocks: nested
        }, { sourceKind: 'thinking', fidelityMode: 'lossless_text', sourceLocator: `${locator}.content`, semanticSource: content })], transformations
      };
    }
    if (['image', 'image_url'].includes(type)) {
      if (!content && !segment?.url) return { blocks: [], transformations };
      const block = decorateBlock({
        type: 'image', url: safeHttpUrl(segment?.url || content), caption: name || (language === 'ru' ? 'Изображение' : 'Image'), alt: name || 'image'
      }, { sourceKind: 'image', fidelityMode: 'lossless_text', sourceLocator: locator, semanticSource: `${name}\n${content}` });
      return { blocks: [block], transformations };
    }
    if (['attachment', 'file', 'generated_file', 'artifact'].includes(type)) {
      if (!content && !name && !segment?.url) return { blocks: [], transformations };
      const block = decorateBlock({
        type: 'file_reference', name: name || (language === 'ru' ? 'Файл' : 'File'), url: safeHttpUrl(segment?.url || content), detail: content
      }, { sourceKind: 'attachment', fidelityMode: 'lossless_text', sourceLocator: locator, semanticSource: `${name}\n${content}\n${segment?.url || ''}` });
      return { blocks: [block], transformations };
    }
    if (['citation', 'source'].includes(type)) {
      if (!content && !name && !segment?.url) return { blocks: [], transformations };
      const display = fidelityApi.typedCitationToDisplay({
        type: 'citation', provenance: segment?.provenance || 'host_typed_citation', title: name,
        content, detail: segment?.detail || '', url: segment?.url || ''
      }, language);
      return { blocks: [decorateBlock(display, {
        sourceKind: 'typed_citation', fidelityMode: 'rendered_citation', sourceLocator: locator,
        semanticSource: `${name}\n${content}\n${segment?.detail || ''}\n${segment?.url || ''}`
      })], transformations };
    }
    if (['formula', 'math', 'latex'].includes(type)) {
      if (!content) return { blocks: [], transformations };
      return { blocks: [decorateBlock({
        type: 'formula', sourceText: fidelityApi.compileLatexToReadableUnicode(content), rawSource:content, mathAst:fidelityApi.parseMathToAst(content), fidelity: 'structured_math_source_preserved'
      }, { sourceKind: 'formula', fidelityMode: 'lossless_text', sourceLocator: `${locator}.content`, semanticSource: content })], transformations };
    }
    if (!['text', 'markdown'].includes(type) && (name || segment?.url)) {
      return { blocks: [decorateBlock({
        type: 'file_reference', name, url: safeHttpUrl(segment?.url || ''), detail: content
      }, { sourceKind: type, fidelityMode: 'lossless_text', sourceLocator: locator,
        semanticSource: `${name}\n${content}\n${segment?.url || ''}` })], transformations };
    }
    if (!content) return { blocks: [], transformations };
    return { blocks: markdownBlocks(content, type === 'markdown' ? 'message_markdown' : 'message_text', `${locator}.content`), transformations };
  }

  function roleLabel(role, language, site) {
    if (role === 'user') return language === 'ru' ? 'Ваш запрос' : 'Your request';
    if (role === 'assistant') return cleanMetadata(site || (language === 'ru' ? 'Ассистент' : 'Assistant'), 120);
    if (role === 'system') return language === 'ru' ? 'Система' : 'System';
    if (role === 'tool') return language === 'ru' ? 'Инструмент' : 'Tool';
    return language === 'ru' ? 'Сообщение' : 'Message';
  }

  function friendlyModelLabel(message, conversation) {
    const candidates = [message?.displayModel, message?.modelId, message?.model].map((value) => cleanMetadata(value, 180)).filter(Boolean);
    const generic = new Set(['ai', 'assistant', 'model', 'chatgpt', 'gemini', 'claude', 'perplexity', cleanMetadata(conversation?.site, 120).toLowerCase()]);
    for (const candidate of candidates) {
      if (generic.has(candidate.toLowerCase())) continue;
      if (/\d|\b(?:pro|max|mini|flash|sonnet|opus|haiku|turbo)\b/i.test(candidate)) return candidate;
    }
    return '';
  }

  // ICU formatters carry native allocation costs. Reuse only locale/zone
  // configuration, never source timestamps or rendered conversation content.
  const timestampFormatters = new Map();
  const TIMESTAMP_FORMATTER_LIMIT = 16;

  function localizedTimestamp(value, language, timeZone = 'UTC') {
    const raw = String(value || '').replace(/\u0000/g, '').trim().slice(0, 120);
    if (!raw) return '';
    const date = new Date(formatApi.normalizeTimestampValue(value));
    if (!Number.isFinite(date.getTime())) return '';
    try {
      const locale = language === 'ru' ? 'ru-RU' : 'en-US';
      const key = `${locale}\0${String(timeZone)}`;
      let formatter = timestampFormatters.get(key);
      if (!formatter) {
        formatter = new Intl.DateTimeFormat(locale, {
          timeZone, day: 'numeric', month: 'long', year: 'numeric', hour: '2-digit', minute: '2-digit', hour12: false
        });
        if (timestampFormatters.size >= TIMESTAMP_FORMATTER_LIMIT) timestampFormatters.delete(timestampFormatters.keys().next().value);
        timestampFormatters.set(key, formatter);
      }
      return formatter.format(date).replace(/\s+г\.,/u, ',');
    } catch (_) {
      return date.toISOString().slice(0, 16).replace('T', ' ');
    }
  }

  function verificationLabel(verification, language) {
    const state = String(verification?.state || verification?.status || '').toLowerCase();
    if (!state) return '';
    if (/verified|complete|parity|full/.test(state) && !/unverified|incomplete|partial|failed/.test(state)) return language === 'ru' ? 'Источник проверен' : 'Source verified';
    if (/partial|trim|incomplete/.test(state)) return language === 'ru' ? 'Экспорт доступного объёма' : 'Available scope exported';
    if (/failed|blocked/.test(state)) return language === 'ru' ? 'Проверка источника не завершена' : 'Source verification incomplete';
    return language === 'ru' ? 'Источник обработан локально' : 'Source processed locally';
  }

  function normalizePresentationScope(conversation, language) {
    const source = conversation?.presentationScope && typeof conversation.presentationScope === 'object' ? conversation.presentationScope : {
      schemaVersion: 'ExportPresentationScopeV1', mode: 'whole_conversation', exportedMessageCount: Array.isArray(conversation?.messages) ? conversation.messages.length : 0,
      sourceMessageCount: null, branchScope: 'active', roleFilter: 'all', dateFilterApplied: false,
      selectionSource: 'final_export_projection', wholeConversationIncluded: false
    };
    const mode = Object.prototype.hasOwnProperty.call(SCOPE_LABELS, source.mode) ? source.mode : 'whole_conversation';
    return {
      schemaVersion: 'ExportPresentationScopeV1', mode, humanLabelKey: mode,
      humanLabel: fidelityApi.presentationMetadataLabel({ domain: 'presentation_scope', value: mode }, language),
      exportedMessageCount: Math.max(0, Number(source.exportedMessageCount) || 0),
      sourceMessageCount: source.sourceMessageCount != null && Number.isFinite(Number(source.sourceMessageCount)) ? Math.max(0, Number(source.sourceMessageCount)) : null,
      branchScope: cleanMetadata(source.branchScope || 'active', 40), roleFilter: cleanMetadata(source.roleFilter || 'all', 40),
      dateFilterApplied: source.dateFilterApplied === true, selectionSource: cleanMetadata(source.selectionSource || 'final_export_projection', 80),
      wholeConversationIncluded: source.wholeConversationIncluded === true
    };
  }

  function normalizeMetadataPolicy(options = {}) {
    const mode = ['minimal', 'timestamps', 'full'].includes(options.pdfMessageMetadata) ? options.pdfMessageMetadata : 'timestamps';
    return { schemaVersion: 'PdfMessageMetadataPolicyV1', mode, showTimestamp: mode === 'timestamps' || mode === 'full', showModel: options.pdfShowModel === true || mode === 'full' };
  }

  function buildMessageSection(message, conversation, index, options, metadataPolicy) {
    const language = localeKey(options.language);
    const blocks = [];
    const transformations = [];
    if (Array.isArray(message?.segments) && message.segments.length) {
      message.segments.forEach((segment, segmentIndex) => {
        const projection = segmentProjection(segment, index, segmentIndex, options.includeThinking !== false, language);
        blocks.push(...projection.blocks);
        transformations.push(...projection.transformations);
      });
    } else {
      const locator = `messages[${index}].content`;
      const raw = String(message?.content || '');
      const content = fidelityApi.verbatimContentText(raw, { maxLength: 2_000_000, sourceLocator: locator });
      transformations.push(...fidelityApi.normalizationRecords(raw, locator));
      blocks.push(...markdownBlocks(content, 'message_text', locator));
    }
    if (!blocks.length) blocks.push({
      type: 'paragraph', spans: markdownApi.parseInlineFidelity(language === 'ru' ? '(Нет экспортируемого содержимого)' : '(No exportable content)'), source: 'generated_placeholder'
    });
    const role = String(message?.role || 'unknown').toLowerCase();
    return {
      section: {
        branchHeading: formatApi.messageBranchHeading(message, conversation?.messages?.[index - 1], conversation, language),
        type: 'message_section', id: cleanMetadata(message?.id || `message-${index + 1}`, 200), ordinal: index + 1, role,
        roleLabel: roleLabel(role, language, conversation?.site), friendlyModelLabel: metadataPolicy.showModel ? friendlyModelLabel(message, conversation) : '',
        localizedTimestamp: metadataPolicy.showTimestamp ? localizedTimestamp(formatApi.getMessageTimestamp(message), language, options.timeZone || 'UTC') : '', blocks
      },
      contentBlocks: blocks.filter((block) => block.sourceSemanticHash), transformations
    };
  }

  function uniqueTransformations(records) {
    const seen = new Set();
    return records.filter((record) => {
      const key = `${record.kind}\0${record.sourceLocator}`;
      if (seen.has(key)) return false;
      seen.add(key);
      return true;
    });
  }

  function assembleDocumentModel(conversation, options, language, projections, metadataPolicy) {
    const sections = projections.map((projection) => projection.section);
    const presentationScope = normalizePresentationScope(conversation, language);
    const verification = conversation?.sourceVerification || conversation?.completeness || null;
    const warnings = [...new Set([
      ...(Array.isArray(conversation?.latestTurnSelection?.warnings) ? conversation.latestTurnSelection.warnings : []),
      ...(Array.isArray(verification?.warnings) ? verification.warnings : [])
    ].filter(Boolean).map(String))];
    const sourceUrl = safeHttpUrl(conversation?.url || '');
    const exportedAt = String(conversation?.exportedAt || new Date().toISOString()).replace(/\u0000/g, '').slice(0, 100);
    const site = cleanMetadata(conversation?.site || 'AI', 120) || 'AI';
    const rawTitle = conversation?.title || (language === 'ru' ? 'AI-диалог' : 'AI conversation');
    const title = fidelityApi.verbatimContentText(rawTitle, { maxLength: 240, sourceLocator: 'conversation.title' });
    const exportDetails = {
      schemaVersion: 'PdfExportDetailsV1', platform: site, scopeLabel: presentationScope.humanLabel, exportedMessageCount: sections.length,
      localizedExportTime: localizedTimestamp(exportedAt, language, options.timeZone || 'UTC'), sourceUrl,
      sourceLinkLabel: language === 'ru' ? 'Открыть исходный диалог' : 'Open source conversation', verificationLabel: verificationLabel(verification, language)
    };
    const transformations = uniqueTransformations([
      ...fidelityApi.normalizationRecords(rawTitle, 'conversation.title'), ...projections.flatMap((projection) => projection.transformations)
    ]);
    const metadata = {
      schemaVersion: 'DocumentMetadataV3', presentationScope, platformIdentity: { key: cleanMetadata(conversation?.platformKey || '', 80), label: site },
      localizedLabels: { scope: presentationScope.humanLabel }, exportedAt, sourceUrlPolicy: sourceUrl ? 'safe_http_url' : 'omitted', exportDetails,
      extractionMode: cleanMetadata(conversation?.extractionMode || '', 240), platformKey: cleanMetadata(conversation?.platformKey || '', 80),
      outputCoverage: conversation?.outputCoverage ? structuredClone(conversation.outputCoverage) : null,
      sourceVerification: verification ? structuredClone(verification) : null
    };
    return {
      schemaVersion: 'DocumentModelV3', language, title, site, sourceUrl, exportedAt, presentationScope,
      preparationNotice: formatApi.preparationNotice(conversation, language),
      scope: presentationScope.mode, scopeLabel: presentationScope.humanLabel, wholeConversationIncluded: presentationScope.wholeConversationIncluded,
      titleProvenance: cleanMetadata(conversation?.titleProvenance || '', 80), messageCount: sections.length, sections,
      contentBlocks: projections.flatMap((projection) => projection.contentBlocks), transformations, warnings,
      presentationProfile: cleanMetadata(options.presentationProfile || options.template || 'editorial', 40), messageMetadataPolicy: metadataPolicy,
      exportDetails, normalizedCitations: sections.flatMap((section) => section.blocks.filter((block) => block.type === 'citation').map((block) => ({ title: block.title, url: block.url || '' }))),
      latestTurnSelection: conversation?.latestTurnSelection ? structuredClone(conversation.latestTurnSelection) : null, metadata
    };
  }

  function buildDocumentModel(conversation, options = {}) {
    const language = localeKey(options.language);
    const messages = Array.isArray(conversation?.messages) ? conversation.messages : [];
    const metadataPolicy = normalizeMetadataPolicy(options);
    const projections = messages.map((message, index) => buildMessageSection(message, conversation, index, { ...options, language }, metadataPolicy));
    return assembleDocumentModel(conversation, options, language, projections, metadataPolicy);
  }

  async function buildDocumentModelAsync(conversation, options = {}, context = {}) {
    const language = localeKey(options.language);
    const messages = Array.isArray(conversation?.messages) ? conversation.messages : [];
    const metadataPolicy = normalizeMetadataPolicy(options);
    const projections = [];
    const total = Math.max(1, messages.length);
    const yieldFn = typeof context.yieldFn === 'function' ? context.yieldFn : () => new Promise((resolve) => setTimeout(resolve, 0));
    for (let index = 0; index < messages.length; index += 1) {
      if (context.isCancelled?.()) {
        const error = new Error('EXPORT_CANCELLED');
        error.code = 'EXPORT_CANCELLED';
        throw error;
      }
      projections.push(buildMessageSection(messages[index], conversation, index, { ...options, language }, metadataPolicy));
      if (index % 96 === 95) {
        if (context.onProgress) await context.onProgress(Math.min(8, Math.max(1, Math.round((index + 1) / total * 8))));
        await yieldFn();
      }
    }
    return assembleDocumentModel(conversation, options, language, projections, metadataPolicy);
  }

  function collectPlainText(model) {
    const out = [model.title, model.site, model.scopeLabel, model.preparationNotice];
    for (const section of model.sections || []) {
      out.push(section.roleLabel, section.friendlyModelLabel, section.localizedTimestamp);
      for (const block of section.blocks || []) {
        if (block.spans) out.push(spansText(block.spans));
        if (block.text != null) out.push(block.text);
        if (block.sourceText != null) out.push(block.sourceText);
        if (block.rows) for (const row of block.cellSpans || block.rows.map(row => row.map(cell => markdownApi.parseInlineFidelity(cell)))) out.push(row.map(spansText).join('\t'));
        if (block.items) for (const item of block.items) out.push(spansText(item.spans));
        if (block.blocks) for (const nested of block.blocks) out.push(blockSemanticText(nested));
        if (block.name) out.push(block.name);
        if (block.title) out.push(block.title);
        if (block.caption) out.push(block.caption);
        if (block.detail) out.push(block.detail);
      }
    }
    return out.filter((value) => value !== '' && value != null).join('\n');
  }

  return Object.freeze({
    schemaVersion: 'DocumentModelV3', buildDocumentModel, buildDocumentModelAsync, collectPlainText, safeHttpUrl,
    publicationText, verbatimContentText: fidelityApi.verbatimContentText,
    presentationMetadataLabel: fidelityApi.presentationMetadataLabel, typedCitationToDisplay: fidelityApi.typedCitationToDisplay,
    safeUiLabel: fidelityApi.safeUiLabel, localizedTimestamp, SCOPE_LABELS
  });
});

