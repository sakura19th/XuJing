// dsh-xujing: DeepSeek Harness plugin driving 虚静 via HTTP API (xujing serve).
//
// Registers:
//   - tools: xujing_status, xujing_exec, xujing_db_query, xujing_build,
//            xujing_gate_read, xujing_gate_answer, xujing_gate_wait,
//            xujing_init, xujing_unlock, xujing_llm_check
//   - a system-prompt section (tool:xujing)
//   - a runtime skill (xujing-autopilot)
import z from '@deepseek-ai/schemastery';

import { registerTools } from './tools.js';
import { SKILL } from './skill.js';

const name = 'xujing';

const inject = ['tools', 'systemPrompt', 'skills', 'shell'];

const Config = z.object({
  projectDir: z.string().default(''),
  xujingBin: z.string().default('xujing'),
  /** HTTP base URL; env XUJING_URL overrides. Default http://127.0.0.1:7878 */
  baseUrl: z.string().default(''),
  token: z.string().default(''),
  preferCli: z.boolean().default(false),
  httpOnly: z.boolean().default(false),
  execTimeoutMs: z.number().default(3600000),
});

function apply(ctx, config = {}) {
  ctx.systemPrompt.section({
    name: 'tool:xujing',
    order: 110,
    text:
      'When driving the xujing novel engine: ensure `xujing serve` is running (HTTP at XUJING_URL, default http://127.0.0.1:7878). ' +
      'If there is no initialized project yet (missing .xujing/world.db), bootstrap with xujing_init; ' +
      'verify LLM settings with xujing_llm_check; ' +
      'start goals with xujing_exec {gate:"dsh", message:"…"} then xujing_gate_read → xujing_db_query → xujing_gate_answer (a=approve proposal / b=reject via /api/proposals) → xujing_gate_wait; ' +
      'use xujing_exec {gate:"auto"} only as an explicit fallback (auto-approves pending proposals). ' +
      'always read generated results and audit them against the xujing-autopilot skill rubric before continuing; ' +
      'ask the user (ask_user_question) before editing xujing config/templates/code or running xujing_build.',
  });

  ctx.skills.register({
    name: 'xujing-autopilot',
    description:
      'Drive the xujing AI fiction engine end-to-end over HTTP: send instructions, inspect world.db, audit, approve proposals, loop until acceptable.',
    whenToUse:
      'When the user asks to write/generate/audit/iterate web-novel chapters or to operate and improve the xujing engine automatically.',
    source: 'dsh-xujing',
    content: SKILL,
  });

  registerTools(ctx, config);
}

export { name, inject, Config, apply };
