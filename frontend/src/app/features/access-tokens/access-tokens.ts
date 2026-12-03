import { DatePipe } from '@angular/common';
import { HttpErrorResponse } from '@angular/common/http';
import { Component, DestroyRef, effect, inject, signal } from '@angular/core';

import { AccessToken, AccessTokensApi, IssuedAccessToken } from '../../core/api/access-tokens-api';
import { SiteAuth } from '../../core/api/site-auth';

@Component({
  imports: [DatePipe],
  templateUrl: './access-tokens.html',
  styleUrls: ['../forum/forum.css', './access-tokens.css'],
})
export class AccessTokens {
  private readonly api = inject(AccessTokensApi);
  protected readonly auth = inject(SiteAuth);
  private readonly lifecycle = inject(DestroyRef);
  protected readonly tokens = signal<AccessToken[]>([]);
  protected readonly issued = signal<IssuedAccessToken | null>(null);
  protected readonly pendingRevoke = signal<number | null>(null);
  protected readonly error = signal('');
  protected readonly copyStatus = signal('');
  protected readonly page = signal(1);
  protected readonly hasNext = signal(false);
  protected readonly loading = signal(true);
  protected readonly busy = signal(false);
  private listRequest = 0;

  constructor() {
    effect(() => {
      if (this.auth.state() === 'signed-in') {
        void this.load(1);
      } else {
        this.listRequest++;
        this.tokens.set([]);
        this.issued.set(null);
      }
    });
  }

  protected async load(page: number): Promise<void> {
    const request = ++this.listRequest;
    this.loading.set(true);
    try {
      const result = await this.api.list(page);
      if (request !== this.listRequest || this.lifecycle.destroyed) return;
      this.tokens.set(result.items);
      this.hasNext.set(result.has_next);
      this.page.set(page);
    } catch (error) {
      if (request === this.listRequest) this.failed(error, '暂时无法读取访问令牌。');
    } finally {
      if (request === this.listRequest) this.loading.set(false);
    }
  }

  protected async issue(event: SubmitEvent, label: HTMLInputElement, duration: HTMLSelectElement): Promise<void> {
    event.preventDefault();
    const name = label.value.trim();
    if (!name || this.busy() || this.issued()) return;
    this.busy.set(true);
    this.error.set('');
    this.copyStatus.set('');
    try {
      const issued = await this.api.issue(name, Number(duration.value));
      if (this.lifecycle.destroyed || this.auth.state() !== 'signed-in') return;
      this.issued.set(issued);
      label.value = '';
      await this.load(1);
    } catch (error) {
      this.failed(error, '未能确认令牌是否签发，请先检查列表。');
    } finally {
      this.busy.set(false);
    }
  }

  protected async copy(field: HTMLInputElement): Promise<void> {
    try {
      await navigator.clipboard.writeText(field.value);
      this.copyStatus.set('已复制。');
    } catch {
      field.select();
      this.copyStatus.set('请手动复制已选中的令牌。');
    }
  }

  protected async revoke(id: number): Promise<void> {
    if (this.busy() || this.pendingRevoke() !== id) return;
    this.busy.set(true);
    this.error.set('');
    try {
      await this.api.revoke(id);
      if (this.issued()?.id === id) this.issued.set(null);
      this.pendingRevoke.set(null);
      await this.load(this.page());
    } catch (error) {
      this.failed(error, '未能确认令牌是否已撤销，请刷新列表。');
    } finally {
      this.busy.set(false);
    }
  }

  private failed(error: unknown, message: string): void {
    if (this.lifecycle.destroyed) return;
    if (error instanceof HttpErrorResponse && error.status === 401) this.auth.expire();
    else this.error.set(message);
  }
}
