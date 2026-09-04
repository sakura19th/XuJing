import fs from 'node:fs';
import path from 'node:path';
import { z } from 'zod';
import type { ToolDefinition } from '../types.js';

const ReferenceReadSchema = z.object({
  path: z.string().min(1),
});

export const referenceReadTool: ToolDefinition = {
  name: 'reference_read',
  description: 'Read a file under the project reference/ directory.',
  schema: ReferenceReadSchema,
  async invoke(args, ctx) {
    const { path: rel } = ReferenceReadSchema.parse(args);
    if (!ctx.projectRoot) {
      throw new Error('projectRoot not configured on ToolContext');
    }
    const referenceRoot = path.resolve(ctx.projectRoot, 'reference');
    const target = path.resolve(referenceRoot, rel);
    if (
      target !== referenceRoot &&
      !target.startsWith(referenceRoot + path.sep)
    ) {
      throw new Error('Path escapes reference/ directory');
    }
    if (!fs.existsSync(target) || !fs.statSync(target).isFile()) {
      throw new Error(`Reference file not found: ${rel}`);
    }
    const content = fs.readFileSync(target, 'utf8');
    return { path: rel, content, bytes: Buffer.byteLength(content, 'utf8') };
  },
};
