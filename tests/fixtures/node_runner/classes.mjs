/** Node runner fixture: top-level functions, stateful classes and a shared method. */

export function greet(name) {
  return `hi ${name}`;
}

export class Counter {
  constructor(start = 0) {
    this.value = start;
  }

  add(n) {
    return this.value + n;
  }

  static zero() {
    return 0;
  }
}

export class NeedsFactor {
  constructor(factor) {
    if (factor === undefined) throw new Error('factor is required');
    this.factor = factor;
  }

  scale(value) {
    return value * this.factor;
  }
}

export class Box {
  constructor(width, height) {
    this.width = width;
    this.height = height;
  }

  describe() {
    return `${this.width}x${this.height}`;
  }
}

export class Alpha {
  run() {
    return 'alpha';
  }
}

export class Store {
  constructor() {
    this.values = new Map();
    this.count = 0;
  }

  create(id, value) {
    this.values.set(id, value);
    this.count += 1;
    return id;
  }

  get(id) {
    return this.values.get(id) ?? null;
  }
}

export class Beta {
  run() {
    return 'beta';
  }
}

export function shout(value) {
  console.log('node noise');
  process.stdout.write('more node noise\n');
  return String(value).toUpperCase();
}
