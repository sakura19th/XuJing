import type { ToolSpec } from '@xujing/llm';
import { toolSpec } from '@xujing/llm';
import type { ZodType } from 'zod';
import { zodToJsonSchema } from './zod-json.js';
import type { ToolDefinition } from './types.js';

export class ToolRegistry {
  private readonly tools = new Map<string, ToolDefinition>();

  register(tool: ToolDefinition): this {
    this.tools.set(tool.name, tool);
    return this;
  }

  get(name: string): ToolDefinition | undefined {
    return this.tools.get(name);
  }

  has(name: string): boolean {
    return this.tools.has(name);
  }

  list(): ToolDefinition[] {
    return [...this.tools.values()];
  }

  /** Return tools whose names are in `names` (preserves request order). */
  listFor(names: string[]): ToolDefinition[] {
    const out: ToolDefinition[] = [];
    for (const name of names) {
      const tool = this.tools.get(name);
      if (tool) out.push(tool);
    }
    return out;
  }

  toLlmToolSpecs(names?: string[]): ToolSpec[] {
    const defs = names ? this.listFor(names) : this.list();
    return defs.map((t) =>
      toolSpec(t.name, t.description, schemaToParameters(t.schema)),
    );
  }
}

function schemaToParameters(
  schema: ToolDefinition['schema'],
): Record<string, unknown> {
  if (schema && typeof schema === 'object' && 'safeParse' in schema) {
    return zodToJsonSchema(schema as ZodType);
  }
  return schema as Record<string, unknown>;
}

export function createEmptyCollabMailbox(): import('./types.js').CollabMailbox {
  return {
    agents: new Map(),
    messages: [],
  };
}
