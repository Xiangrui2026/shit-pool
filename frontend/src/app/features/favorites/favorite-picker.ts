import { HttpErrorResponse } from '@angular/common/http';
import { Component, computed, inject, input, signal } from '@angular/core';
import { Router } from '@angular/router';

import { FavoriteFolder, FavoritesApi } from '../../core/api/favorites-api';
import { SiteAuth } from '../../core/api/site-auth';
import { folderTree } from './folder-tree';

@Component({
  selector: 'app-favorite-picker',
  template: `
    <details (toggle)="toggle($event)">
      <summary>{{ collected() ? '已收藏' : '收藏题目' }}</summary>
      <div class="picker">
        @if (auth.state() === 'signed-out') {
          <a [href]="loginUrl()">登录后收藏</a>
        } @else if (loading()) {
          <span role="status">正在读取收藏夹…</span>
        } @else if (choices().length) {
          <select aria-label="选择收藏夹" [value]="selectedId()" [disabled]="saving()" (change)="choose($any($event.target).value)">
            @for (entry of choices(); track entry.folder.id) {
              <option [value]="entry.folder.id">{{ entry.path }}{{ entry.folder.saved ? '（已收藏）' : '' }}</option>
            }
          </select>
          <button type="button" [disabled]="saving()" (click)="save()">{{ selected()?.saved ? '取消此收藏' : '收藏到这里' }}</button>
        }
        @if (message()) { <span role="status">{{ message() }}</span> }
        @if (error()) { <span class="error" role="alert">{{ error() }}</span> }
      </div>
    </details>
  `,
  styles: `
    details { min-width: 0; color: #493578; }
    summary { display: list-item; width: fit-content; min-height: 42px; padding: .58rem .7rem; background: #f1ebfb; border-radius: 8px; font-size: 13px; font-weight: 650; cursor: pointer; }
    .picker { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; padding-top: 8px; }
    select, button { min-height: 40px; max-width: 100%; padding: 5px 8px; border: 1px solid #dcd2ef; border-radius: 7px; background: white; color: inherit; font: inherit; font-size: 13px; }
    select { max-width: min(100%, 230px); }
    button, a { font-weight: 650; cursor: pointer; }
    a { text-decoration: underline; }
    span { font-size: 12px; }
    .error { color: #9c2343; }
  `,
})
export class FavoritePicker {
  private readonly api = inject(FavoritesApi);
  protected readonly auth = inject(SiteAuth);
  private readonly router = inject(Router);
  readonly questionId = input.required<number>();
  private readonly folders = signal<FavoriteFolder[]>([]);
  protected readonly loading = signal(false);
  protected readonly saving = signal(false);
  protected readonly error = signal('');
  protected readonly message = signal('');
  protected readonly selectedId = signal(0);
  protected readonly choices = computed(() => folderTree(this.folders()));
  protected readonly selected = computed(() => this.folders().find(({ id }) => id === this.selectedId()));
  protected readonly collected = computed(() => this.auth.state() === 'signed-in' && this.folders().some(({ saved }) => saved));

  protected loginUrl(): string {
    return this.auth.entry('login', this.router.url);
  }

  protected choose(value: string): void {
    this.selectedId.set(Number(value));
    this.message.set('');
    this.error.set('');
  }

  protected async toggle(event: Event): Promise<void> {
    if (!(event.target instanceof HTMLDetailsElement) || !event.target.open || this.loading()) return;
    this.loading.set(true);
    this.error.set('');
    this.message.set('');
    const question = this.questionId();
    try {
      if (this.auth.state() !== 'signed-in' && !await this.auth.check()) return;
      const folders = await this.api.folders(question);
      if (question !== this.questionId() || this.auth.state() !== 'signed-in') return;
      this.folders.set(folders);
      if (!folders.some(({ id }) => id === this.selectedId())) this.selectedId.set(folders[0]?.id ?? 0);
    } catch (error) {
      this.failed(error);
    } finally {
      this.loading.set(false);
    }
  }

  protected async save(): Promise<void> {
    const folder = this.selected();
    if (!folder || this.saving()) return;
    const question = this.questionId();
    this.saving.set(true);
    this.error.set('');
    this.message.set('');
    try {
      await this.api.setQuestion(folder.id, question, !folder.saved);
      if (question !== this.questionId() || this.auth.state() !== 'signed-in') return;
      this.folders.update((folders) => folders.map((entry) => entry.id === folder.id ? { ...entry, saved: !entry.saved } : entry));
      this.message.set(folder.saved ? '已从此收藏夹移除' : '已收藏');
    } catch (error) {
      this.failed(error);
    } finally {
      this.saving.set(false);
    }
  }

  private failed(error: unknown): void {
    if (error instanceof HttpErrorResponse && error.status === 401) this.auth.expire();
    else this.error.set('收藏操作未完成，请重试。');
  }
}
