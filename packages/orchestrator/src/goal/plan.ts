import { CAPABILITIES, type CapabilityId } from './capabilities.js';

export type GoalItemStatus = 'pending' | 'running' | 'done' | 'failed' | 'skipped';

export interface GoalChecklistItem {
  id: string;
  capability: CapabilityId | string;
  title: string;
  status: GoalItemStatus;
  chapterNo?: number;
  agent?: string;
  mode?: string;
  /** Extra notes from the brief. */
  note?: string;
}

export interface GoalPlan {
  brief: string;
  items: GoalChecklistItem[];
}

let seq = 0;
function nextId(prefix: string): string {
  seq += 1;
  return `${prefix}-${seq}-${Date.now().toString(36)}`;
}

/** Extract chapter numbers from phrases like 第3章 / 第12章. */
export function extractChapterNumbers(brief: string): number[] {
  const found = new Set<number>();
  const re = /第\s*(\d+)\s*章/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(brief)) !== null) {
    const n = Number(m[1]);
    if (Number.isFinite(n) && n > 0) found.add(n);
  }
  return [...found].sort((a, b) => a - b);
}

/**
 * Heuristic goal planner (no LLM).
 * - 设定 / world → setting
 * - 大纲 → outline
 * - 第N章 / 写 → writer.loop items
 */
export function planGoal(brief: string): GoalPlan {
  const text = brief.trim();
  const items: GoalChecklistItem[] = [];
  const lower = text.toLowerCase();

  if (/设定|world|世界观|人物卡|势力/.test(text) || lower.includes('setting')) {
    const cap = CAPABILITIES.setting;
    items.push({
      id: nextId('setting'),
      capability: 'setting',
      title: '完善设定 / 世界观',
      status: 'pending',
      agent: cap?.agent,
      mode: cap?.mode,
    });
  }

  if (/大纲|细纲|分卷|outline/.test(text) || lower.includes('outline')) {
    const cap = CAPABILITIES.outline;
    items.push({
      id: nextId('outline'),
      capability: 'outline',
      title: '生成 / 修订大纲',
      status: 'pending',
      agent: cap?.agent,
      mode: cap?.mode,
    });
  }

  const chapters = extractChapterNumbers(text);
  const wantsWrite = /写|正文|drive|writer\.loop|章节/.test(text) || chapters.length > 0;

  if (wantsWrite) {
    const cap = CAPABILITIES['writer.loop'];
    if (chapters.length === 0) {
      items.push({
        id: nextId('writer'),
        capability: 'writer.loop',
        title: '写作正文（writer.loop）',
        status: 'pending',
        agent: cap?.agent,
        mode: cap?.mode,
        note: text.slice(0, 200),
      });
    } else {
      for (const chapterNo of chapters) {
        items.push({
          id: nextId(`ch${chapterNo}`),
          capability: 'writer.loop',
          title: `第${chapterNo}章 writer.loop`,
          status: 'pending',
          chapterNo,
          agent: cap?.agent,
          mode: cap?.mode,
        });
      }
    }
  }

  if (items.length === 0) {
    items.push({
      id: nextId('dir'),
      capability: 'curator',
      title: '导演澄清目标',
      status: 'pending',
      agent: 'director',
      mode: 'default',
      note: text.slice(0, 200),
    });
  }

  return { brief: text, items };
}
