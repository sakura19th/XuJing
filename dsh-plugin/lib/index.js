// dsh-xujing: a DeepSeek Harness plugin that drives the xujing AI fiction engine.
//
// Registers:
//   - tools: xujing_status, xujing_exec, xujing_db_query, xujing_build,
//            xujing_gate_read, xujing_gate_answer, xujing_gate_wait,
//            xujing_init, xujing_unlock, xujing_llm_check
//   - a system-prompt section (tool:xujing)
//   - a runtime skill (xujing-autopilot) encoding the generate→audit→loop SOP + web-novel rubric
import z from '@deepseek-ai/schemastery';

import { registerTools } from './tools.js';
import { SKILL } from './skill.js';

const name = 'xujing';

const inject = ['tools', 'systemPrompt', 'skills', 'shell'];

const Config = z.object({
  projectDir: z.string().default(''),
  xujingBin: z.string().default('xujing'),
  execTimeoutMs: z.number().default(3600000),
});

function apply(ctx, config = {}) {
  ctx.systemPrompt.section({
    name: 'tool:xujing',
    order: 110,
    text:
      'When driving the xujing novel engine: if there is no initialized project yet (missing .xujing/world.db or xujing.toml), bootstrap one with xujing_init {name, path}; ' +
      'verify the LLM endpoint with xujing_llm_check before a long run; clear a stuck run lock with xujing_unlock; ' +
      'start goals with xujing_exec {gate:"dsh", message:"/goal ..."} and drive each gate card via xujing_gate_read → xujing_db_query (inspect) → xujing_gate_answer → xujing_gate_wait, deciding like a human editor (never leave a gate unanswered); ' +
      'use xujing_exec {gate:"auto"} (/goal-auto) only as an explicit fallback. ' +
      'Drive chapters are written whole-chapter-at-once then audited once with body_audit (full); the gate card context.summary already carries the audit light (审计总评: 红/黄/绿) plus fixpoints, so decide red→revise, yellow/green→accept without chasing yellow style nits. ' +
      'always read generated results (xujing_exec / xujing_gate_wait report / xujing_db_query) and audit them against expectations and the xujing-autopilot skill rubric before continuing; ' +
      'ask the user (ask_user_question) before editing xujing config/templates/code or running xujing_build.',
  });

  ctx.skills.register({
    name: 'xujing-autopilot',
    description:
      'Drive the xujing AI fiction engine end-to-end: send instructions, inspect generated chapters in world.db, audit against expectations and modern web-novel standards, and loop (correct / adjust workflow / optimize code) until acceptable.',
    whenToUse:
      'When the user asks to write/generate/audit/iterate web-novel chapters or to operate and improve the xujing engine automatically.',
    source: 'dsh-xujing',
    content: SKILL,
  });

  registerTools(ctx, config);
}

export { name, inject, Config, apply };
