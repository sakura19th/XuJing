import fs from 'node:fs';
import path from 'node:path';
import nunjucks from 'nunjucks';
import { defaultConfigDir, defaultTemplatesDir, findMonorepoRoot } from './paths.js';

export interface TemplateEngine {
  readonly templatesDir: string;
  readonly configDir: string;
  readonly root: string;
  render(name: string, ctx?: Record<string, unknown>): string;
  loadAgentConfig(id: string): Record<string, unknown>;
  loadJsonConfig(filename: string): unknown;
}

export interface CreateTemplateEngineOptions {
  templatesDir?: string;
  configDir?: string;
  root?: string;
}

/**
 * Create a Nunjucks (Jinja-compatible) template engine rooted at the monorepo
 * `templates/` directory. Also exposes helpers to load JSON under `config/`.
 */
export function createTemplateEngine(
  templatesDirOrOpts?: string | CreateTemplateEngineOptions,
): TemplateEngine {
  const opts: CreateTemplateEngineOptions =
    typeof templatesDirOrOpts === 'string'
      ? { templatesDir: templatesDirOrOpts }
      : (templatesDirOrOpts ?? {});

  const root = opts.root ?? findMonorepoRoot();
  const templatesDir = opts.templatesDir ?? defaultTemplatesDir(root);
  const configDir = opts.configDir ?? defaultConfigDir(root);

  const env = nunjucks.configure(templatesDir, {
    autoescape: false,
    throwOnUndefined: false,
    trimBlocks: true,
    lstripBlocks: true,
  });

  function render(name: string, ctx: Record<string, unknown> = {}): string {
    const templateName = name.endsWith('.jinja') ? name : `${name}.jinja`;
    return env.render(templateName, ctx);
  }

  function loadJsonConfig(filename: string): unknown {
    const file = filename.endsWith('.json') ? filename : `${filename}.json`;
    const full = path.join(configDir, file);
    const raw = fs.readFileSync(full, 'utf8');
    return JSON.parse(raw) as unknown;
  }

  function loadAgentConfig(id: string): Record<string, unknown> {
    const candidates = [
      `${id}.json`,
      id.endsWith('_agent') ? `${id}.json` : `${id}_agent.json`,
      id.endsWith('.json') ? id : null,
    ].filter((c): c is string => Boolean(c));

    const seen = new Set<string>();
    for (const file of candidates) {
      if (seen.has(file)) continue;
      seen.add(file);
      const full = path.join(configDir, file);
      if (fs.existsSync(full)) {
        const data = JSON.parse(fs.readFileSync(full, 'utf8')) as unknown;
        if (data && typeof data === 'object' && !Array.isArray(data)) {
          return data as Record<string, unknown>;
        }
        throw new Error(`Agent config ${file} is not a JSON object`);
      }
    }
    throw new Error(`Agent config not found for id="${id}" under ${configDir}`);
  }

  return {
    templatesDir,
    configDir,
    root,
    render,
    loadAgentConfig,
    loadJsonConfig,
  };
}

/** Convenience: load an agent config using the default monorepo `config/` dir. */
export function loadAgentConfig(id: string): Record<string, unknown> {
  return createTemplateEngine().loadAgentConfig(id);
}

/** Convenience: load a JSON file from the default monorepo `config/` dir. */
export function loadJsonConfig(filename: string): unknown {
  return createTemplateEngine().loadJsonConfig(filename);
}
