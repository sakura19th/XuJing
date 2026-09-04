import type { ZodType } from 'zod';
import { z } from 'zod';

/**
 * Minimal Zod → JSON Schema converter for tool parameters.
 * Covers object / string / number / boolean / array / enum / optional / default.
 */
export function zodToJsonSchema(schema: ZodType): Record<string, unknown> {
  return convert(schema);
}

function convert(schema: ZodType): Record<string, unknown> {
  const def = (schema as unknown as { _def: { typeName?: string; description?: string } })
    ._def;
  const typeName = def?.typeName ?? '';

  if (schema instanceof z.ZodObject) {
    const shape = schema.shape as Record<string, ZodType>;
    const properties: Record<string, unknown> = {};
    const required: string[] = [];
    for (const [key, value] of Object.entries(shape)) {
      properties[key] = convert(value);
      if (!isOptional(value)) required.push(key);
    }
    const out: Record<string, unknown> = {
      type: 'object',
      properties,
    };
    if (required.length) out.required = required;
    if (def.description) out.description = def.description;
    return out;
  }

  if (schema instanceof z.ZodString) {
    return withDesc({ type: 'string' }, def.description);
  }
  if (schema instanceof z.ZodNumber) {
    return withDesc({ type: 'number' }, def.description);
  }
  if (schema instanceof z.ZodBoolean) {
    return withDesc({ type: 'boolean' }, def.description);
  }
  if (schema instanceof z.ZodArray) {
    return withDesc(
      { type: 'array', items: convert(schema.element as ZodType) },
      def.description,
    );
  }
  if (schema instanceof z.ZodEnum) {
    return withDesc(
      { type: 'string', enum: [...schema.options] },
      def.description,
    );
  }
  if (schema instanceof z.ZodOptional || schema instanceof z.ZodDefault) {
    return convert(
      (schema as z.ZodOptional<ZodType> | z.ZodDefault<ZodType>)._def
        .innerType as ZodType,
    );
  }
  if (schema instanceof z.ZodNullable) {
    const inner = convert(schema._def.innerType as ZodType);
    return { anyOf: [inner, { type: 'null' }] };
  }
  if (schema instanceof z.ZodRecord) {
    return withDesc(
      { type: 'object', additionalProperties: true },
      def.description,
    );
  }
  if (schema instanceof z.ZodLiteral) {
    const v = schema._def.value;
    const t = typeof v;
    return {
      type: t === 'string' || t === 'number' || t === 'boolean' ? t : 'string',
      const: v,
    };
  }
  if (typeName === 'ZodAny' || typeName === 'ZodUnknown') {
    return {};
  }

  return { type: 'object', additionalProperties: true };
}

function isOptional(schema: ZodType): boolean {
  return (
    schema instanceof z.ZodOptional ||
    schema instanceof z.ZodDefault ||
    (schema instanceof z.ZodNullable && isOptional(schema._def.innerType as ZodType))
  );
}

function withDesc(
  obj: Record<string, unknown>,
  description?: string,
): Record<string, unknown> {
  if (description) obj.description = description;
  return obj;
}
