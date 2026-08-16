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

if (failures > 0) {
  console.error(`\n${failures} test(s) failed`);
  process.exit(1);
}
console.log('\nall tests passed');
