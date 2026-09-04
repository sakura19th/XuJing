import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

/** Walk up from `start` looking for a directory that contains both `templates/` and `config/`. */
export function findMonorepoRoot(start?: string): string {
  const starts: string[] = [];
  if (start) starts.push(path.resolve(start));
  try {
    starts.push(path.dirname(fileURLToPath(import.meta.url)));
  } catch {
    /* ignore */
  }
  starts.push(process.cwd());

  const seen = new Set<string>();
  for (const origin of starts) {
    let dir = origin;
    for (;;) {
      if (!seen.has(dir)) {
        seen.add(dir);
        const templates = path.join(dir, 'templates');
        const config = path.join(dir, 'config');
        if (fs.existsSync(templates) && fs.existsSync(config)) {
          return dir;
        }
      }
      const parent = path.dirname(dir);
      if (parent === dir) break;
      dir = parent;
    }
  }
  throw new Error(
    'Could not locate monorepo root (expected sibling templates/ and config/ directories)',
  );
}

export function defaultTemplatesDir(root?: string): string {
  return path.join(root ?? findMonorepoRoot(), 'templates');
}

export function defaultConfigDir(root?: string): string {
  return path.join(root ?? findMonorepoRoot(), 'config');
}
