import fs from 'node:fs';
import path from 'node:path';
import { randomUUID } from 'node:crypto';
import { openWorldDb } from '@xujing/db';

export function initProject(projectPath: string, name: string): void {
  const root = path.resolve(projectPath);
  fs.mkdirSync(root, { recursive: true });
  const xujingDir = path.join(root, '.xujing');
  fs.mkdirSync(xujingDir, { recursive: true });
  const dbPath = path.join(xujingDir, 'world.db');

  if (fs.existsSync(dbPath)) {
    console.log(
      `目录已含 ${dbPath}，视为已初始化；跳过重置（如需全新项目请换目录）。`,
    );
    return;
  }

  writeIfMissing(
    path.join(root, 'xujing.toml'),
    `[project]\nname = ${JSON.stringify(name)}\n`,
  );
  writeIfMissing(
    path.join(root, 'PROJECT.md'),
    `# ${name}\n\n本书的硬约束与目标读者在此填写。\n`,
  );
  writeIfMissing(path.join(root, 'WORLD.md'), '# 世界观\n\n地名、势力、规则等硬设定。\n');
  writeIfMissing(
    path.join(root, 'NARRATIVE.md'),
    '# 叙事约束\n\n视角、忌讳。\n',
  );
  writeIfMissing(
    path.join(root, 'style_reference.txt'),
    '【文风硬参考 · style_reference.txt】\n',
  );
  fs.mkdirSync(path.join(root, 'extractor'), { recursive: true });
  writeIfMissing(
    path.join(root, 'extractor', 'README.txt'),
    '把要学习的参考小说（.txt 或 .md）放进本目录。\n',
  );
  fs.mkdirSync(path.join(root, 'reference'), { recursive: true });

  const db = openWorldDb(dbPath);
  try {
    const id = randomUUID();
    db.prepare(
      'INSERT INTO projects (id, name, root_path) VALUES (?, ?, ?)',
    ).run(id, name, root);
    try {
      db.prepare(
        `INSERT INTO worldbuild_state (project_id, status, progress_json)
         VALUES (?, 'in_progress', '{}')`,
      ).run(id);
    } catch {
      /* table shape may differ */
    }
    fs.writeFileSync(path.join(xujingDir, 'project_id'), id);
  } finally {
    db.close();
  }

  const home = path.join(
    process.env.HOME || process.env.USERPROFILE || '',
    '.xujing',
  );
  if (home) fs.mkdirSync(home, { recursive: true });
  console.log(`已初始化项目 ${name} @ ${root}`);
}

function writeIfMissing(file: string, content: string): void {
  if (!fs.existsSync(file)) fs.writeFileSync(file, content);
}

export function unlockProject(projectPath: string): void {
  const root = path.resolve(projectPath);
  const candidates = [
    path.join(root, '.xujing', 'serve.pid'),
    path.join(
      process.env.HOME || '',
      '.xujing',
      'serve.pid',
    ),
  ];
  for (const p of candidates) {
    if (fs.existsSync(p)) {
      fs.unlinkSync(p);
      console.log(`removed ${p}`);
    }
  }
}
