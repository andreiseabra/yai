export class Emissor {
  handlers = [];
  on(fn) {
    this.handlers.push(fn);
  }
  once(fn) {
    this.handlers.push(fn);
  }
  emit(valor) {
    for (const fn of this.handlers) fn(valor);
  }
}
