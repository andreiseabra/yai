export class Emissor {
  handlers = [];
  on(fn) {
    this.handlers.push(fn);
  }
  once(fn) {
    const uma = (valor) => {
      this.handlers = this.handlers.filter((h) => h !== uma);
      fn(valor);
    };
    this.handlers.push(uma);
  }
  emit(valor) {
    for (const fn of this.handlers) fn(valor);
  }
}
