// fnscope Code Mode SDK prelude (embedded by code_mode.rs).
//
// Runs inside the native script runtime, which owns no filesystem or network
// capability of its own. The only host surface is the synchronous bridge
// function the Rust side installs; this file shapes it into an awaitable tool
// API and a typed error object.

globalThis.__fnscopeCreateSdk = function () {
  function toJson(value) {
    if (value === undefined) return '{}';
    try {
      return JSON.stringify(value);
    } catch (error) {
      throw new Error('fnscope arguments are not JSON-serializable: ' + String(error));
    }
  }

  function invoke(name, args) {
    if (typeof globalThis.__fnscope_call !== 'function') {
      throw new Error('the fnscope bridge is unavailable');
    }
    const raw = globalThis.__fnscope_call(String(name), toJson(args));
    let message;
    try {
      message = JSON.parse(String(raw));
    } catch (error) {
      throw new Error('the fnscope bridge returned an invalid response: ' + String(error));
    }
    if (message && message.ok) {
      return message.data === undefined ? null : message.data;
    }
    const info = (message && message.error) || {};
    const error = new Error(info.message || info.summary || 'fnscope call failed: ' + name);
    error.name = 'FnscopeError';
    error.__fnscope = true;
    error.tool = info.tool || String(name);
    error.summary = info.summary || '';
    error.kind = info.kind || 'execution';
    error.hint = info.hint || '';
    error.data = info.data === undefined ? null : info.data;
    throw error;
  }

  // The bridge resolves synchronously; a settled promise keeps `await` and
  // `.then` working exactly like an asynchronous host call.
  function request(name, args) {
    try {
      return Promise.resolve(invoke(name, args));
    } catch (error) {
      return Promise.reject(error);
    }
  }

  function log() {
    const values = Array.prototype.slice.call(arguments);
    const text = values
      .map(function (value) {
        if (typeof value === 'string') return value;
        try {
          return JSON.stringify(value);
        } catch (_) {
          return String(value);
        }
      })
      .join(' ');
    if (typeof globalThis.__fnscope_log === 'function') globalThis.__fnscope_log(text);
  }

  const specials = {
    call: function (name, args) {
      return request(String(name), args);
    },
    describe: function (name) {
      return request('__describe', { name: String(name) });
    },
    list: function () {
      return request('__list', {});
    },
    log: log,
  };
  // `index` is a lazy alias so an unused property never spends a nested call.
  Object.defineProperty(specials, 'index', {
    enumerable: true,
    get: function () {
      return request('__list', {});
    },
  });

  function proxy(path) {
    return new Proxy(function () {}, {
      get: function (_target, property) {
        if (typeof property !== 'string') return undefined;
        if (path.length === 0 && Object.prototype.hasOwnProperty.call(specials, property)) {
          return specials[property];
        }
        // `then` must stay undefined or `await fnscope.x` would recurse forever.
        if (property === 'then') return undefined;
        return proxy(path.concat(property));
      },
      apply: function (_target, _thisArg, argumentsList) {
        if (path.length === 0) throw new Error('name a fnscope tool before calling it');
        return request(path.join('.'), argumentsList[0]);
      },
    });
  }

  // Route ordinary console output into the bounded host capture instead of
  // inventing a second output channel the model would never see.
  globalThis.console = Object.freeze({
    log: log,
    info: log,
    warn: log,
    error: log,
    debug: log,
  });

  return proxy([]);
};
