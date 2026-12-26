/** Incremental parser for GitLab job logs (ANSI colors, `\r`, section markers). */

export interface LogSpan {
  text: string;
  /** Space-separated CSS classes, empty for plain text. */
  className: string;
}

export interface LogLine {
  number: number;
  spans: LogSpan[];
}

interface Style {
  color: number | null;
  bold: boolean;
}

export interface LogState {
  /** Finished lines; existing entries keep their identity across appends. */
  lines: LogLine[];
  /** Line still being written, or null. */
  current: LogLine | null;
  pending: string;
  style: Style;
  nextNumber: number;
  /** Older output is missing from `lines`. */
  truncated: boolean;
}

const MAX_LINES = 10_000;

export const emptyLog = (truncated = false): LogState => ({
  lines: [],
  current: null,
  pending: '',
  style: { color: null, bold: false },
  nextNumber: 1,
  truncated,
});

// Section marker | CSI sequence | carriage return
// eslint-disable-next-line no-control-regex
const CONTROL = /section_(?:start|end):\d+:[^\r\n]*\r|\x1b\[([0-9;?]*)([A-Za-z])|\r/g;
/** Prefix added by runners with FF_TIMESTAMPS enabled. */
const TIMESTAMP = /^\d{4}-\d\d-\d\dT[\d:.]+Z [0-9a-f]{2}[OE][ +]/;

function applyColor(style: Style, params: string): Style {
  let { color, bold } = style;
  const codes = params.split(';').map(Number);
  for (let i = 0; i < codes.length; i++) {
    const code = codes[i];
    if (code === 0) {
      color = null;
      bold = false;
    } else if (code === 1) bold = true;
    else if (code === 22) bold = false;
    else if (code >= 30 && code <= 37) color = code - 30;
    else if (code >= 90 && code <= 97) color = code - 90;
    else if (code === 39) color = null;
    else if (code === 38 || code === 48) i += codes[i + 1] === 5 ? 2 : 4; // 256/RGB colors
  }
  return { color, bold };
}

function parseLine(raw: string, start: Style): { spans: LogSpan[]; style: Style; marker: boolean } {
  const text = raw.replace(TIMESTAMP, '').replace(/\r+$/, '');
  let spans: LogSpan[] = [];
  let style = start;
  let marker = false;
  let position = 0;
  const push = (part: string) => {
    if (!part) return;
    const classes = [];
    if (style.color !== null) classes.push(`ansi-${style.color}`);
    if (style.bold) classes.push('ansi-bold');
    spans.push({ text: part, className: classes.join(' ') });
  };
  for (const match of text.matchAll(CONTROL)) {
    push(text.slice(position, match.index));
    position = match.index + match[0].length;
    if (match[0].startsWith('section_')) marker = true;
    else if (match[0] === '\r') spans = []; // progress output overwrites the line
    else if (match[2] === 'm') style = applyColor(style, match[1]);
  }
  push(text.slice(position));
  return { spans, style, marker };
}

export function appendLog(state: LogState, chunk: string): LogState {
  if (!chunk) return state;
  const parts = (state.pending + chunk).split('\n');
  const pending = parts.pop() ?? '';
  let { style, nextNumber } = state;
  let lines = state.lines.slice();
  for (const part of parts) {
    const parsed = parseLine(part, style);
    style = parsed.style;
    if (parsed.marker && parsed.spans.length === 0) continue;
    lines.push({ number: nextNumber++, spans: parsed.spans });
  }
  const truncated = state.truncated || lines.length > MAX_LINES;
  if (lines.length > MAX_LINES) lines = lines.slice(-MAX_LINES);
  const tail = parseLine(pending, style);
  return {
    lines,
    current: tail.spans.length > 0 ? { number: nextNumber, spans: tail.spans } : null,
    pending,
    style,
    nextNumber,
    truncated,
  };
}
