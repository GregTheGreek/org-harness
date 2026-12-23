'use strict';
// Browser recovery state only. Rust owns atomic task intake and execution policy.
class Delegation {
  constructor(storage, send) {
    this.storage = storage; this.send = send; this.intent = null; this.busy = false; this.generation = 0;
    try {
      const saved = storage.getItem('today-intent');
      if (saved) {
        const intent = JSON.parse(saved);
        if (!intent || typeof intent.id !== 'string' || typeof intent.role !== 'string' || !['title', 'rationale', 'description'].every(k => typeof intent.details?.[k] === 'string')) throw new Error('Invalid saved intent');
        this.intent = intent;
      }
    } catch (_) { this.problem = 'Cannot recover the pending request. Inspect tasks in the classic desk before delegating again.'; }
  }
  async submit(intent) {
    if (this.problem || this.busy || this.intent) throw new Error(this.problem || 'Resolve the pending delegation first');
    this.intent = intent;
    return this.retry();
  }
  async retry() {
    if (this.problem) throw new Error(this.problem);
    if (this.busy || !this.intent) return null;
    const intent = this.intent, generation = this.generation;
    this.busy = true;
    try {
      this.storage.setItem('today-intent', JSON.stringify(intent));
      const task = await this.send({op: 'tasks', command: {command: 'delegate', ...intent}});
      return this.complete(task, intent, generation);
    } finally { if (generation === this.generation) this.busy = false; }
  }
  async reconcile() {
    if (this.problem || this.busy || !this.intent) return null;
    const intent = this.intent, generation = this.generation;
    this.busy = true;
    try {
      const task = await this.send({op: 'tasks', command: {command: 'read', id: intent.id}});
      return this.complete(task, intent, generation);
    } finally { if (generation === this.generation) this.busy = false; }
  }
  complete(task, intent, generation) {
    if (generation !== this.generation) return null;
    if (task?.binding?.context?.task !== intent.id) throw new Error('Task identity was not confirmed; inspect before retrying');
    this.storage.removeItem('today-intent'); this.intent = null;
    return task;
  }
  clear() {
    this.generation++; this.intent = null; this.busy = false; this.problem = null;
    this.storage.removeItem('today-intent');
  }
}
