import { HttpClient } from '@angular/common/http';
import { DOCUMENT, Injectable, computed, inject, signal } from '@angular/core';
import { firstValueFrom, timeout } from 'rxjs';

type State = 'checking' | 'signed-in' | 'signed-out' | 'unavailable';

interface Session {
  enabled: boolean;
  authenticated: boolean;
  username?: string;
}

@Injectable({ providedIn: 'root' })
export class SiteAuth {
  private readonly http = inject(HttpClient);
  private readonly document = inject(DOCUMENT);
  private readonly current = signal<{ state: State; username?: string }>({ state: 'checking' });
  private pending: Promise<boolean> | undefined;

  readonly state = computed(() => this.current().state);
  readonly username = computed(() => this.current().username);
  readonly profileUrl = '/api/auth/profile';

  entry(action: 'login' | 'register', returnTo: string): string {
    return `/api/auth/${action}?return_to=${encodeURIComponent(returnTo)}`;
  }

  redirectToLogin(returnTo: string): void {
    this.document.location.replace(this.entry('login', returnTo));
  }

  check(): Promise<boolean> {
    this.pending ??= this.load().finally(() => { this.pending = undefined; });
    return this.pending;
  }

  expire(): void {
    this.current.set({ state: 'signed-out' });
  }

  async logout(): Promise<void> {
    await firstValueFrom(this.http.post<void>('/api/auth/logout', null).pipe(timeout(6000)));
    this.expire();
  }

  private async load(): Promise<boolean> {
    const previous = this.current();
    try {
      const session = await firstValueFrom(
        this.http.get<Session>('/api/auth/session').pipe(timeout(6000)),
      );
      if (this.current() === previous) {
        const state = !session.enabled ? 'unavailable' : session.authenticated ? 'signed-in' : 'signed-out';
        this.current.set({ state, username: state === 'signed-in' ? session.username : undefined });
      }
    } catch {
      if (this.current() === previous) this.current.set({ state: 'unavailable' });
    }
    return this.state() === 'signed-in';
  }
}
