import { mkdtempSync, readFileSync, existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import {
  clearCredentials,
  decryptSecrets,
  encryptSecrets,
  readCredentials,
  writeCredentials,
  type SecretsFile,
} from './secrets.js';

describe('secrets encrypt/decrypt', () => {
  it('roundtrips plaintext providers', async () => {
    const secrets: SecretsFile = {
      providers: {
        openai_compatible: { api_key: 'sk-test-123' },
      },
    };
    const envelope = await encryptSecrets('test-passphrase', secrets);
    expect(envelope.version).toBe(1);
    expect(envelope.kdf).toBe('argon2id');
    expect(envelope.salt).toBeTruthy();
    expect(envelope.nonce).toBeTruthy();
    expect(envelope.ciphertext).toBeTruthy();

    const loaded = await decryptSecrets('test-passphrase', envelope);
    expect(loaded.providers.openai_compatible?.api_key).toBe('sk-test-123');
  });

  it('rejects wrong passphrase', async () => {
    const envelope = await encryptSecrets('correct', {
      providers: { openai_compatible: { api_key: 'sk' } },
    });
    await expect(decryptSecrets('wrong', envelope)).rejects.toThrow(/decrypt failed/);
  });

  it('writes and reads credentials.enc file', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'xujing-secrets-'));
    const file = join(dir, 'credentials.enc');
    await writeCredentials(
      'pass',
      { providers: { openai_compatible: { api_key: 'sk-file' } } },
      file,
    );
    expect(existsSync(file)).toBe(true);
    const raw = JSON.parse(readFileSync(file, 'utf8')) as {
      version: number;
      kdf: string;
    };
    expect(raw.version).toBe(1);
    expect(raw.kdf).toBe('argon2id');

    const loaded = await readCredentials('pass', file);
    expect(loaded.providers.openai_compatible?.api_key).toBe('sk-file');

    expect(clearCredentials(file)).toBe(true);
    expect(existsSync(file)).toBe(false);
  });
});
