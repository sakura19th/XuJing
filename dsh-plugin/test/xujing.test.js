import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import {
  pwshQuote,
  parseExecReport,
  summarizeLlmToml,
  queryWorldDb,
  listTables,
  readChapters,
  choiceToIndex,
  parseGateCard,
  buildGateAnswerJson,
  gateFilePath,
  gateAnswerPath,
  buildExecCommand,
  resolveApiUrl,
  proposalToGateCard,
} from '../lib/xujing.js';

let failures = 0;
function check(name, fn) {
  try {
    fn();
    console.log(`ok - ${name}`);
  } catch (e) {
    failures += 1;
    console.error(`FAIL - ${name}`);
    console.error(e && e.message ? e.message : e);
  }
}

check('pwshQuote escapes single quotes', () => {
  assert.equal(pwshQuote("it's"), "'it''s'");
  assert.equal(pwshQuote('plain'), "'plain'");
});

check('parseExecReport normalizes fields', () => {
  const raw = JSON.stringify({
    ok: true,
    session_id: 'sess-1',
    goal_status: 'complete',
    chapters: [{ chapter_no: 1, title: '第一章', word_count: 1200, status: 'accepted' }],
    errors: [],
    narrative_tail: '正文…',
    out_path: null,
  });
  const r = parseExecReport(raw);
  assert.equal(r.ok, true);
  assert.equal(r.chapters[0].chapterNo, 1);
  assert.equal(r.chapters[0].title, '第一章');
});

check('parseExecReport returns null on bad json', () => {
  assert.equal(parseExecReport('not json'), null);
});

check('summarizeLlmToml masks api_key', () => {
  const toml = `[llm]\ndefault = "v4p"\n[llm.profiles.v4p]\nprovider = "openai_compatible"\nmodel = "m"\nbase_url = "https://x/v1"\napi_key = "secret"\n`;
  const s = summarizeLlmToml(toml);
  assert.equal(s.default, 'v4p');
  assert.equal(s.profiles[0].name, 'v4p');
  assert.equal(s.profiles[0].model, 'm');
  assert.equal(JSON.stringify(s).includes('secret'), false);
});

check('queryWorldDb read-only select + listTables + readChapters', () => {
  const dir = mkdtempSync(join(tmpdir(), 'xujing-dsh-test-'));
  const dbPath = join(dir, 'world.db');
  const db = new DatabaseSync(dbPath);
  db.exec('CREATE TABLE chapters (chapter_no INTEGER, title TEXT, word_count INTEGER, status TEXT, body TEXT)');
  db.prepare('INSERT INTO chapters VALUES (?, ?, ?, ?, ?)').run(1, '第一章', 1200, 'accepted', '正文内容');
  db.close();

  const { columns, rows, total } = queryWorldDb(dbPath, 'SELECT * FROM chapters ORDER BY chapter_no');
  assert.deepEqual(columns, ['chapter_no', 'title', 'word_count', 'status', 'body']);
  assert.equal(total, 1);
  assert.equal(rows[0].title, '第一章');

  assert.ok(listTables(dbPath).includes('chapters'));
  const ch = readChapters(dbPath, true);
  assert.equal(ch.rows[0].body, '正文内容');

  assert.throws(() => queryWorldDb(dbPath, 'DELETE FROM chapters'), /read-only/);
  rmSync(dir, { recursive: true, force: true });
});

check('choiceToIndex maps a/b/c and digits', () => {
  assert.equal(choiceToIndex('a'), 0);
  assert.equal(choiceToIndex('B'), 1);
  assert.equal(choiceToIndex('c'), 2);
  assert.equal(choiceToIndex('0'), 0);
  assert.equal(choiceToIndex('2'), 2);
  assert.equal(choiceToIndex('x'), null);
  assert.equal(choiceToIndex(undefined), null);
});

check('parseGateCard normalizes the gate.json card', () => {
  const raw = JSON.stringify({
    gate_id: 'sess-1',
    kind: 'writeback',
    questions: [{ id: 'pending', header: '写库', question: '写吗？', options: [{ label: '是', description: '入库' }] }],
    context: { objective: '写第1章', summary: 'current_chapter=1' },
  });
  const card = parseGateCard(raw);
  assert.equal(card.gateId, 'sess-1');
  assert.equal(card.kind, 'writeback');
  assert.equal(card.questions[0].header, '写库');
  assert.equal(card.context.objective, '写第1章');
  assert.equal(parseGateCard('not json'), null);
});

check('parseGateCard preserves drive audit light in context.summary', () => {
  const raw = JSON.stringify({
    gate_id: 'sess-2',
    kind: 'drive_prose_gate',
    questions: [{ id: 'drive_prose', header: '正文门闩', question: '如何处理？', options: [{ label: '修改', description: '改正文' }, { label: '再审计', description: '再审' }, { label: '采纳', description: '入库' }] }],
    context: { objective: '写第1章', summary: 'current_chapter=1\n[drive] 第1章 stage=audit_prose 细纲=300字 正文=3096字 审计总评：黄灯\n[drive 审计要点]\n【AI味定点】\n总评：黄灯' },
  });
  const card = parseGateCard(raw);
  assert.equal(card.kind, 'drive_prose_gate');
  assert.ok(card.context.summary.includes('审计总评：黄灯'), card.context.summary);
  assert.ok(card.context.summary.includes('【AI味定点】'), card.context.summary);
});

check('buildGateAnswerJson echoes gateId and answers', () => {
  const json = buildGateAnswerJson('sess-1', [{ question_id: 'pending', choice_index: 0, note: '可以' }]);
  const parsed = JSON.parse(json);
  assert.equal(parsed.gate_id, 'sess-1');
  assert.equal(parsed.answers[0].choice_index, 0);
  assert.equal(parsed.answers[0].note, '可以');
});

check('gate file paths live under .xujing', () => {
  assert.equal(gateFilePath('C:\\proj'), join('C:\\proj', '.xujing', 'gate.json'));
  assert.equal(gateAnswerPath('C:\\proj'), join('C:\\proj', '.xujing', 'gate.answer.json'));
});

check('buildExecCommand emits --gate for dsh', () => {
  const cmd = buildExecCommand({ bin: 'xujing', project: 'P', message: '/goal 写', gate: 'dsh', out: 'O.json' });
  assert.ok(cmd.includes('--gate'));
  assert.ok(cmd.includes('dsh'));
  const auto = buildExecCommand({ bin: 'xujing', project: 'P', message: '/goal-auto 写', out: 'O.json' });
  assert.ok(!auto.includes('--gate'));
});

check('resolveApiUrl defaults to 7878', () => {
  const prev = process.env.XUJING_URL;
  delete process.env.XUJING_URL;
  try {
    assert.equal(resolveApiUrl({}), 'http://127.0.0.1:7878');
    assert.equal(resolveApiUrl({ baseUrl: 'http://127.0.0.1:9000/' }), 'http://127.0.0.1:9000');
  } finally {
    if (prev === undefined) delete process.env.XUJING_URL;
    else process.env.XUJING_URL = prev;
  }
});

check('proposalToGateCard maps approve/reject options', () => {
  const card = proposalToGateCard({ id: 'p1', status: 'pending', agent_id: 'writer' });
  assert.equal(card.gateId, 'p1');
  assert.equal(card.kind, 'proposal');
  assert.equal(card.questions[0].options[0].label.includes('批准'), true);
});

if (failures > 0) {
  console.error(`\n${failures} test(s) failed`);
  process.exit(1);
}
console.log('\nall tests passed');
