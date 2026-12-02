import { HttpClient } from '@angular/common/http';
import { Injectable, inject, signal } from '@angular/core';
import { firstValueFrom, timeout } from 'rxjs';

type State = 'checking' | 'signed-in' | 'signed-out' | 'unavailable';

interface Session {
  enabled: boolean;
  authenticated: boolean;
}

@Injectable({ providedIn: 'root' })
export class ComposeAuth {
  private readonly http = inject(HttpClient);
  private readonly current = signal<State>('checking');
  private pending: Promise<boolean> | undefined;

  readonly state = this.current.asReadonly();
  readonly loginUrl = '/api/compose-auth/login';

  check(): Promise<boolean> {
    this.pending ??= this.load().finally(() => { this.pending = undefined; });
    return this.pending;
  }

  expire(): void {
    this.current.set('signed-out');
  }

  async logout(): Promise<void> {
    await firstValueFrom(this.http.post<void>('/api/compose-auth/logout', null).pipe(timeout(6000)));
    this.expire();
  }

  private async load(): Promise<boolean> {
    try {
      const session = await firstValueFrom(
        this.http.get<Session>('/api/compose-auth/session').pipe(timeout(6000)),
      );
      this.current.set(!session.enabled ? 'unavailable' : session.authenticated ? 'signed-in' : 'signed-out');
      return session.authenticated;
    } catch {
      this.current.set('unavailable');
      return false;
    }
  }
}
