/**
 * Encrypted credentials compatible with Rust `~/.xujing/credentials.enc`
 * (Argon2id → 32-byte key + AES-256-GCM).
 */
import argon2 from 'argon2';
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { xujingHome } from './auth.js';
import { readLlmToml } from './settings/llm-toml.js';

const SALT_LEN = 16;
const NONCE_LEN = 12;
const KEY_LEN = 32;
const TAG_LEN = 16;
const VERSION = 1;

/** Match Rust: Params::new(19_456, 2, 1, Some(32)) */
const ARGON2_OPTS = {
  type: argon2.argon2id,
  memoryCost: 19_456,
  timeCost: 2,
  parallelism: 1,
  hashLength: KEY_LEN,
  version: 0x13,
} as const;

export interface ProviderSecret {
  api_key: string;
}

export interface SecretsFile {
  providers: Record<string, ProviderSecret>;
}

export interface CredentialsEnvelope {
  version: number;
  kdf: string;
  salt: string;
  nonce: string;
  ciphertext: string;
}

export function credentialsPath(home: string = xujingHome()): string {
  return path.join(home, 'credentials.enc');
}

export async function deriveKey(
  passphrase: string,
  salt: Buffer,
): Promise<Buffer> {
  const key = await argon2.hash(passphrase, {
    ...ARGON2_OPTS,
    salt,
    raw: true,
  });
  return Buffer.isBuffer(key) ? key : Buffer.from(key);
}

export async function encryptSecrets(
  passphrase: string,
  secrets: SecretsFile,
): Promise<CredentialsEnvelope> {
  const plaintext = Buffer.from(JSON.stringify(secrets), 'utf8');
  const salt = crypto.randomBytes(SALT_LEN);
  const nonce = crypto.randomBytes(NONCE_LEN);
  const key = await deriveKey(passphrase, salt);
  const cipher = crypto.createCipheriv('aes-256-gcm', key, nonce);
  const encrypted = Buffer.concat([cipher.update(plaintext), cipher.final()]);
  const tag = cipher.getAuthTag();
  const ciphertext = Buffer.concat([encrypted, tag]);
  return {
    version: VERSION,
    kdf: 'argon2id',
    salt: salt.toString('base64'),
    nonce: nonce.toString('base64'),
    ciphertext: ciphertext.toString('base64'),
  };
}

export async function decryptSecrets(
  passphrase: string,
  envelope: CredentialsEnvelope,
): Promise<SecretsFile> {
  if (envelope.version !== VERSION) {
    throw new Error(`unsupported credentials version: ${envelope.version}`);
  }
  if (envelope.kdf !== 'argon2id') {
    throw new Error(`unsupported kdf: ${envelope.kdf}`);
  }
  const salt = Buffer.from(envelope.salt, 'base64');
  const nonce = Buffer.from(envelope.nonce, 'base64');
  const ciphertext = Buffer.from(envelope.ciphertext, 'base64');
  if (salt.length !== SALT_LEN || nonce.length !== NONCE_LEN) {
    throw new Error('credentials.enc salt/nonce length invalid');
  }
  if (ciphertext.length < TAG_LEN) {
    throw new Error('credentials.enc ciphertext too short');
  }
  const key = await deriveKey(passphrase, salt);
  const data = ciphertext.subarray(0, ciphertext.length - TAG_LEN);
  const tag = ciphertext.subarray(ciphertext.length - TAG_LEN);
  const decipher = crypto.createDecipheriv('aes-256-gcm', key, nonce);
  decipher.setAuthTag(tag);
  let plaintext: Buffer;
  try {
    plaintext = Buffer.concat([decipher.update(data), decipher.final()]);
  } catch {
    throw new Error('decrypt failed: wrong passphrase or corrupt file');
  }
  const parsed = JSON.parse(plaintext.toString('utf8')) as SecretsFile;
  return {
    providers: parsed.providers ?? {},
  };
}

