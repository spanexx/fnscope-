import http from 'node:http';

const PORT = Number(process.env.MOCK_PORT || 4399);
let config = {
  watcherContinueBudget: 0,
  watcherDelayMs: 250,
  watcherAutoDelayMs: 3500,
  slowStopDelayMs: 4000,
  takeoverDelayMs: 400,
  defaultDelayMs: 400,
  calls: [],
};

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const lastUser = (messages) => {
  for (let i = messages.length - 1; i >= 0; i -= 1) {
    if (messages[i]?.role === 'user') return String(messages[i].content || '');
  }
  return '';
};
const systemText = (messages) =>
  String(messages.find((message) => message?.role === 'system')?.content || '');

function replyFor(body) {
  const messages = Array.isArray(body.messages) ? body.messages : [];
  const system = systemText(messages);
  const user = lastUser(messages);
  if (system.includes('Watch supervisor role')) {
    if (config.watcherContinueBudget > 0) {
      config.watcherContinueBudget -= 1;
      return {
        delay: config.watcherDelayMs,
        text: JSON.stringify({
          verdict: 'continue',
          rationale: 'Mock watcher says the goal still has work.',
          nextPrompt: 'Watcher auto continue slow',
          findings: [],
        }),
      };
    }
    return {
      delay: config.watcherDelayMs,
      text: JSON.stringify({
        verdict: 'complete',
        rationale: 'Mock watcher says the goal is complete.',
        findings: [],
      }),
    };
  }
  if (system.includes('Watcher chat role')) {
    return { delay: 250, text: 'Mock watcher chat reply.' };
  }
  if (user.includes('SLOW_STOP')) {
    return { delay: config.slowStopDelayMs, text: 'SLOW_STOP completed.' };
  }
  if (user.includes('Watcher auto continue slow')) {
    return { delay: config.watcherAutoDelayMs, text: 'Watcher auto continued.' };
  }
  if (user.includes('human takeover')) {
    return { delay: config.takeoverDelayMs, text: 'Human takeover completed.' };
  }
  return { delay: config.defaultDelayMs, text: 'Mock assistant reply.' };
}

function writeJson(res, status, value) {
  const raw = JSON.stringify(value);
  res.writeHead(status, {
    'content-type': 'application/json',
    'content-length': Buffer.byteLength(raw),
    'access-control-allow-origin': '*',
  });
  res.end(raw);
}

async function readBody(req) {
  const chunks = [];
  for await (const chunk of req) chunks.push(chunk);
  return Buffer.concat(chunks).toString('utf8');
}

const server = http.createServer(async (req, res) => {
  if (req.method === 'OPTIONS') {
    res.writeHead(204, {
      'access-control-allow-origin': '*',
      'access-control-allow-methods': 'GET, POST, OPTIONS',
      'access-control-allow-headers': 'content-type, authorization',
    });
    res.end();
    return;
  }
  if (req.method === 'GET' && req.url === '/health') {
    writeJson(res, 200, { ok: true, port: PORT, config });
    return;
  }
  if (req.method === 'POST' && req.url === '/control') {
    let patch;
    try {
      patch = JSON.parse(await readBody(req));
    } catch {
      writeJson(res, 400, { error: 'bad json' });
      return;
    }
    for (const key of [
      'watcherContinueBudget',
      'watcherDelayMs',
      'watcherAutoDelayMs',
      'slowStopDelayMs',
      'takeoverDelayMs',
      'defaultDelayMs',
    ]) {
      if (typeof patch[key] === 'number' && Number.isFinite(patch[key])) {
        config[key] = Math.max(0, Math.trunc(patch[key]));
      }
    }
    if (patch.resetCalls) config.calls = [];
    writeJson(res, 200, { ok: true, config });
    return;
  }
  if (req.method === 'POST' && req.url === '/v1/chat/completions') {
    let body;
    try {
      body = JSON.parse(await readBody(req));
    } catch {
      writeJson(res, 400, { error: 'bad json' });
      return;
    }
    const messages = Array.isArray(body.messages) ? body.messages : [];
    config.calls.push({
      system: systemText(messages).slice(0, 200),
      user: lastUser(messages).slice(0, 200),
    });
    const reply = replyFor(body);
    await sleep(reply.delay);
    if (body.stream) {
      res.writeHead(200, {
        'content-type': 'text/event-stream',
        'cache-control': 'no-cache',
        connection: 'keep-alive',
      });
      const frame = (value) => res.write(`data: ${JSON.stringify(value)}\n\n`);
      frame({ choices: [{ delta: { content: reply.text } }] });
      frame({ choices: [{ delta: {}, finish_reason: 'stop' }] });
      frame({
        choices: [],
        usage: { prompt_tokens: 10, completion_tokens: 5, total_tokens: 15 },
      });
      res.write('data: [DONE]\n\n');
      res.end();
      return;
    }
    writeJson(res, 200, {
      model: body.model || 'mock-model',
      choices: [{ message: { role: 'assistant', content: reply.text }, finish_reason: 'stop' }],
      usage: { prompt_tokens: 10, completion_tokens: 5, total_tokens: 15 },
    });
    return;
  }
  writeJson(res, 404, { error: 'not found' });
});

server.listen(PORT, '127.0.0.1', () => {
  console.log(`mock llm on http://127.0.0.1:${PORT}/v1`);
});
