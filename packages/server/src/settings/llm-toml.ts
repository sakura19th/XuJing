import fs from 'node:fs';
import path from 'node:path';
import toml from 'toml';
import type { LlmConfig, LlmProfile } from '@xujing/core';
import { xujingHome } from '../auth.js';

export function llmTomlPath(): string {
  return path.join(xujingHome(), 'llm.toml');
}

export function readLlmToml(filePath: string = llmTomlPath()): LlmConfig {
  if (!fs.existsSync(filePath)) {
    return { default: 'default', profiles: {}, routing: {} };
  }
  const raw = fs.readFileSync(filePath, 'utf8');
  const parsed = toml.parse(raw) as Record<string, unknown>;
  const llm = (parsed.llm ?? parsed) as Record<string, unknown>;
  const profilesRaw = (llm.profiles ?? {}) as Record<string, LlmProfile>;
  return {
    default: String(llm.default ?? 'default'),
    profiles: profilesRaw,
    routing: (llm.routing ?? {}) as Record<string, string>,
    http_proxy: llm.http_proxy ? String(llm.http_proxy) : undefined,
    schema_version: llm.schema_version
      ? Number(llm.schema_version)
      : undefined,
  };
}

/** Serialize LlmConfig back to a minimal TOML document. */
export function writeLlmToml(
  cfg: LlmConfig,
  filePath: string = llmTomlPath(),
): void {
  fs.mkdirSync(path.dirname(filePath), { recursive: true });
  const lines: string[] = ['[llm]', `default = ${tomlString(cfg.default)}`];
  if (cfg.http_proxy) {
    lines.push(`http_proxy = ${tomlString(cfg.http_proxy)}`);
  }
  if (cfg.schema_version != null) {
    lines.push(`schema_version = ${cfg.schema_version}`);
  }
  lines.push('');
  for (const [name, p] of Object.entries(cfg.profiles)) {
    lines.push(`[llm.profiles.${name}]`);
    lines.push(`provider = ${tomlString(p.provider)}`);
    lines.push(`model = ${tomlString(p.model)}`);
    lines.push(`base_url = ${tomlString(p.base_url)}`);
    lines.push(`api_key = ${tomlString(p.api_key)}`);
    if (p.temperature != null) lines.push(`temperature = ${p.temperature}`);
    lines.push('');
  }
  if (Object.keys(cfg.routing).length) {
    lines.push('[llm.routing]');
    for (const [k, v] of Object.entries(cfg.routing)) {
      lines.push(`${k} = ${tomlString(v)}`);
    }
    lines.push('');
  }
  fs.writeFileSync(filePath, lines.join('\n'));
}

function tomlString(s: string): string {
  return JSON.stringify(s);
}

export function maskApiKey(key: string): string {
  if (!key) return '';
  if (key.length <= 4) return '****';
  return `${key.slice(0, 2)}…${key.slice(-2)}`;
}
