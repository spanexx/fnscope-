// fnscope Code Mode SDK (embedded by code_mode.rs).
//
// The script owns no authority: every call becomes one line-delimited request
// on stdout, and the host validates, authorizes and executes it through the
// same registry a direct tool call uses. Only observation data comes back.

export function createSdk() {
  let nextId = 1;
  let buffer = '';
  const pending = new Map();

  function request(name, args) {
    const id = nextId++;
    return new Promise((resolve, reject) => {
      pending.set(id, { name, resolve, reject });
      // Hold the event loop only while a response is actually expected; an
      // always-referenced stdin would keep a finished script alive forever.
      if (pending.size === 1 && typeof process.stdin.ref === 'function') process.stdin.ref();
      let line;
      try {
        const payload = { id, name, args: args === undefined ? {} : args };
        line = '\n@CALL ' + JSON.stringify(payload) + '\n';
      } catch (error) {
        pending.delete(id);
        if (pending.size === 0 && typeof process.stdin.unref === 'function') process.stdin.unref();
        reject(new Error('arguments are not JSON-serializable: ' + String(error)));
        return;
      }
      // Start on a fresh line even if user code left a partial stdout write.
      process.stdout.write(line);
    });
  }

  function settle(message) {
    const entry = pending.get(message.id);
    if (!entry) return;
    pending.delete(message.id);
    if (pending.size === 0 && typeof process.stdin.unref === 'function') process.stdin.unref();
    if (message.ok) {
      entry.resolve(message.data === undefined ? null : message.data);
      return;
    }
    const info = message.error || {};
    const error = new Error(
      info.message || info.summary || 'fnscope call failed: ' + entry.name
    );
    error.name = 'FnscopeToolError';
    error.__fnscope = true;
    error.tool = info.tool || entry.name;
    error.summary = info.summary || '';
    error.kind = info.kind || 'execution';
    error.hint = info.hint || '';
    error.data = info.data === undefined ? null : info.data;
    entry.reject(error);
  }

  process.stdin.setEncoding('utf8');
  process.stdin.on('data', (chunk) => {
    buffer += chunk;
    let index;
    while ((index = buffer.indexOf('\n')) >= 0) {
      const line = buffer.slice(0, index).trim();
      buffer = buffer.slice(index + 1);
      if (!line.startsWith('@RESP ')) continue;
      let message;
      try {
        message = JSON.parse(line.slice(6));
      } catch {
        continue;
      }
      settle(message);
    }
  });
  process.stdin.on('end', () => {
    // A closed bridge can never answer: reject instead of hanging forever.
    for (const entry of pending.values()) {
      entry.reject(new Error('the fnscope host closed the code bridge'));
    }
    pending.clear();
    if (typeof process.stdin.unref === 'function') process.stdin.unref();
  });
  // The open stdin pipe must not keep the script alive after it returns.
  if (typeof process.stdin.unref === 'function') process.stdin.unref();

  const specials = {
    call: (name, args) => request(String(name), args),
    describe: (name) => request('__describe', { name: String(name) }),
    list: () => request('__list', {}),
    // Bounded user output: the host captures it as ordinary stdout.
    log: (value) => {
      let text;
      try {
        text = typeof value === 'string' ? value : JSON.stringify(value);
      } catch {
        text = String(value);
      }
      process.stdout.write(String(text) + '\n');
    },
  };

  function proxy(path) {
    return new Proxy(function () {}, {
      get(_target, property) {
        if (typeof property !== 'string') return undefined;
        if (path.length === 0 && Object.prototype.hasOwnProperty.call(specials, property)) {
          return specials[property];
        }
        // `then` must stay undefined or `await fnscope.x` would recurse forever.
        if (property === 'then') return undefined;
        return proxy(path.concat(property));
      },
      apply(_target, _thisArg, argumentsList) {
        if (path.length === 0) throw new Error('name a fnscope tool before calling it');
        return request(path.join('.'), argumentsList[0]);
      },
    });
  }

  return proxy([]);
}