export async function writeCredentials(
  passphrase: string,
  secrets: SecretsFile,
  filePath: string = credentialsPath(),
): Promise<void> {
  fs.mkdirSync(path.dirname(filePath), { recursive: true });
  const envelope = await encryptSecrets(passphrase, secrets);
  fs.writeFileSync(filePath, JSON.stringify(envelope, null, 2));
}

export async function readCredentials(
  passphrase: string,
  filePath: string = credentialsPath(),
): Promise<SecretsFile> {
  if (!fs.existsSync(filePath)) {
    return { providers: {} };
  }
  const raw = fs.readFileSync(filePath, 'utf8');
  const envelope = JSON.parse(raw) as CredentialsEnvelope;
  return decryptSecrets(passphrase, envelope);
}

export function clearCredentials(filePath: string = credentialsPath()): boolean {
  if (!fs.existsSync(filePath)) return false;
  fs.unlinkSync(filePath);
  return true;
}

export function maskApiKey(key: string): string {
  if (!key) return '';
  if (key.length <= 4) return '****';
  return `${key.slice(0, 2)}…${key.slice(-2)}`;
}

export function maskSecrets(secrets: SecretsFile): SecretsFile {
  const providers: Record<string, ProviderSecret> = {};
  for (const [name, p] of Object.entries(secrets.providers)) {
    providers[name] = { api_key: maskApiKey(p.api_key) };
  }
  return { providers };
}

/**
 * Resolve API key: env → llm.toml profile → credentials.enc (optional passphrase).
 */
export async function resolveApiKey(opts?: {
  provider?: string;
  passphrase?: string;
  credentialsFile?: string;
  llmTomlPath?: string;
}): Promise<string | undefined> {
  const fromX = process.env.XUJING_API_KEY?.trim();
  if (fromX) return fromX;
  const fromO = process.env.OPENAI_API_KEY?.trim();
  if (fromO) return fromO;

  const cfg = readLlmToml(opts?.llmTomlPath);
  const profileName = opts?.provider ?? cfg.default;
  const profile = cfg.profiles[profileName];
  if (profile?.api_key?.trim()) return profile.api_key.trim();

  // Fall back to any profile with a non-empty key
  for (const p of Object.values(cfg.profiles)) {
    if (p.api_key?.trim()) return p.api_key.trim();
  }

  const encPath = opts?.credentialsFile ?? credentialsPath();
  if (!fs.existsSync(encPath)) return undefined;

  const pass =
    opts?.passphrase?.trim() ||
    process.env.XUJING_SECRETS_KEY?.trim() ||
    '';
  if (!pass) return undefined;

  const secrets = await readCredentials(pass, encPath);
  const provider = opts?.provider ?? 'openai_compatible';
  const fromEnc = secrets.providers[provider]?.api_key?.trim();
  if (fromEnc) return fromEnc;
  // Prefer openai_compatible, else first non-empty
  const oc = secrets.providers.openai_compatible?.api_key?.trim();
  if (oc) return oc;
  for (const p of Object.values(secrets.providers)) {
    if (p.api_key?.trim()) return p.api_key.trim();
  }
  return undefined;
}

/** Upsert one provider key into credentials.enc. */
export async function upsertProviderKey(opts: {
  passphrase: string;
  apiKey: string;
  provider?: string;
  filePath?: string;
}): Promise<SecretsFile> {
  const provider = opts.provider ?? 'openai_compatible';
  const filePath = opts.filePath ?? credentialsPath();
  let secrets: SecretsFile = { providers: {} };
  if (fs.existsSync(filePath)) {
    try {
      secrets = await readCredentials(opts.passphrase, filePath);
    } catch {
      secrets = { providers: {} };
    }
  }
  secrets.providers[provider] = { api_key: opts.apiKey };
  await writeCredentials(opts.passphrase, secrets, filePath);
  return secrets;
}
