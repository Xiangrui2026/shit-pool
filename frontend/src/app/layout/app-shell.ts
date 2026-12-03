import { Component, ElementRef, computed, effect, inject, signal, viewChild } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, NavigationEnd, Router, RouterLink, RouterLinkActive, RouterOutlet } from '@angular/router';
import { filter } from 'rxjs';

import { SiteAuth } from '../core/api/site-auth';
import { AdminQuestionsApi } from '../core/api/admin-questions-api';
import { isLoginFailure, requireAccount } from '../core/api/require-account';

@Component({
  selector: 'app-root',
  imports: [RouterLink, RouterLinkActive, RouterOutlet],
  templateUrl: './app-shell.html',
  styleUrl: './app-shell.css',
  host: {
    '(document:pointerdown)': 'dismissOutside($event)',
    '(document:keydown.escape)': 'dismissAccount()',
  },
})
export class AppShell {
  protected readonly auth = inject(SiteAuth);
  protected readonly loggingOut = signal(false);
  protected readonly logoutError = signal(false);
  protected readonly avatarReady = signal(false);
  protected readonly adminAllowed = signal(false);
  private readonly admin = inject(AdminQuestionsApi);
  private checkingAdmin = false;
  private readonly router = inject(Router);
  private readonly query = toSignal(inject(ActivatedRoute).queryParamMap);
  private readonly navigation = toSignal(this.router.events.pipe(filter((event) => event instanceof NavigationEnd)));
  private readonly accountMenu = viewChild<ElementRef<HTMLDetailsElement>>('accountMenu');
  protected readonly path = computed(() => this.navigation()?.urlAfterRedirects ?? this.router.url);
  protected readonly loginError = computed(() => this.query()?.get('login'));
  private readonly protectedPage = computed(() => !!this.navigation()
    && !!this.router.routerState.snapshot.root.firstChild?.routeConfig?.canActivate?.includes(requireAccount));

  constructor() {
    void this.auth.check();
    effect(() => {
      if (this.auth.state() !== 'signed-in') {
        this.avatarReady.set(false);
        this.adminAllowed.set(false);
      }
    });
    effect(() => {
      if (this.auth.state() === 'signed-out' && this.protectedPage() && !this.loggingOut()
        && !this.router.currentNavigation() && !isLoginFailure(this.loginError())) {
        this.auth.redirectToLogin(this.path());
      }
    });
  }

  protected async checkAdmin(event: Event): Promise<void> {
    if (event.target !== this.accountMenu()?.nativeElement || !this.accountMenu()?.nativeElement.open || this.checkingAdmin) return;
    this.checkingAdmin = true;
    try {
      await this.admin.check();
      this.adminAllowed.set(this.auth.state() === 'signed-in');
    } catch {
      this.adminAllowed.set(false);
    } finally {
      this.checkingAdmin = false;
    }
  }

  protected async logout(): Promise<void> {
    this.loggingOut.set(true);
    this.logoutError.set(false);
    try {
      await this.auth.logout();
      if (this.protectedPage()) await this.router.navigateByUrl('/', { replaceUrl: true });
    } catch {
      this.logoutError.set(true);
    } finally {
      this.loggingOut.set(false);
    }
  }

  protected dismissOutside(event: PointerEvent): void {
    const menu = this.accountMenu()?.nativeElement;
    if (menu?.open && event.target instanceof Node && !menu.contains(event.target)) {
      menu.open = false;
    }
  }

  protected dismissAccount(): void {
    const menu = this.accountMenu()?.nativeElement;
    if (menu?.open) {
      menu.open = false;
      menu.querySelector('summary')?.focus();
    }
  }

  protected skip(event: Event, main: HTMLElement): void {
    event.preventDefault();
    main.focus();
  }
}
