import { z } from 'zod';
import type { ToolDefinition } from '../types.js';

const RequestUserInputSchema = z.object({
  prompt: z.string().min(1),
  options: z.array(z.string()).optional(),
});

export const requestUserInputTool: ToolDefinition = {
  name: 'request_user_input',
  description: 'Ask the user a question (optionally with choices).',
  schema: RequestUserInputSchema,
  async invoke(args, ctx) {
    const parsed = RequestUserInputSchema.parse(args);
    if (ctx.requestUserInput) {
      const answer = await ctx.requestUserInput(parsed.prompt, parsed.options);
      return { prompt: parsed.prompt, options: parsed.options, answer };
    }
    return {
      prompt: parsed.prompt,
      options: parsed.options,
      answer: null,
      pending: true,
      note: 'No requestUserInput handler; surfacing prompt to host.',
    };
  },
};
