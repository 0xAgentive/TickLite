(function initDocPdfContentFidelity(root, factory) {
  const api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else Object.defineProperty(root, 'DocPdfContentFidelity', { value: Object.freeze(api), configurable: false, writable: false });
})(typeof globalThis !== 'undefined' ? globalThis : this, function createDocPdfContentFidelity() {
  'use strict';

  const METADATA_LABELS = Object.freeze({
    presentation_scope: Object.freeze({
      whole_conversation: Object.freeze({ ru: 'Весь диалог', en: 'Whole conversation' }),
      active_branch: Object.freeze({ ru: 'Активная ветвь', en: 'Active branch' }),
      all_branches: Object.freeze({ ru: 'Все ветви', en: 'All branches' }),
      latest_answer: Object.freeze({ ru: 'Последний ответ', en: 'Latest answer' }),
      latest_query_and_answer: Object.freeze({ ru: 'Запрос и ответ', en: 'Query and answer' }),
      assistant_only: Object.freeze({ ru: 'Только ответы AI', en: 'AI answers only' }),
      user_only: Object.freeze({ ru: 'Только мои сообщения', en: 'User messages only' }),
      selected_text: Object.freeze({ ru: 'Выделенный текст', en: 'Selected text' }),
      manual_selection: Object.freeze({ ru: 'Выбранные сообщения', en: 'Selected messages' }),
      inline_answer: Object.freeze({ ru: 'Ответ', en: 'Answer' }),
      inline_query_and_answer: Object.freeze({ ru: 'Вопрос и ответ', en: 'Question and answer' }),
      date_filtered: Object.freeze({ ru: 'Диалог за выбранный период', en: 'Conversation in selected period' }),
      available_visible_content: Object.freeze({ ru: 'Доступное содержимое', en: 'Available content' })
    }),
    release_state: Object.freeze({
      HOLD_FOR_OWNER_M2R2_VALIDATION: Object.freeze({ ru: 'Ожидает проверки владельцем M2R2', en: 'Awaiting owner M2R2 validation' }),
      NOT_EVALUATED: Object.freeze({ ru: 'Не проверено', en: 'Not evaluated' }),
      BLOCKED_ENVIRONMENT: Object.freeze({ ru: 'Заблокировано средой', en: 'Blocked by environment' })
    })
  });

  function typedError(code, message) {
    const error = new Error(message);
    error.code = code;
    return error;
  }

  function normalizeLfAndNul(value) {
    return String(value == null ? '' : value).replace(/\r\n?/g, '\n').replace(/\u0000/g, '');
  }

  function scalarSafePrefix(value, maxLength) {
    if (value.length <= maxLength) return value;
    let end = maxLength;
    if (end > 0 && /[\uD800-\uDBFF]/.test(value.charAt(end - 1))) end -= 1;
    return value.slice(0, end);
  }

  function verbatimContentText(value, context = {}) {
    const maxLength = Number.isInteger(context.maxLength) && context.maxLength >= 0 ? context.maxLength : 2_000_000;
    const text=String(value ?? '');
    if(text.length>maxLength) throw typedError('SOURCE_LIMIT_EXCEEDED','SOURCE_LIMIT_EXCEEDED');
    if(/\u0000/.test(text)) throw typedError('SOURCE_INVALID_CHARACTER','SOURCE_INVALID_CHARACTER');
    return text.replace(/\r\n?/g,'\n');
  }

  function localeKey(locale) {
    return String(locale || 'en').toLowerCase().startsWith('ru') ? 'ru' : 'en';
  }

  function presentationMetadataLabel(typedEnum, locale = 'en') {
    if (!typedEnum || typeof typedEnum !== 'object' || Array.isArray(typedEnum)) {
      throw typedError('INVALID_METADATA_ENUM', 'Metadata labels require a typed {domain, value} object');
    }
    const domain = String(typedEnum.domain || '');
    const value = String(typedEnum.value || '');
    const labels = METADATA_LABELS[domain]?.[value];
    if (!labels) throw typedError('UNKNOWN_METADATA_ENUM', `Unknown metadata enum ${domain}:${value}`);
    return labels[localeKey(locale)];
  }

  function safeUiLabel(value, constraints = {}) {
    const maxLength = Number.isInteger(constraints.maxLength) && constraints.maxLength >= 0 ? constraints.maxLength : 240;
    const fallback = String(constraints.fallback == null ? '' : constraints.fallback);
    const normalized = normalizeLfAndNul(value).replace(/[\t\n ]+/g, ' ').trim();
    return scalarSafePrefix(normalized || fallback, maxLength);
  }

  function safeCitationUrl(value) {
    const raw = String(value || '').trim();
    if (!raw) return '';
    try {
      const url = new URL(raw);
      if (!['https:', 'http:'].includes(url.protocol)) return '';
      url.username = '';
      url.password = '';
      for (const key of [...url.searchParams.keys()]) {
        if (/^(?:utm_(?:source|medium|campaign|term|content|id)|gclid|dclid|fbclid|msclkid|mc_cid|mc_eid)$/i.test(key)) url.searchParams.delete(key);
      }
      return url.toString().replace(/\?$/, '').replace(/\/$/, url.pathname === '/' && !url.search && !url.hash ? '' : '/');
    } catch (_) {
      return '';
    }
  }

  function stripTypedCitationWrappers(value) {
    return normalizeLfAndNul(value)
      .replace(/(?:filecite|cite|turn|filenavlist)[^]*/giu, '')
      .replace(/\bfilecite\s*[:=]?\s*(?:turn|file)?[\w:.-]+(?:\s+L\d+(?:-L?\d+)?)?/giu, '')
      .replace(/\[(?:internal|private)[-_ ]citation[^\]]*\]/giu, '')
      .trim();
  }

  function typedCitationToDisplay(citationNode, locale = 'en') {
    if (!citationNode || citationNode.type !== 'citation' || citationNode.provenance !== 'host_typed_citation') {
      throw typedError('UNTYPED_CITATION', 'Citation rendering is restricted to typed host citation nodes');
    }
    const rawTitle = stripTypedCitationWrappers(citationNode.title || citationNode.name || '');
    const candidateTitle = /^(?:https?:\/\/|filecite\b|turn\d|internal[-_ ]citation)/i.test(rawTitle) ? '' : rawTitle;
    const title = safeUiLabel(candidateTitle, {
      maxLength: 800,
      fallback: localeKey(locale) === 'ru' ? 'Источник' : 'Source'
    });
    const detail = stripTypedCitationWrappers(citationNode.detail || citationNode.content || '');
    return Object.freeze({ type: 'citation', title, detail, url: safeCitationUrl(citationNode.url || '') });
  }

  function utf8Bytes(value) {
    return new TextEncoder().encode(value);
  }

  function rightRotate(value, amount) {
    return (value >>> amount) | (value << (32 - amount));
  }

  function sha256Bytes(input) {
    const constants = new Uint32Array([
      0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
      0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
      0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
      0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
      0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
      0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
      0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
      0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2
    ]);
    const bitLength = input.length * 8;
    const paddedLength = Math.ceil((input.length + 9) / 64) * 64;
    const bytes = new Uint8Array(paddedLength);
    bytes.set(input);
    bytes[input.length] = 0x80;
    const high = Math.floor(bitLength / 0x100000000);
    const low = bitLength >>> 0;
    const view = new DataView(bytes.buffer);
    view.setUint32(paddedLength - 8, high, false);
    view.setUint32(paddedLength - 4, low, false);

    const hash = new Uint32Array([0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19]);
    const words = new Uint32Array(64);
    for (let offset = 0; offset < bytes.length; offset += 64) {
      for (let index = 0; index < 16; index += 1) words[index] = view.getUint32(offset + index * 4, false);
      for (let index = 16; index < 64; index += 1) {
        const x = words[index - 15];
        const y = words[index - 2];
        const s0 = rightRotate(x, 7) ^ rightRotate(x, 18) ^ (x >>> 3);
        const s1 = rightRotate(y, 17) ^ rightRotate(y, 19) ^ (y >>> 10);
        words[index] = (words[index - 16] + s0 + words[index - 7] + s1) >>> 0;
      }
      let [a, b, c, d, e, f, g, h] = hash;
      for (let index = 0; index < 64; index += 1) {
        const sum1 = rightRotate(e, 6) ^ rightRotate(e, 11) ^ rightRotate(e, 25);
        const choose = (e & f) ^ (~e & g);
        const temp1 = (h + sum1 + choose + constants[index] + words[index]) >>> 0;
        const sum0 = rightRotate(a, 2) ^ rightRotate(a, 13) ^ rightRotate(a, 22);
        const majority = (a & b) ^ (a & c) ^ (b & c);
        const temp2 = (sum0 + majority) >>> 0;
        h = g; g = f; f = e; e = (d + temp1) >>> 0; d = c; c = b; b = a; a = (temp1 + temp2) >>> 0;
      }
      hash[0] = (hash[0] + a) >>> 0; hash[1] = (hash[1] + b) >>> 0;
      hash[2] = (hash[2] + c) >>> 0; hash[3] = (hash[3] + d) >>> 0;
      hash[4] = (hash[4] + e) >>> 0; hash[5] = (hash[5] + f) >>> 0;
      hash[6] = (hash[6] + g) >>> 0; hash[7] = (hash[7] + h) >>> 0;
    }
    return [...hash].map((word) => word.toString(16).padStart(8, '0')).join('');
  }

  function semanticHashText(value) {
    return sha256Bytes(utf8Bytes(normalizeLfAndNul(value)));
  }

  function appendUint32(output, value) {
    output.push((value >>> 24) & 255, (value >>> 16) & 255, (value >>> 8) & 255, value & 255);
  }

  function semanticHashTable(rows) {
    const safeRows = Array.isArray(rows) ? rows : [];
    const bytes = [];
    appendUint32(bytes, safeRows.length);
    for (const row of safeRows) {
      const cells = Array.isArray(row) ? row : [];
      appendUint32(bytes, cells.length);
      for (const cell of cells) {
        const value = utf8Bytes(normalizeLfAndNul(cell));
        appendUint32(bytes, value.length);
        bytes.push(...value);
      }
    }
    return sha256Bytes(Uint8Array.from(bytes));
  }

  function normalizationRecords(value, sourceLocator) {
    const text = String(value == null ? '' : value);
    const records = [];
    if (/\r/.test(text)) records.push(Object.freeze({ schemaVersion: 'TransformationRecordV1', kind: 'line_ending_normalization', sourceLocator: String(sourceLocator || '') }));
    if (/\u0000/.test(text)) records.push(Object.freeze({ schemaVersion: 'TransformationRecordV1', kind: 'nul_removal', sourceLocator: String(sourceLocator || '') }));
    return records;
  }

  const LATEX_COMMAND_MAP = Object.freeze({
    // Greek lowercase
    'alpha': 'α', 'beta': 'β', 'gamma': 'γ', 'delta': 'δ',
    'epsilon': 'ε', 'varepsilon': 'ε', 'zeta': 'ζ', 'eta': 'η',
    'theta': 'θ', 'vartheta': 'θ', 'iota': 'ι', 'kappa': 'κ',
    'lambda': 'λ', 'mu': 'μ', 'nu': 'ν', 'xi': 'ξ',
    'pi': 'π', 'varpi': 'ϖ', 'rho': 'ρ', 'varrho': 'ϱ',
    'sigma': 'σ', 'varsigma': 'ς', 'tau': 'τ', 'upsilon': 'υ',
    'phi': 'φ', 'varphi': 'φ', 'chi': 'χ', 'psi': 'ψ', 'omega': 'ω',

    // Greek uppercase
    'Gamma': 'Γ', 'Delta': 'Δ', 'Theta': 'Θ', 'Lambda': 'Λ',
    'Xi': 'Ξ', 'Pi': 'Π', 'Sigma': 'Σ', 'Upsilon': 'Υ',
    'Phi': 'Φ', 'Psi': 'Ψ', 'Omega': 'Ω',

    // Operators & Relations
    'le': '≤', 'leq': '≤', 'ge': '≥', 'geq': '≥',
    'ne': '≠', 'neq': '≠', 'approx': '≈', 'equiv': '≡',
    'times': '×', 'cdot': '·', 'div': '÷', 'pm': '±', 'mp': '∓',
    'gg': '≫', 'll': '≪',
    'to': '→', 'rightarrow': '→', 'leftarrow': '←',
    'Rightarrow': '⇒', 'Leftarrow': '⇐', 'iff': '⇔', 'Leftrightarrow': '⇔',
    'mapsto': '↦', 'infty': '∞',
    'sum': '∑', 'prod': '∏', 'int': '∫', 'oint': '∮',
    'partial': '∂', 'nabla': '∇',
    'in': '∈', 'notin': '∉', 'ni': '∋', 'owns': '∋',
    'subset': '⊂', 'supset': '⊃', 'subseteq': '⊆', 'supseteq': '⊇',
    'cup': '∪', 'cap': '∩', 'forall': '∀', 'exists': '∃', 'nexists': '∄',
    'emptyset': '∅', 'varnothing': '∅',
    'circ': '∘', 'bullet': '•', 'oplus': '⊕', 'otimes': '⊗',
    'bot': '⊥', 'top': '⊤', 'angle': '∠', 'parallel': '∥',
    'wedge': '∧', 'vee': '∨', 'neg': '¬',
    'dots': '…', 'ldots': '…', 'cdots': '…',

    // Brackets
    'lceil': '⌈', 'rceil': '⌉',
    'lfloor': '⌊', 'rfloor': '⌋',
    'langle': '⟨', 'rangle': '⟩',
    'vert': '|', 'Vert': '‖',
    'mid': '∣',

    // Common functions (strip backslash)
    'log': 'log', 'ln': 'ln', 'exp': 'exp',
    'sin': 'sin', 'cos': 'cos', 'tan': 'tan',
    'min': 'min', 'max': 'max', 'lim': 'lim',
    'det': 'det', 'arg': 'arg', 'deg': 'deg'
  });

  const MATHCAL_MAP = Object.freeze({
    'A': '𝒜', 'B': 'ℬ', 'C': '𝒞', 'D': '𝒟', 'E': 'ℰ', 'F': 'ℱ', 'G': '𝒢',
    'H': 'ℋ', 'I': 'ℐ', 'J': '𝒥', 'K': '𝒦', 'L': 'ℒ', 'M': 'ℳ', 'N': '𝒩',
    'O': '𝒪', 'P': '𝒫', 'Q': '𝒬', 'R': 'ℛ', 'S': '𝒮', 'T': '𝒯', 'U': '𝒰',
    'V': '𝒱', 'W': '𝒲', 'X': '𝒳', 'Y': '𝒴', 'Z': '𝒵',
    'a': '𝒶', 'b': '𝒷', 'c': '𝒸', 'd': '𝒹', 'e': 'ℯ', 'f': '𝒻', 'g': 'ℊ',
    'h': '𝒽', 'i': '𝒾', 'j': '𝒿', 'k': '𝓀', 'l': '𝓁', 'm': '𝓂', 'n': '𝓃',
    'o': 'ℴ', 'p': '𝓅', 'q': '𝓆', 'r': '𝓇', 's': '𝓈', 't': '𝓉', 'u': '𝓊',
    'v': '𝓋', 'w': '𝓌', 'x': '𝓍', 'y': '𝓎', 'z': '𝓏'
  });

  const MATHBB_MAP = Object.freeze({
    'A': '𝔸', 'B': '𝔹', 'C': 'ℂ', 'D': '𝔻', 'E': '𝔼', 'F': '𝔽', 'G': '𝔾',
    'H': 'ℍ', 'I': '𝕀', 'J': '𝕁', 'K': '𝕂', 'L': '𝕃', 'M': '𝕄', 'N': 'ℕ',
    'O': '𝕆', 'P': 'ℙ', 'Q': 'ℚ', 'R': 'ℝ', 'S': '𝕊', 'T': '𝕋', 'U': '𝕌',
    'V': '𝕍', 'W': '𝕎', 'X': '𝕏', 'Y': '𝕐', 'Z': 'ℤ',
    '0': '𝟘', '1': '𝟙', '2': '𝟚', '3': '𝟛', '4': '𝟜', '5': '𝟝', '6': '𝟞', '7': '𝟟', '8': '𝟠', '9': '𝟡'
  });

  const SUPERSCRIPTS = Object.freeze(Object.fromEntries(Array.from('⁰¹²³⁴⁵⁶⁷⁸⁹').map((c,i)=>[String(i),c])));
  const SUBSCRIPTS = Object.freeze(Object.fromEntries(Array.from('₀₁₂₃₄₅₆₇₈₉').map((c,i)=>[String(i),c])));

  const VULGAR_FRACTIONS = Object.freeze({
    '1/2': '½', '1/3': '⅓', '2/3': '⅔', '1/4': '¼', '3/4': '¾',
    '1/5': '⅕', '2/5': '⅖', '3/5': '⅗', '4/5': '⅘',
    '1/6': '⅙', '5/6': '⅚',
    '1/8': '⅛', '3/8': '⅜', '5/8': '⅝', '7/8': '⅞'
  });

  function extractBalancedBraces(str, startIndex) {
    let depth = 0;
    let start = -1;
    for (let i = startIndex; i < str.length; i++) {
      if (str[i] === '{') {
        if (depth === 0) start = i + 1;
        depth++;
      } else if (str[i] === '}') {
        depth--;
        if (depth === 0) {
          return { start, end: i, content: str.slice(start, i) };
        }
      }
    }
    return null;
  }

  function canConvertToSuperscript(str) {
    if (!str) return false;
    for (const ch of str) {
      if (!SUPERSCRIPTS[ch]) return false;
    }
    return true;
  }

  function applySuperscript(str) {
    return Array.from(str).map(ch => SUPERSCRIPTS[ch] || ch).join('');
  }

  function canConvertToSubscript(str) {
    if (!str) return false;
    for (const ch of str) {
      if (!SUBSCRIPTS[ch]) return false;
    }
    return true;
  }

  function applySubscript(str) {
    return Array.from(str).map(ch => SUBSCRIPTS[ch] || ch).join('');
  }

  // A bounded, non-evaluating TeX reader. The original input is retained beside
  // the AST; unsupported commands are explicit nodes, never discarded tokens.
  function parseMathToAst(input) {
    const source = String(input ?? '');
    let tex = source.trim();
    for (const [open, close] of [['$$','$$'], ['\\[','\\]'], ['\\(','\\)'], ['$','$']]) {
      if (tex.startsWith(open) && tex.endsWith(close) && tex.length >= open.length + close.length) {
        tex = tex.slice(open.length, -close.length); break;
      }
    }
    const warnings = [];
    let at = 0, count = 0, depth = 0;
    const legacySup = Object.fromEntries(Array.from('⁰¹²³⁴⁵⁶⁷⁸⁹').map((c,i)=>[c,String(i)]));
    Object.assign(legacySup, {'ᵐ':'m','ᵏ':'k','ˣ':'x','ᵃ':'a','ⁿ':'n','ᵇ':'b','ᶜ':'c','ᵈ':'d','ᵉ':'e','ᶠ':'f','ᵍ':'g','ʰ':'h','ⁱ':'i','ʲ':'j','ˡ':'l','ᵒ':'o','ᵖ':'p','ʳ':'r','ˢ':'s','ᵗ':'t','ᵘ':'u','ᵛ':'v','ʷ':'w','ʸ':'y','ᶻ':'z'});
    const legacySub = Object.fromEntries(Array.from('₀₁₂₃₄₅₆₇₈₉').map((c,i)=>[c,String(i)]));
    const pairs = {'(' : ')', '[' : ']', '⌈':'⌉', '⌊':'⌋', '⟨':'⟩'};
    const command = () => {
      if (tex[at] !== '\\') return null;
      const start = at++;
      const match = tex.slice(at).match(/^[A-Za-z]+/);
      if (match) at += match[0].length;
      else if (at < tex.length) at++;
      return {name:match ? match[0] : tex.slice(start+1,at), raw:tex.slice(start,at)};
    };
    const skip = () => { while (/\s/.test(tex[at] || '') && at < tex.length) at++; };
    const peekCommand = name => tex.slice(at).startsWith('\\'+name) && !/[A-Za-z]/.test(tex[at+name.length+1] || '');
    const node = value => { if (++count > 12000) throw new Error('math_node_limit'); return value; };
    function delimiter() {
      skip();
      if (tex[at] === '\\') { const c=command(); return LATEX_COMMAND_MAP[c.name] ?? ({lbrace:'{',rbrace:'}'}[c.name]) ?? c.raw; }
      return tex[at++] || '';
    }
    function rawGroup() {
      skip();
      if (tex[at] !== '{') { warnings.push('missing_text_group'); return ''; }
      at++; let level=1, value='';
      while (at < tex.length && level) {
        if (tex[at] === '\\' && /[{}_ %&#$]/.test(tex[at+1] || '')) { value+=tex[at+1]; at+=2; continue; }
        const c=tex[at++];
        if (c === '{') { level++; value+=c; }
        else if (c === '}') { if (--level) value+=c; }
        else value+=c;
      }
      if (level) warnings.push('unclosed_text_group');
      return value;
    }
    function argument() {
      skip();
      if (tex[at] === '{') { at++; return sequence('}'); }
      if (at >= tex.length) { warnings.push('missing_argument'); return []; }
      if (/\d/.test(tex[at])) return [node({type:'number',value:tex[at++]})];
      return [atom()];
    }
    function scripts(base, kind, value) {
      if (base.type==='sup' && kind==='sub') return node({type:'subsup',base:base.base,sup:base.sup,sub:value});
      if (base.type==='sub' && kind==='sup') return node({type:'subsup',base:base.base,sup:value,sub:base.sub});
      if(base.type===kind||base.type==='subsup'){
        warnings.push('duplicate_script');
        return node({type:'unknown',value:source});
      }
      return node({type:kind,base:[base],[kind]:value});
    }
    function atom() {
      skip(); const c=tex[at];
      if (c === '{') { at++; return node({type:'group',body:sequence('}')}); }
      if (c === '&') { at++; return node({type:'align',value:'&'}); }
      if (c === '\\') {
        const cmd=command(), name=cmd.name;
        if (['frac','dfrac','tfrac'].includes(name)) return node({type:'frac',num:argument(),den:argument()});
        if (name==='sqrt') {
          skip(); let degree=null;
          if (tex[at]==='[') { at++; degree=sequence(']'); }
          return node({type:'sqrt',degree,rad:argument()});
        }
        if (['text','mathrm','mathbf','mathit','mathsf','mathtt','operatorname'].includes(name)) {
          return node({type:'text',value:rawGroup(),variant:name==='mathbf'?'bold':name==='mathit'?'italic':'normal',function:name==='operatorname'});
        }
        if (name==='mathcal') {
          const val=rawGroup();
          const mapped=Array.from(val).map(ch=>MATHCAL_MAP[ch]||ch).join('');
          return node({type:'ident',value:mapped,variant:'calligraphic'});
        }
        if (name==='mathbb') {
          const val=rawGroup();
          const mapped=Array.from(val).map(ch=>MATHBB_MAP[ch]||ch).join('');
          return node({type:'ident',value:mapped,variant:'blackboard'});
        }
        if (name==='begin') {
          const envName=rawGroup();
          const body=sequence(null,null,envName);
          if (peekCommand('end')) {
            command();
            const endEnv=rawGroup();
            if (endEnv!==envName) warnings.push('mismatched_environment:'+endEnv);
          } else {
            warnings.push('unclosed_environment:'+envName);
          }
          const is2dEnv = ['pmatrix', 'bmatrix', 'matrix', 'Bmatrix', 'vmatrix', 'Vmatrix', 'cases', 'aligned', 'align', 'align*', 'gather', 'split'].includes(envName);
          let rows = null;
          if (is2dEnv) {
            rows = [];
            let currentCells = [];
            let currentCell = [];
            for (const token of body) {
              if (token.type === 'break') {
                currentCells.push(currentCell);
                rows.push(currentCells);
                currentCells = [];
                currentCell = [];
              } else if (token.type === 'align') {
                currentCells.push(currentCell);
                currentCell = [];
              } else {
                currentCell.push(token);
              }
            }
            if (currentCell.length || currentCells.length || !rows.length) {
              currentCells.push(currentCell);
              rows.push(currentCells);
            }
          }
          if (envName==='cases') {
            return node({type:'delim',left:'{',right:'',body,env:envName,rows});
          }
          if (envName==='pmatrix') {
            return node({type:'delim',left:'(',right:')',body,env:envName,rows});
          }
          if (envName==='bmatrix') {
            return node({type:'delim',left:'[',right:']',body,env:envName,rows});
          }
          if (envName==='Bmatrix') {
            return node({type:'delim',left:'{',right:'}',body,env:envName,rows});
          }
          if (envName==='vmatrix') {
            return node({type:'delim',left:'|',right:'|',body,env:envName,rows});
          }
          if (envName==='Vmatrix') {
            return node({type:'delim',left:'\u2016',right:'\u2016',body,env:envName,rows});
          }
          return node({type:'group',body,env:envName,rows});
        }
        if (name==='left') {
          const left=delimiter(), body=sequence(null,'right');
          let right='';
          if (peekCommand('right')) { command(); right=delimiter(); } else warnings.push('missing_right_delimiter');
          return node({type:'delim',left:left==='.'?'':left,right:right==='.'?'':right,body});
        }
        const mapped=LATEX_COMMAND_MAP[name];
        if (['lceil','lfloor','langle'].includes(name)) {
          const closing={lceil:'rceil',lfloor:'rfloor',langle:'rangle'}[name];
          // Only pair when a closing command exists. A stand-alone bracket is a symbol.
          if (tex.slice(at).includes('\\'+closing)) {
            const body=sequence(null,closing);
            if (peekCommand(closing)) command();
            return node({type:'delim',left:mapped,right:LATEX_COMMAND_MAP[closing],body});
          }
        }
        if (mapped !== undefined) return node({type:/^(?:log|ln|sin|cos|tan|exp|min|max|lim|det|arg|deg)$/.test(name)?'function':/[≤≥≠≈≡×·÷±∓≫≪→←⇒⇐⇔∈∉⊂⊃⊆⊇∪∩]/u.test(mapped)?'operator':'symbol',value:mapped});
        if (name==='limits'||name==='nolimits'||['displaystyle','textstyle','scriptstyle','scriptscriptstyle'].includes(name)) return node({type:'space',value:''});
        if (['quad','qquad',',',';',':','!',' '].includes(name)) return node({type:'space',value:name==='!'?'':' '});
        if (name==='\\') return node({type:'break'});
        if (['{','}','_','%','&','$','#','|'].includes(name)) return node({type:'text',value:name});
        if (['big','Big','bigg','Bigg','bigl','bigr','Bigl','Bigr'].includes(name)) return node({type:'symbol',value:delimiter()});
        warnings.push('unsupported_command:'+name);
        return node({type:'unknown',value:cmd.raw});
      }
      if (pairs[c]) { at++; return node({type:'delim',left:c,right:pairs[c],body:sequence(pairs[c])}); }
      if (c === '%') { while(at<tex.length && tex[at]!=='\n')at++; return node({type:'space',value:''}); }
      if (c === undefined) return node({type:'text',value:''});
      const number=tex.slice(at).match(/^\d+(?:\.\d+)?/);
      if (number) { at+=number[0].length; return node({type:'number',value:number[0]}); }
      const cp=tex.codePointAt(at),value=String.fromCodePoint(cp);at+=value.length;
      if (/\p{L}/u.test(value)) return node({type:'ident',value});
      return node({type:/[=+\-*/<>≤≥≠≈×·÷±≫≪→⇒?:]/u.test(value)?'operator':'symbol',value});
    }
    function sequence(close=null,closeCommand=null,closeEnv=null) {
      if (++depth>64) throw new Error('math_depth_limit');
      const body=[]; let closed=false;
      while(at<tex.length) {
        skip(); if(at>=tex.length)break;
        if (close && tex[at]===close) { at++; closed=true; break; }
        if (closeCommand && peekCommand(closeCommand)) { closed=true; break; }
        if (closeEnv && peekCommand('end')) {
          const savedAt=at;
          command();
          const nextEnv=rawGroup();
          at=savedAt;
          if (nextEnv===closeEnv) { closed=true; break; }
        }
        if (tex[at]==='}' && !close) { warnings.push('unexpected_closing_brace'); at++; body.push(node({type:'symbol',value:'}'})); continue; }
        if ((tex[at]==='^'||tex[at]==='_') && body.length) {
          const kind=tex[at++]==='^'?'sup':'sub';body.push(scripts(body.pop(),kind,argument()));continue;
        }
        const map=legacySup[tex[at]]?legacySup:legacySub[tex[at]]?legacySub:null;
        if(map&&body.length){let v='';while(map[tex[at]])v+=map[tex[at++]];body.push(scripts(body.pop(),map===legacySup?'sup':'sub',[node({type:/^\d+$/.test(v)?'number':'ident',value:v})]));continue;}
        const before=at;body.push(atom()); if(at<=before) throw new Error('math_parser_no_progress');
      }
      depth--;
      if ((close||closeCommand||closeEnv)&&!closed) warnings.push('unclosed_group_or_delimiter');
      return body;
    }
    try {
      if (tex.length>100000) throw new Error('math_source_limit');
      const body=sequence();
      return {type:'math',schemaVersion:'MathAstV1',source,body:warnings.length?[{type:'unknown',value:source}]:body,warnings:[...new Set(warnings)],supported:warnings.length===0};
    } catch(error) {
      return {type:'math',schemaVersion:'MathAstV1',source,body:[{type:'unknown',value:source}],warnings:[String(error.message)],supported:false};
    }
  }

  function mathAstToText(ast, options={}) {
    const many=items=>(items||[]).map((item,i,arr)=>one(item,arr[i-1]||null,arr[i+1]||null)+(i<items.length-1&&['sup','sub','subsup','function'].includes(item.type)&&['ident','number','text','function','sup','sub','subsup'].includes(items[i+1].type)?' ':'')).join('');
    const complex=items=>(items||[]).some(n=>n.type==='operator'||n.type==='frac');
    const script=(items,kind)=>{
      const value=many(items).trim(),map=kind==='sup'?SUPERSCRIPTS:SUBSCRIPTS;
      if(value && /^[0-9]+$/.test(value))return Array.from(value,c=>map[c]).join('');
      const simple=(items||[]).length===1&&(items[0].type==='delim'||['ident','number','text','symbol'].includes(items[0].type)&&Array.from(value).length===1);
      return (kind==='sup'?'^':'_')+(simple?value:'('+value+')');
    };
    function one(n,prev=null,next=null) {
      if(n.rows && ['pmatrix','bmatrix','matrix','Bmatrix','vmatrix','Vmatrix','cases','aligned','align','align*','gather','split'].includes(n.env)) {
        const rowTexts = n.rows.map(r => r.map(cell => many(cell).trim()).join('  '));
        if (n.type === 'delim') {
          return n.left + rowTexts.join('; ') + n.right;
        }
        return rowTexts.join('\n');
      }
      if(n.type==='math'||n.type==='group')return many(n.body);
      if(n.type==='frac'){
        const a=many(n.num).trim(),b=many(n.den).trim();
        if(/^\d+$/.test(a)&&/^\d+$/.test(b))return a+'/'+b;
        return (complex(n.num)?'('+a+')':a)+' / '+(complex(n.den)?'('+b+')':b);
      }
      const base=()=>{
        const value=many(n.base),grouped=n.base?.some(part=>part.type==='group'&&complex(part.body));
        return grouped?'('+value+')':value;
      };
      if(n.type==='sup'||n.type==='sub')return base()+script(n[n.type],n.type);
      if(n.type==='subsup')return base()+script(n.sub,'sub')+script(n.sup,'sup');
      if(n.type==='sqrt')return (n.degree?'root['+many(n.degree)+']':'√')+'('+many(n.rad)+')';
      if(n.type==='delim')return n.left+many(n.body)+n.right;
      if(n.type==='operator'){
        if(n.value==='×'&&!next)return n.value;
        if((n.value==='+'||n.value==='-')&&(!prev||prev.type==='operator'||prev.type==='align'))return n.value;
        return ' '+n.value+' ';
      }
      if(n.type==='align')return ' ';
      if(n.type==='break')return '\n';
      return n.value||'';
    }
    return one(Array.isArray(ast)?{type:'math',body:ast}:ast).replace(/[ \t]+/g,' ').replace(/([⌈⌊(\[])\s+/g,'$1').replace(/\s+([⌉⌋)\]])/g,'$1').trim();
  }

  function compileLatexToReadableUnicode(texString, options={}) {
    return mathAstToText(parseMathToAst(texString),options);
  }

  // Scan Markdown instead of running a global regexp over source code. Fenced
  // blocks and arbitrarily long inline-code delimiters remain byte-for-byte.
  function convertMarkdownMathToReadable(markdownText, options={}) {
    const text=String(markdownText??'');let out='',at=0;
    const code=value=>{const ticks='`'.repeat(Math.max(1,...Array.from(value.matchAll(/`+/g),m=>m[0].length+1)));return ticks+(value.startsWith('`')?' ':'')+value+(value.endsWith('`')?' ':'')+ticks;};
    const emit=(source,display,indent='')=>{
      const ast=parseMathToAst(source),last=ast.body[ast.body.length-1];
      const note=display&&last?.type==='text'&&/^\s+amortized\s*$/i.test(last.value)?last.value.trim():'';
      const value=mathAstToText(note?{...ast,body:ast.body.slice(0,-1)}:ast);
      return display?`\n\n${indent}> `+code(value)+(note?' *('+note+')*':'')+'\n\n':code(value);
    };
    while(at<text.length){
      if(at===0||text[at-1]==='\n'){
        const fence=text.slice(at).match(/^ {0,3}(`{3,}|~{3,})[^\n]*(?:\n|$)/);
        if(fence){const start=at;at+=fence[0].length;const end=new RegExp('^ {0,3}'+fence[1][0]+'{'+fence[1].length+',}[ \\t]*(?:\\n|$)','m').exec(text.slice(at));at=end?at+end.index+end[0].length:text.length;out+=text.slice(start,at);continue;}
      }
      if(text[at]==='`'){
        const ticks=text.slice(at).match(/^`+/)[0];let end=text.indexOf(ticks,at+ticks.length);
        while(end>=0&&(text[end-1]==='`'||text[end+ticks.length]==='`'))end=text.indexOf(ticks,end+ticks.length);
        if(end>=0){out+=text.slice(at,end+ticks.length);at=end+ticks.length;continue;}
      }
      const open=text.startsWith('$$',at)?'$$':text.startsWith('\\[',at)?'\\[':text.startsWith('\\(',at)?'\\(':text[at]==='$'&&text[at-1]!=='\\'?'$':null;
      if(open){const close=open==='\\['?'\\]':open==='\\('?'\\)':open;let end=text.indexOf(close,at+open.length);
        while(end>=0&&text[end-1]==='\\'&&close[0]!=='\\')end=text.indexOf(close,end+close.length);
        if(end>=0){const inner=text.slice(at+open.length,end),display=open==='$$'||open==='\\[';
          if(display||open==='\\('||(!inner.includes('\n')&&isMathContent(inner))){
            const nlIdx=out.lastIndexOf('\n');const linePrefix=nlIdx>=0?out.slice(nlIdx+1):out;
            const indent=display&&/^[ \t]+$/.test(linePrefix)?linePrefix:'';
            const rendered=emit(inner,display,indent);at=end+close.length;
            if(display){
              if(indent)out=(nlIdx>=0?out.slice(0,nlIdx+1):'').replace(/\n*$/,'')+rendered;
              else out=out.replace(/\n*$/,'')+rendered;
              while(text[at]==='\n')at++;
            } else out+=rendered;
            continue;
          }
        }
      }
      if(text[at]==='\\'&&at+1<text.length){out+=text.slice(at,at+2);at+=2;}else out+=text[at++];
    }
    return out;
  }

  function isMathContent(inner) {
    if (!inner || typeof inner !== 'string') return false;
    const t = inner.trim();
    if (!t) return false;
    // Plain currency numbers without math
    if (/^\d+(?:,\d{3})*(?:\.\d+)?$/.test(t)) return false;
    // LaTeX backslash macros
    if (/\\/.test(t)) return true;
    // Math relations, equality or operators
    if (/[=<>≤≥≠≈±×÷+\-*\/^]/.test(t)) return true;
    // Asymptotic complexity notation like O(1), O(n), T(n), \Omega(n)
    if (/^(?:[OTΘΩo]\([^\)]+\)|[a-zA-Z](?:_[a-zA-Z0-9]+)?)$/.test(t)) return true;
    // Multipliers like 1.125x, 2.0x, 1.125\times
    if (/^\d+(?:\.\d+)?\s*(?:[x×]|\\times)$/i.test(t)) return true;
    return false;
  }

  function wrapInlineCodeSegment(value) {
    const str = String(value ?? '');
    if (!str.includes('`')) return '`' + str + '`';
    const maxTicks = Math.max(1, ...Array.from(str.matchAll(/`+/g), (m) => m[0].length));
    const fence = '`'.repeat(maxTicks + 1);
    const pad = str.startsWith('`') || str.endsWith('`') ? ' ' : '';
    return fence + pad + str + pad + fence;
  }

  function splitUnbrokenCodeTokenWithWbr(token, maxChunk = 22) {
    const str = String(token ?? '');
    if (str.length <= 26) return [wrapInlineCodeSegment(str)];

    // Split along structural delimiters and camelCase boundaries so each chunk renders ~12..22 chars.
    const rawParts = str
      .split(/(?<=[/\\_.\-:(),|])|(?=[A-Z][a-z])/g)
      .filter(Boolean);

    const chunks = [];
    let current = '';
    const flushCurrent = () => {
      if (current) {
        chunks.push(current);
        current = '';
      }
    };

    for (const part of rawParts) {
      if (current && current.length + part.length > maxChunk) {
        flushCurrent();
      }
      if (part.length > 26) {
        flushCurrent();
        for (let offset = 0; offset < part.length; offset += 20) {
          chunks.push(part.slice(offset, offset + 20));
        }
      } else {
        current += part;
      }
    }
    flushCurrent();

    if (chunks.length <= 1) {
      return [wrapInlineCodeSegment(str)];
    }
    return chunks.map((chunk) => wrapInlineCodeSegment(chunk));
  }

  function splitInlineCodeSpanForPrintFit(codeContent, options = {}) {
    const raw = String(codeContent ?? '');
    const allowWbr = options.allowWbr === true;
    const hasWhitespace = /\s/.test(raw);
    if (raw.length <= 22 && !(allowWbr && raw.length > 26 && !hasWhitespace)) {
      return wrapInlineCodeSegment(raw);
    }

    if (!hasWhitespace) {
      if (allowWbr && raw.length > 26) {
        return splitUnbrokenCodeTokenWithWbr(raw).join('<wbr>');
      }
      return wrapInlineCodeSegment(raw);
    }

    const tokens = [];
    let current = '';
    let inSingleQuote = false;
    let inDoubleQuote = false;

    for (let i = 0; i < raw.length; i += 1) {
      const ch = raw[i];
      if (ch === "'" && !inDoubleQuote && raw[i - 1] !== '\\') {
        inSingleQuote = !inSingleQuote;
        current += ch;
      } else if (ch === '"' && !inSingleQuote && raw[i - 1] !== '\\') {
        inDoubleQuote = !inDoubleQuote;
        current += ch;
      } else if (/\s/.test(ch)) {
        const quotedSpan = inSingleQuote || inDoubleQuote;
        // Preserve short quoted arguments together, but break inside very long strings (> 24 chars).
        if (!quotedSpan || current.length > 24) {
          if (current.trim()) tokens.push(current.trim());
          current = '';
          while (i + 1 < raw.length && /\s/.test(raw[i + 1])) i += 1;
        } else {
          current += ' ';
          while (i + 1 < raw.length && /\s/.test(raw[i + 1])) i += 1;
        }
      } else {
        current += ch;
      }
    }
    if (current.trim()) tokens.push(current.trim());

    if (tokens.length <= 1) {
      if (allowWbr && raw.length > 26) {
        return splitUnbrokenCodeTokenWithWbr(raw).join('<wbr>');
      }
      return wrapInlineCodeSegment(raw);
    }

    const segments = [];
    let packed = '';
    for (const token of tokens) {
      if (allowWbr && token.length > 26) {
        if (packed) {
          segments.push(wrapInlineCodeSegment(packed));
          packed = '';
        }
        segments.push(splitUnbrokenCodeTokenWithWbr(token).join('<wbr>'));
        continue;
      }
      if (!packed) {
        packed = token;
      } else if (packed.length + 1 + token.length <= 22) {
        packed += ' ' + token;
      } else {
        segments.push(wrapInlineCodeSegment(packed));
        packed = token;
      }
    }
    if (packed) {
      segments.push(wrapInlineCodeSegment(packed));
    }

    return segments.length ? segments.join(' ') : wrapInlineCodeSegment(raw);
  }

  function replaceInlineCodeSpans(text, replacer) {
    let out = '';
    let i = 0;
    while (i < text.length) {
      if (text[i] === '\\' && i + 1 < text.length) {
        out += text.slice(i, i + 2);
        i += 2;
        continue;
      }
      if (text[i] === '`') {
        let len = 1;
        while (text[i + len] === '`') len += 1;
        const delimiter = text.slice(i, i + len);
        let close = text.indexOf(delimiter, i + len);
        while (close >= 0 && (text[close - 1] === '`' || text[close + len] === '`')) {
          close = text.indexOf(delimiter, close + len);
        }
        if (close >= i + len) {
          const inner = text.slice(i + len, close);
          if (!inner.includes('\n')) {
            out += replacer(inner);
            i = close + len;
            continue;
          }
        }
        out += delimiter;
        i += len;
        continue;
      }
      out += text[i++];
    }
    return out;
  }

  function normalizeTableCellForPrintFit(cellText, options = {}) {
    let text = String(cellText ?? '');
    if (!text) return '';

    // 1. Stack comma-separated inline code lists inside table cells.
    // Path/long lists stack one per line; short code/badge IDs pack into compact ~24ch rows.
    text = text.replace(/(`[^`\n]+`)(?:\s*,\s*(`[^`\n]+`))+/g, (match) => {
      const chips = match.match(/`[^`\n]+`/g) || [];
      if (chips.length < 2) return match;
      const hasPaths = chips.some((c) => /[\\/.]/.test(c) || c.length > 18);
      if (hasPaths && match.length > 28) {
        return chips.join('<br>');
      }
      if (!hasPaths && chips.length >= 4 && match.length > 26) {
        const lines = [];
        let line = '';
        for (let idx = 0; idx < chips.length; idx += 1) {
          const item = idx < chips.length - 1 ? chips[idx] + ',' : chips[idx];
          if (!line) {
            line = item;
          } else if (line.length + 1 + item.length <= 24) {
            line += ' ' + item;
          } else {
            lines.push(line);
            line = item;
          }
        }
        if (line) lines.push(line);
        return lines.join('<br>');
      }
      return match;
    });

    // 2. Stack plain comma-separated file paths or routes without backticks
    text = text.replace(/(?:^|\b)([a-zA-Z0-9_\-./\\[\]]+(?:page|route|service|snippet|test|component|Wizard|triage|store|sync|config|\.[a-z]{2,4}))(?:\s*,\s*([a-zA-Z0-9_\-./\\[\]]+(?:\.[a-z]{2,4}|\b)))+/g, (match) => {
      if (match.length > 26 && match.includes(',')) {
        return match.split(/\s*,\s*/).join('<br>');
      }
      return match;
    });

    // 3. Split long inline code spans into wrappable code chips (+ <wbr> breaks for >26ch unbroken tokens)
    text = replaceInlineCodeSpans(text, (inner) => splitInlineCodeSpanForPrintFit(inner, options));

    return text;
  }

  return Object.freeze({
    schemaVersion: 'ContentFidelityBoundaryV1',
    fidelityModes: Object.freeze(['lossless_text', 'lossless_code', 'lossless_table', 'rendered_citation', 'trusted_metadata_label', 'explicit_user_cleanup']),
    verbatimContentText,
    presentationMetadataLabel,
    typedCitationToDisplay,
    safeUiLabel,
    semanticHashText,
    semanticHashTable,
    normalizationRecords,
    extractBalancedBraces,
    parseMathToAst,
    mathAstToText,
    compileLatexToReadableUnicode,
    convertMarkdownMathToReadable,
    normalizeTableCellForPrintFit,
    isMathContent,
    LATEX_COMMAND_MAP,
    MATHCAL_MAP,
    MATHBB_MAP,
    SUPERSCRIPTS,
    SUBSCRIPTS,
    VULGAR_FRACTIONS
  });
});
