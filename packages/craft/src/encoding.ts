import fs from 'node:fs';
import iconv from 'iconv-lite';

/** Read text file: try utf-8, fallback GBK via iconv-lite. */
export function readTextFileAuto(filePath: string): string {
  const buf = fs.readFileSync(filePath);
  const asUtf8 = buf.toString('utf8');
  const bad = (asUtf8.match(/\uFFFD/g) ?? []).length;
  if (bad === 0 && !looksLikeMojibake(asUtf8)) {
    return asUtf8;
  }
  try {
    const gbk = iconv.decode(buf, 'gbk');
    return gbk;
  } catch {
    return asUtf8;
  }
}

function looksLikeMojibake(s: string): boolean {
  // Common GBK-as-UTF8 patterns: consecutive atypical Latin-1
  const sample = s.slice(0, 4000);
  const weird = (sample.match(/[\u00C0-\u00FF]{4,}/g) ?? []).length;
  return weird >= 2;
}

/** Rough token estimate (~chars/2 for CJK-heavy text). */
export function estimateTokens(text: string): number {
  return Math.ceil(text.length / 2);
}

/** Split text into chunks by approximate token budget. */
export function chunkByTokens(text: string, chunkTokens: number): string[] {
  if (chunkTokens <= 0) return [text];
  const maxChars = chunkTokens * 2;
  if (text.length <= maxChars) return [text];
  const parts: string[] = [];
  let i = 0;
  while (i < text.length) {
    let end = Math.min(i + maxChars, text.length);
    if (end < text.length) {
      const slice = text.slice(i, end);
      const nl = Math.max(slice.lastIndexOf('\n\n'), slice.lastIndexOf('\n'));
      if (nl > maxChars * 0.4) end = i + nl + 1;
    }
    parts.push(text.slice(i, end));
    i = end;
  }
  return parts;
}
