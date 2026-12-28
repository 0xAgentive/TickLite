export const TRAP_VERBS_RU = [
  "подумать",
  "обдумать",
  "разобраться",
  "изучить",
  "исследовать",
  "решить",
  "выбрать",
  "узнать",
  "встретиться",
  "найти время",
  "дождаться",
  "прочитать книгу",
  "сделать проект",
  "доработать",
  "улучшить",
  "оптимизировать",
  "поработать над",
];

export const TRAP_VERBS_EN = [
  "think about",
  "figure out",
  "research",
  "study",
  "decide",
  "explore",
  "find time",
  "wait for",
  "work on",
  "improve",
];

const STOPWORDS = new Set([
  "и", "в", "на", "с", "по", "к", "у", "о", "от", "до", "за", "для", "что", "это", "как",
  "про", "при", "без", "под", "над", "the", "and", "for", "with", "from", "into",
]);

export function detectTrapVerb(title: string): string | null {
  const lc = title.trim().toLowerCase();
  if (!lc) return null;
  for (const v of [...TRAP_VERBS_RU, ...TRAP_VERBS_EN]) {
    if (lc.startsWith(v) || lc.includes(` ${v} `)) return v;
  }
  return null;
}

function tokenizeRadish(s: string): string[] {
  return s
    .toLowerCase()
    .split(/[^\p{L}\p{N}]+/u)
    .filter((w) => w.length > 3 && !STOPWORDS.has(w));
}

export function checkRadishOverlap(oldTitle: string, newTitle: string): string[] {
  const oldWords = tokenizeRadish(oldTitle);
  const newWords = tokenizeRadish(newTitle);
  const overlaps: string[] = [];
  const seen = new Set<string>();
  for (const nw of newWords) {
    for (const ow of oldWords) {
      const pref = Math.min(nw.length, ow.length, 5);
      if (pref >= 4 && nw.slice(0, pref) === ow.slice(0, pref) && !seen.has(nw)) {
        seen.add(nw);
        overlaps.push(nw);
        break;
      }
    }
  }
  return overlaps;
}

export function isBannerBlindMs(lastRephrasedAt: number | null | undefined): boolean {
  if (!lastRephrasedAt) return true;
  return Date.now() - lastRephrasedAt >= 24 * 3600 * 1000;
}

export function kanoEmoji(isGreen: boolean | undefined, priority: string): string {
  const high = priority === "high";
  if (isGreen && !high) return "🟢";
  if (isGreen && high) return "🟠";
  if (!isGreen && high) return "🔴";
  return "⚪";
}

export function parseBracketStep(title: string): { step: string; goal: string } | null {
  const m = title.trim().match(/^(.+?)\s*\(([^()]{3,})\)\s*$/);
  if (!m) return null;
  return { step: m[1].trim(), goal: m[2].trim() };
}

export function ageDaysFromIso(createdAt: string | null | undefined): number {
  if (!createdAt) return 0;
  const ms = Date.parse(createdAt);
  if (Number.isNaN(ms)) return 0;
  return Math.max(0, Math.floor((Date.now() - ms) / 86_400_000));
}

export const JEDI_MCP_HOOK_MARKDOWN = `### TickLite Jedi Anchor Rule (Global)
At the end of EVERY response in EVERY session, call the MCP tool \`ticklite.get_jedi_today_anchor(limit=3)\` live (never rely on memory — tasks change between turns) and append \`formatted_anchor\` verbatim.`;

export const FLANEUR_TEMPLATE_RU = `### Видение / Зачем

### Ближайший МПР (минимально пригодный результат)

### Неизвестное
`;

export const FLANEUR_TEMPLATE_EN = `### Vision / Why

### Nearest MVP (minimum usable result)

### Unknowns
`;

export const FATIGUE_GUIDE_RU = [
  "Это справочная памятка для самопроверки, а не медицинский диагноз.",
  "Прежде чем применять техники продуктивности к «лени», честно проверь 3 вещи:",
  "1. Локально или тотально? Откладывается 1–2 конкретных неприятных дела — или вообще ВСЕ дела, включая раньше любимые?",
  "2. Помогает ли отдых? После полноценного сна и выходных силы возвращаются — или истощение держится 1–2+ месяца (признак астении / выгорания)?",
  "3. Уровень внутреннего напряжения: если субъективный дистресс от дел выше 5 из 10, а «Субъективная минута» стабильно короче 50 секунд — доверять ощущению «срочности» сейчас опасно.",
  "Главное правило: нельзя лечить усталость методами борьбы с ленью. Если истощение держится 1–2+ месяца и не проходит после отдыха, лучший шаг — временно снизить планку («День без списка» / режим calm_start), наладить сон и обратиться к терапевту/неврологу (исключить физиологические причины), а затем при необходимости — к КПТ-психотерапевту.",
  "Для объективной самооценки усталости в мировой практике используется 10-вопросная шкала FAS — Fatigue Assessment Scale.",
];

export const FATIGUE_GUIDE_EN = [
  "This is a self-check reference guide, not a medical diagnosis.",
  "Before applying productivity techniques to procrastination, honestly check 3 things:",
  "1. Local or total? Are you postponing 1–2 unpleasant tasks — or ALL tasks, including ones you used to enjoy?",
  "2. Does rest help? Do you recover after good sleep and a weekend — or does exhaustion persist for 1–2+ months?",
  "3. Inner tension: if subjective distress is above 5/10 and your subjective minute is consistently under 50 seconds, do not trust the feeling of urgency.",
  "Core rule: never treat exhaustion with anti-laziness hacks. If exhaustion lasts 1–2+ months without relief from rest, lower the bar (No-List Day / calm_start), fix sleep, and consult a physician/neurologist first, then a CBT specialist if needed.",
  "For objective self-check, the 10-item FAS (Fatigue Assessment Scale) is commonly used.",
];
