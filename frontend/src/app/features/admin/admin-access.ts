import { HttpErrorResponse } from '@angular/common/http';
import { Injectable, inject, signal } from '@angular/core';

import { AdminQuestionsApi } from '../../core/api/admin-questions-api';
import { SiteAuth } from '../../core/api/site-auth';

@Injectable()
export class AdminAccess {
  private readonly api = inject(AdminQuestionsApi);
  private readonly auth = inject(SiteAuth);
  private readonly access = signal<'checking' | 'allowed' | 'denied' | 'unavailable'>('checking');
  readonly state = this.access.asReadonly();

  async check(): Promise<void> {
    this.access.set('checking');
    try {
      await this.api.check();
      if (this.auth.state() === 'signed-in') this.access.set('allowed');
    } catch (error) {
      if (this.auth.state() === 'signed-in' && !this.handle(error)) this.access.set('unavailable');
    }
  }

  handle(error: unknown): boolean {
    if (!(error instanceof HttpErrorResponse)) return false;
    if (error.status === 401) this.auth.expire();
    else if (error.status === 403) this.access.set('denied');
    else if (error.error?.error === 'admin_authorization_unavailable') this.access.set('unavailable');
    else return false;
    return true;
  }
}
