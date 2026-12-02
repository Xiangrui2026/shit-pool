import { HttpErrorResponse } from '@angular/common/http';
import { ChangeDetectionStrategy, Component, DestroyRef, ElementRef, computed, inject, input, signal, viewChild } from '@angular/core';
import { Router } from '@angular/router';

import { FavoriteFolder, FavoritesApi } from '../../core/api/favorites-api';
import { SiteAuth } from '../../core/api/site-auth';
import { folderTree } from './folder-tree';

@Component({
  selector: 'app-favorite-picker',
  templateUrl: './favorite-picker.html',
  styleUrl: './favorite-picker.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class FavoritePicker {
  private readonly api = inject(FavoritesApi);
  protected readonly auth = inject(SiteAuth);
  private readonly router = inject(Router);
  private readonly lifecycle = inject(DestroyRef);
  private readonly dialog = viewChild.required<ElementRef<HTMLDialogElement>>('picker');
  readonly questionId = input.required<number>();
  private readonly folders = signal<FavoriteFolder[]>([]);
  protected readonly choices = computed(() => folderTree(this.folders()));
  protected readonly collected = computed(() => this.auth.state() === 'signed-in' && this.folders().some(({ saved }) => saved));
  protected readonly loading = signal(false);
  protected readonly saving = signal<number | null>(null);
  protected readonly error = signal('');

  protected open(): void {
    if (this.saving() !== null) return;
    if (this.auth.state() !== 'signed-out') void this.load();
    this.dialog().nativeElement.showModal();
  }

  protected close(event?: Event): void {
    const dialog = this.dialog().nativeElement;
    if (!event || event.target === dialog) dialog.close();
  }

  protected loginUrl(): string {
    return this.auth.entry('login', this.router.url);
  }

  protected async load(): Promise<void> {
    if (this.loading()) return;
    this.loading.set(true);
    this.error.set('');
    const question = this.questionId();
    try {
      if (this.auth.state() !== 'signed-in' && !await this.auth.check()) return;
      const folders = await this.api.folders(question);
      if (this.current(question)) this.folders.set(folders);
    } catch (error) {
      this.failed(error);
    } finally {
      this.loading.set(false);
    }
  }

  protected async select(folder: FavoriteFolder): Promise<void> {
    if (this.saving() !== null) return;
    const question = this.questionId();
    this.saving.set(folder.id);
    this.error.set('');
    try {
      await this.api.setQuestion(folder.id, question, !folder.saved);
      if (!this.current(question)) return;
      this.folders.update((folders) =>
        folders.map((entry) => entry.id === folder.id ? { ...entry, saved: !folder.saved } : entry),
      );
      if (!folder.saved) this.close();
    } catch (error) {
      this.failed(error);
    } finally {
      this.saving.set(null);
    }
  }

  private current(question: number): boolean {
    return !this.lifecycle.destroyed && question === this.questionId() && this.auth.state() === 'signed-in';
  }

  private failed(error: unknown): void {
    if (this.lifecycle.destroyed) return;
    if (error instanceof HttpErrorResponse && error.status === 401) this.auth.expire();
    else this.error.set('收藏操作未完成，请重试。');
  }
}
