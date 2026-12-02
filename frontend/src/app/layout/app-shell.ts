import { Component, computed, inject, signal } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, NavigationEnd, Router, RouterLink, RouterLinkActive, RouterOutlet } from '@angular/router';
import { filter } from 'rxjs';

import { SiteAuth } from '../core/api/site-auth';

@Component({
  selector: 'app-root',
  imports: [RouterLink, RouterLinkActive, RouterOutlet],
  templateUrl: './app-shell.html',
  styleUrl: './app-shell.css',
})
export class AppShell {
  protected readonly auth = inject(SiteAuth);
  protected readonly loggingOut = signal(false);
  protected readonly logoutError = signal(false);
  private readonly router = inject(Router);
  private readonly query = toSignal(inject(ActivatedRoute).queryParamMap);
  private readonly navigation = toSignal(this.router.events.pipe(filter((event) => event instanceof NavigationEnd)));
  protected readonly path = computed(() => this.navigation()?.urlAfterRedirects ?? this.router.url);
  protected readonly loginError = computed(() => this.query()?.get('login'));

  constructor() {
    void this.auth.check();
  }

  protected async logout(): Promise<void> {
    this.loggingOut.set(true);
    this.logoutError.set(false);
    try {
      await this.auth.logout();
    } catch {
      this.logoutError.set(true);
    } finally {
      this.loggingOut.set(false);
    }
  }

  protected skip(event: Event, main: HTMLElement): void {
    event.preventDefault();
    main.focus();
  }
}
