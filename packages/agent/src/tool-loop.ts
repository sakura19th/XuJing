import type { LlmProvider, ChatMessage, ToolCall } from '@xujing/llm';
import {
  ToolCallAssembler,
  assistantToolCalls,
  toolMessage,
} from '@xujing/llm';
import type { ToolRegistry } from './registry.js';
import type { ToolContext, ToolLoopEvent } from './types.js';

export interface RunToolLoopOptions {
  provider: LlmProvider;
  messages: ChatMessage[];
  tools: ToolRegistry;
  /** Tool names to expose; default = all registered. */
  toolNames?: string[];
  maxRounds?: number;
  model?: string;
  temperature?: number;
  ctx: ToolContext;
}

function parseToolArgs(raw: string): Record<string, unknown> {
  try {
    const v = JSON.parse(raw || '{}') as unknown;
    if (v && typeof v === 'object' && !Array.isArray(v)) {
      return v as Record<string, unknown>;
    }
    return { value: v };
  } catch {
    return { _raw: raw };
  }
}

async function invokeToolCall(
  call: ToolCall,
  tools: ToolRegistry,
  ctx: ToolContext,
): Promise<{ name: string; args: Record<string, unknown>; result: unknown }> {
  const name = call.function.name;
  const args = parseToolArgs(call.function.arguments);
  const tool = tools.get(name);
  if (!tool) {
    return {
      name,
      args,
      result: { error: `Unknown tool: ${name}` },
    };
  }
  try {
    const result = await tool.invoke(args, ctx);
    return { name, args, result };
  } catch (e) {
    return {
      name,
      args,
      result: { error: e instanceof Error ? e.message : String(e) },
    };
  }
}

/**
 * Stream an LLM tool loop: each round streams deltas; tool calls are invoked
 * and appended; content-only rounds yield narrative and finish.
 */
export async function* runToolLoop(
  options: RunToolLoopOptions,
): AsyncGenerator<ToolLoopEvent> {
  const {
    provider,
    tools,
    toolNames,
    maxRounds = 8,
    model = options.ctx.model ?? 'stub-model',
    temperature,
    ctx,
  } = options;

  const messages = [...options.messages];
  const llmTools = tools.toLlmToolSpecs(toolNames);
  let narrative = '';

  for (let round = 0; round < maxRounds; round++) {
    const assembler = new ToolCallAssembler();
    let content = '';

    for await (const ev of provider.stream({
      model,
      messages,
      tools: llmTools.length ? llmTools : undefined,
      temperature,
    })) {
      if (ev.type === 'content_delta') {
        content += ev.text;
        yield { type: 'content', text: ev.text };
      } else if (ev.type === 'reasoning_delta') {
        yield { type: 'reasoning', text: ev.text };
      } else if (ev.type === 'tool_call_delta') {
        assembler.push(ev);
      }
    }

    const toolCalls = assembler.finish();
    if (toolCalls.length > 0) {
      messages.push(assistantToolCalls(content, toolCalls));
      for (const call of toolCalls) {
        const invoked = await invokeToolCall(call, tools, ctx);
        yield {
          type: 'tool',
          name: invoked.name,
          args: invoked.args,
          result: invoked.result,
        };
        messages.push(
          toolMessage(
            call.id,
            invoked.name,
            typeof invoked.result === 'string'
              ? invoked.result
              : JSON.stringify(invoked.result),
          ),
        );
      }
      continue;
    }

    narrative = content;
    yield { type: 'done', narrative };
    return;
  }

  yield {
    type: 'done',
    narrative: narrative || `[tool loop exceeded maxRounds=${maxRounds}]`,
  };
}
