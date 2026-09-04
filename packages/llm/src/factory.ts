import { OpenAICompatibleProvider } from './openai-compatible.js';
import type { LlmProvider } from './provider.js';
import { StubProvider } from './stub.js';
import type { LlmProviderProfile } from './types.js';
import { LlmError } from './types.js';

/**
 * Build an LlmProvider from an llm.toml-style profile.
 * Recognized providers: `stub`, `openai_compatible`.
 */
export function createProvider(profile: LlmProviderProfile): LlmProvider {
  const provider = profile.provider.trim().toLowerCase();
  if (provider === 'stub') {
    return new StubProvider();
  }
  if (provider === 'openai_compatible' || provider === 'openai') {
    const baseUrl =
      profile.base_url?.trim() || 'https://api.openai.com/v1';
    const apiKey = profile.api_key ?? '';
    if (!apiKey) {
      throw new LlmError(
        'not_configured',
        'openai_compatible profile requires api_key',
      );
    }
    return new OpenAICompatibleProvider({
      baseUrl,
      apiKey,
      model: profile.model,
      temperature: profile.temperature,
      extraBody: profile.extra_body,
    });
  }
  throw new LlmError(
    'not_configured',
    `unknown llm provider: ${profile.provider}`,
  );
}
