import { z } from 'zod';
import type { AuditVerdict } from '@xujing/core';
import {
  systemMessage,
  userMessage,
  type LlmProvider,
} from '@xujing/llm';
import type { ToolDefinition } from '../types.js';

const AuditArgsSchema = z.object({
  domain: z.string().min(1),
  level: z.enum(['minimal', 'strict', 'standard']).default('minimal'),
});

export interface AuditResult {
  verdict: AuditVerdict;
  findings: Array<{
    id?: string;
    severity?: string;
    message: string;
  }>;
  domain: string;
  level: string;
}

function parseAuditJson(text: string): AuditResult | null {
  const trimmed = text.trim();
  const candidates = [trimmed];
  const fence = trimmed.match(/```(?:json)?\s*([\s\S]*?)```/);
  if (fence?.[1]) candidates.unshift(fence[1].trim());
  const brace = trimmed.match(/\{[\s\S]*\}/);
  if (brace?.[0]) candidates.push(brace[0]);

  for (const c of candidates) {
    try {
      const obj = JSON.parse(c) as Record<string, unknown>;
      const verdict = String(obj.verdict ?? obj.light ?? 'green').toLowerCase();
      if (verdict !== 'red' && verdict !== 'yellow' && verdict !== 'green') {
        continue;
      }
      const findingsRaw = obj.findings ?? obj.items ?? [];
      const findings = Array.isArray(findingsRaw)
        ? findingsRaw.map((f) => {
            if (typeof f === 'string') return { message: f };
            const rec = f as Record<string, unknown>;
            return {
              id: typeof rec.id === 'string' ? rec.id : undefined,
              severity:
                typeof rec.severity === 'string' ? rec.severity : undefined,
              message: String(rec.message ?? rec.detail ?? JSON.stringify(f)),
            };
          })
        : [];
      return {
        verdict: verdict as AuditVerdict,
        findings,
        domain: String(obj.domain ?? ''),
        level: String(obj.level ?? ''),
      };
    } catch {
      /* try next */
    }
  }
  return null;
}

async function runAuditLlm(
  provider: LlmProvider,
  model: string,
  domain: string,
  level: string,
): Promise<AuditResult> {
  if (provider.name === 'stub') {
    return {
      verdict: 'green',
      findings: [],
      domain,
      level,
    };
  }

  const schemaHint = JSON.stringify({
    type: 'object',
    properties: {
      verdict: { type: 'string', enum: ['red', 'yellow', 'green'] },
      findings: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            id: { type: 'string' },
            severity: { type: 'string' },
            message: { type: 'string' },
          },
          required: ['message'],
        },
      },
    },
    required: ['verdict', 'findings'],
  });

  const result = await provider.complete({
    model,
    messages: [
      systemMessage(
        'You are an audit helper. Reply with JSON only matching the schema.',
      ),
      userMessage(
        `Audit domain=${domain} level=${level}. Schema: ${schemaHint}`,
      ),
    ],
    extra_body: {
      response_format: {
        type: 'json_schema',
        json_schema: {
          name: 'audit_result',
          schema: JSON.parse(schemaHint),
        },
      },
    },
  });

  const parsed = parseAuditJson(result.content);
  if (parsed) {
    parsed.domain = domain;
    parsed.level = level;
    return parsed;
  }
  return {
    verdict: 'yellow',
    findings: [
      {
        message: 'Could not parse audit JSON; treated as yellow',
        severity: 'parse',
      },
    ],
    domain,
    level,
  };
}

export const auditTool: ToolDefinition = {
  name: 'audit',
  description:
    'Run a structured domain audit; returns { verdict, findings }. Stub providers always green.',
  schema: AuditArgsSchema,
  async invoke(args, ctx) {
    const parsed = AuditArgsSchema.parse(args);
    if (!ctx.provider) {
      return {
        verdict: 'green' as const,
        findings: [],
        domain: parsed.domain,
        level: parsed.level,
        note: 'no provider; default green',
      };
    }
    return runAuditLlm(
      ctx.provider,
      ctx.model ?? 'stub-model',
      parsed.domain,
      parsed.level,
    );
  },
};
