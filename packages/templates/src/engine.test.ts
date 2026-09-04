import fs from 'node:fs';
import path from 'node:path';
import { describe, expect, it } from 'vitest';
import { createTemplateEngine, findMonorepoRoot } from './index.js';

describe('@xujing/templates', () => {
  it('resolves monorepo root with templates/ and config/', () => {
    const root = findMonorepoRoot();
    expect(fs.existsSync(path.join(root, 'templates'))).toBe(true);
    expect(fs.existsSync(path.join(root, 'config'))).toBe(true);
  });

  it('renders a known template with empty/minimal context', () => {
    const root = findMonorepoRoot();
    const templatesDir = path.join(root, 'templates');
    const files = fs.readdirSync(templatesDir).filter((f) => f.endsWith('.jinja'));
    expect(files.length).toBeGreaterThan(0);

    const name = files.includes('audit_minimal_preamble.jinja')
      ? 'audit_minimal_preamble.jinja'
      : files[0]!;

    const engine = createTemplateEngine();
    const out = engine.render(name, {});
    expect(typeof out).toBe('string');
    expect(out.length).toBeGreaterThan(0);
  });

  it('loads JSON config files', () => {
    const engine = createTemplateEngine();
    const goal = engine.loadJsonConfig('goal.json') as Record<string, unknown>;
    expect(goal).toBeTruthy();
    expect(typeof goal).toBe('object');
  });
});
