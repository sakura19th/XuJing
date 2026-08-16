// dsh-xujing: a DeepSeek Harness plugin that drives the xujing AI fiction engine.
//
// Registers:
//   - tools: xujing_status, xujing_exec, xujing_db_query, xujing_build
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
      'When driving the xujing novel engine: give explicit chapter numbers and requirements in xujing_exec messages; ' +
      'always read the generated result (xujing_exec report / xujing_db_query) and audit it against expectations and the xujing-autopilot skill rubric before continuing; ' +
      'ask the user (ask_user_question) before editing xujing config/templates/code or running xujing_build. Generation and audit run unattended.',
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
