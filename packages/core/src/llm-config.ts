/**
 * Types matching ~/.xujing/llm.toml (`[llm]` + `[llm.profiles.*]`).
 */

export interface LlmProfile {
  provider: string;
  model: string;
  base_url: string;
  api_key: string;
  temperature?: number;
  /** Vendor extension fields merged into Chat Completions body. */
  extra_body?: Record<string, unknown>;
}

export interface LlmConfig {
  /** Active profile name. */
  default: string;
  profiles: Record<string, LlmProfile>;
  /** Purpose → profile name; empty string follows `default`. */
  routing: Record<string, string>;
  /** Optional HTTP/SOCKS proxy for LLM API only. */
  http_proxy?: string;
  schema_version?: number;
}
