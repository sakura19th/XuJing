export {
  createTemplateEngine,
  loadAgentConfig,
  loadJsonConfig,
  type TemplateEngine,
  type CreateTemplateEngineOptions,
} from './engine.js';

export {
  findMonorepoRoot,
  defaultTemplatesDir,
  defaultConfigDir,
} from './paths.js';

import fs from 'node:fs';
import path from 'node:path';
import { createTemplateEngine } from './engine.js';
import { defaultTemplatesDir, findMonorepoRoot } from './paths.js';

/** Resolve repo `templates/` (dev) or packaged assets. */
export function defaultTemplatesRoot(): string {
  try {
    return defaultTemplatesDir(findMonorepoRoot());
  } catch {
    return path.resolve(process.cwd(), 'templates');
  }
}

/** Load a template by stem (e.g. `extractor_writing_style_task` → .jinja/.txt/.md). */
export function loadTemplate(
  name: string,
  root: string = defaultTemplatesRoot(),
): string | null {
  const stems = [name, name.replace(/\.jinja$/, '')];
  const exts = ['.jinja', '.txt', '.md', ''];
  for (const stem of stems) {
    for (const ext of exts) {
      const p = path.join(root, `${stem}${ext}`);
      if (fs.existsSync(p) && fs.statSync(p).isFile()) {
        return fs.readFileSync(p, 'utf8');
      }
    }
  }
  return null;
}

/** Very small `{{ var }}` interpolator (not full Jinja). Prefer createTemplateEngine().render for Jinja. */
export function renderTemplate(
  source: string,
  vars: Record<string, string> = {},
): string {
  return source.replace(/\{\{\s*([a-zA-Z0-9_]+)\s*\}\}/g, (_, key: string) => {
    return vars[key] ?? '';
  });
}

/** Convenience alias matching nunjucks render by name. */
export function render(
  name: string,
  ctx: Record<string, unknown> = {},
): string {
  return createTemplateEngine().render(name, ctx);
}
