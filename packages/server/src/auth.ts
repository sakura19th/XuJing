import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import toml from 'toml';

export function xujingHome(): string {
  return path.join(os.homedir(), '.xujing');
}

export function resolveAuthToken(envToken?: string): string {
  if (envToken && envToken.trim()) return envToken.trim();
  const fromEnv = process.env.XUJING_TOKEN?.trim();
  if (fromEnv) return fromEnv;
  const tomlPath = path.join(xujingHome(), 'server.toml');
  if (fs.existsSync(tomlPath)) {
    try {
      const parsed = toml.parse(fs.readFileSync(tomlPath, 'utf8')) as {
        token?: string;
        auth?: { token?: string };
      };
      const t = parsed.token ?? parsed.auth?.token;
      if (t && String(t).trim()) return String(t).trim();
    } catch {
      /* ignore */
    }
  }
  return '';
}

/**
 * Auth: Bearer token from XUJING_TOKEN or ~/.xujing/server.toml.
 * If token empty and host is 127.0.0.1, allow.
 */
export function authorizeRequest(opts: {
  authorizationHeader?: string | null;
  host: string;
  configuredToken: string;
}): boolean {
  if (!opts.configuredToken) {
    const h = opts.host.replace(/:\d+$/, '');
    return h === '127.0.0.1' || h === 'localhost' || h === '::1';
  }
  const auth = opts.authorizationHeader ?? '';
  const m = /^Bearer\s+(.+)$/i.exec(auth);
  if (!m) return false;
  return m[1]!.trim() === opts.configuredToken;
}
