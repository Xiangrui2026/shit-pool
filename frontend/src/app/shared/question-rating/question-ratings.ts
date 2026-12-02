import { HttpErrorResponse } from '@angular/common/http';
import { Injectable, effect, inject, signal } from '@angular/core';
import { Subject } from 'rxjs';

import { QuestionScore, QuestionsApi, Vote } from '../../core/api/questions-api';
import { SiteAuth } from '../../core/api/site-auth';

@Injectable({ providedIn: 'root' })
export class QuestionRatings {
  private readonly api = inject(QuestionsApi);
  private readonly auth = inject(SiteAuth);
  private readonly pending = signal<ReadonlySet<number>>(new Set());
  private readonly personal = signal<ReadonlyMap<number, Vote | null>>(new Map());
  private readonly changes = new Subject<QuestionScore>();
  private readonly requested = new Set<number>();
  private timer: ReturnType<typeof setTimeout> | undefined;
  private session = 0;

  readonly pendingIds = this.pending.asReadonly();
  readonly personalVotes = this.personal.asReadonly();
  readonly updated = this.changes.asObservable();

  constructor() {
    effect(() => {
      if (this.auth.state() !== 'signed-in') {
        this.session++;
        this.personal.set(new Map());
        this.requested.clear();
      }
    });
  }

  load(id: number): void {
    if (this.personal().has(id)) return;
    this.requested.add(id);
    this.timer ??= setTimeout(() => void this.flush(), 0);
  }

  async vote(id: number, vote: Vote): Promise<boolean> {
    if (this.pending().has(id)) return true;
    if (this.auth.state() !== 'signed-in' && !await this.auth.check()) return false;
    if (this.pending().has(id)) return true;

    const session = this.session;
    this.pending.update((ids) => new Set(ids).add(id));
    try {
      const previous = this.personal().has(id)
        ? this.personal().get(id)
        : (await this.api.votes([id]))[id];
      const result = await this.api.rate(id, previous === vote ? null : vote);
      if (session === this.session && this.auth.state() === 'signed-in') {
        this.personal.update((votes) => new Map(votes).set(id, result.vote));
        this.changes.next(result);
      }
      return true;
    } catch (error) {
      if (error instanceof HttpErrorResponse && error.status === 401) {
        this.auth.expire();
        return false;
      }
      throw error;
    } finally {
      this.pending.update((ids) => {
        const remaining = new Set(ids);
        remaining.delete(id);
        return remaining;
      });
    }
  }

  private async flush(): Promise<void> {
    this.timer = undefined;
    const ids = [...this.requested];
    this.requested.clear();
    const session = this.session;
    for (let offset = 0; offset < ids.length; offset += 100) {
      if (this.auth.state() !== 'signed-in' || session !== this.session) return;
      const batch = ids.slice(offset, offset + 100);
      try {
        const result = await this.api.votes(batch);
        if (this.auth.state() !== 'signed-in' || session !== this.session) return;
        this.personal.update((votes) => {
          const next = new Map(votes);
          for (const id of batch) {
            if (!next.has(id) && !this.pending().has(id)) next.set(id, result[id] ?? null);
          }
          return next;
        });
      } catch (error) {
        if (error instanceof HttpErrorResponse && error.status === 401) this.auth.expire();
        return;
      }
    }
  }
}
