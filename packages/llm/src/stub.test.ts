import { describe, expect, it } from 'vitest';
import { createProvider } from './factory.js';
import { buildChatBody, parseSseLine } from './openai-compatible.js';
import { StubProvider } from './stub.js';
import {
  SKIP_THOUGHT_SIGNATURE,
  injectThoughtSignatures,
} from './thought-signature.js';
import {
  assistantToolCalls,
  toolMessage,
  userMessage,
  type ToolCall,
} from './types.js';

describe('StubProvider stream', () => {
  it('streams scripted narrative in chunks then finishes', async () => {
    const p = new StubProvider({
      script: [{ kind: 'content', text: '甲推开门。灯灭。' }],
    });
    const chunks: string[] = [];
    let finished = false;
    for await (const ev of p.stream({
      messages: [userMessage('写')],
      model: 'stub',
    })) {
      if (ev.type === 'content_delta') chunks.push(ev.text);
      if (ev.type === 'finished') finished = true;
    }
    expect(chunks.join('')).toBe('甲推开门。灯灭。');
    expect(chunks.length).toBeGreaterThan(1);
    expect(finished).toBe(true);
  });

  it('yields tool_calls from the scripted queue', async () => {
    const call: ToolCall = {
      id: 'c1',
      type: 'function',
      function: { name: 'db_query', arguments: '{"scope":"summary"}' },
    };
    const p = new StubProvider({
      script: [{ kind: 'tool_calls', calls: [call] }],
    });
    const events = [];
    for await (const ev of p.stream({
      messages: [userMessage('查库')],
      model: 'stub',
    })) {
      events.push(ev);
    }
    expect(events[0]).toMatchObject({
      type: 'tool_call_delta',
      name: 'db_query',
      id: 'c1',
    });
    expect(events.at(-1)).toMatchObject({
      type: 'finished',
      finish_reason: 'tool_calls',
    });
  });
});

describe('createProvider', () => {
  it('returns StubProvider for stub profile', () => {
    const p = createProvider({
      provider: 'stub',
      model: 'stub-model',
    });
    expect(p.name).toBe('stub');
  });
});

describe('thought_signature injection', () => {
  it('injects skip placeholder when signature missing', () => {
    const msgs = injectThoughtSignatures([
      userMessage('hi'),
      assistantToolCalls('', [
        {
          id: 'c1',
          type: 'function',
          function: { name: 'db_query', arguments: '{}' },
        },
      ]),
      toolMessage('c1', 'db_query', 'ok'),
    ]);
    const call = msgs[1]!.tool_calls![0]!;
    expect(call.extra_content).toEqual({
      google: { thought_signature: SKIP_THOUGHT_SIGNATURE },
    });
  });

  it('preserves extra_content.google.thought_signature in buildChatBody', () => {
    const sig = 'opaque-sig-abc';
    const body = buildChatBody(
      {
        model: 'gemini-3',
        messages: [
          assistantToolCalls('', [
            {
              id: 'c1',
              type: 'function',
              function: { name: 'f', arguments: '{}' },
              extra_content: {
                google: { thought_signature: sig },
              },
            },
          ]),
        ],
      },
      false,
    );
    const toolCalls = (
      body.messages as Array<{ tool_calls?: Array<Record<string, unknown>> }>
    )[0]!.tool_calls!;
    expect(toolCalls[0]!.extra_content).toEqual({
      google: { thought_signature: sig },
    });
  });
});

describe('parseSseLine', () => {
  it('parses content and tool_call deltas with thought_signature', () => {
    const line = `data: ${JSON.stringify({
      choices: [
        {
          delta: {
            content: 'Hi',
            tool_calls: [
              {
                index: 0,
                id: 'c1',
                extra_content: { google: { thought_signature: 'sig' } },
                function: { name: 'f', arguments: '{}' },
              },
            ],
          },
        },
      ],
    })}`;
    const events = parseSseLine(line);
    expect(events).toContainEqual({ type: 'content_delta', text: 'Hi' });
    expect(events).toContainEqual(
      expect.objectContaining({
        type: 'tool_call_delta',
        id: 'c1',
        name: 'f',
        thought_signature: 'sig',
      }),
    );
  });

  it('handles [DONE]', () => {
    expect(parseSseLine('data: [DONE]')).toEqual([
      { type: 'finished', finish_reason: null },
    ]);
  });
});
