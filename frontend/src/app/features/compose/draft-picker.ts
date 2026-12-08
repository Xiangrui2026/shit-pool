import { HttpErrorResponse } from '@angular/common/http';
import { Component, DestroyRef, ElementRef, inject, input, signal, viewChild } from '@angular/core';
import { Router, RouterLink } from '@angular/router';

import { DraftSummary, PAPER_LIMIT, PaperDraftsApi } from '../../core/api/paper-drafts-api';
import { SiteAuth } from '../../core/api/site-auth';

@Component({
  selector: 'app-draft-picker',
  imports: [RouterLink],
  templateUrl: './draft-picker.html',
  styleUrl: './draft-picker.css',
})
export class DraftPicker {
  protected readonly auth = inject(SiteAuth);
  private readonly api = inject(PaperDraftsApi);
  private readonly router = inject(Router);
  private readonly lifecycle = inject(DestroyRef);
  private readonly dialog = viewChild.required<ElementRef<HTMLDialogElement>>('picker');
  readonly questionIds = input.required<readonly number[]>();
  readonly loadQuestionIds = input<() => Promise<readonly number[]>>();
  readonly label = input<string>();
  readonly source = input<string>();
  private selection: readonly number[] = [];
  private sourceTitle: string | undefined;
  protected readonly drafts = signal<DraftSummary[]>([]);
  protected readonly loading = signal(false);
  protected readonly preparing = signal(false);
  protected readonly preparationFailed = signal(false);
  protected readonly selectionCount = signal(0);
  protected readonly saving = signal(false);
  protected readonly creating = signal(false);
  protected readonly error = signal('');
  protected readonly joined = signal<DraftSummary | null>(null);
  protected readonly initialTitle = signal('');
  protected readonly limit = PAPER_LIMIT;

  protected async open(): Promise<void> {
    if (this.saving() || this.loading() || this.preparing()) return;
    this.selection = this.questionIds();
    this.selectionCount.set(this.selection.length);
    this.sourceTitle = this.source() === undefined ? undefined : Array.from(this.source() ?? '').slice(0, 120).join('');
    this.initialTitle.set(this.sourceTitle ?? '');
    this.creating.set(false);
    this.preparationFailed.set(false);
    this.error.set('');
    this.dialog().nativeElement.showModal();
    const loader = this.loadQuestionIds();
    if (loader) {
      this.preparing.set(true);
      try {
        this.selection = [...new Set(await loader())];
        if (this.lifecycle.destroyed || !this.dialog().nativeElement.open) return;
        this.selectionCount.set(this.selection.length);
        if (!this.selection.length) {
          this.preparationFailed.set(true);
          this.error.set('当前范围没有可加入的题目。');
          return;
        }
      } catch (error) {
        if (!this.lifecycle.destroyed && this.dialog().nativeElement.open) {
          this.preparationFailed.set(true);
          this.error.set(error instanceof Error ? error.message : '读取题目失败，请重试。');
        }
        return;
      } finally {
        this.preparing.set(false);
      }
    }
    if (this.selection.length > PAPER_LIMIT) {
      this.drafts.set([]);
      this.error.set(`所选范围超过每份草稿的 ${PAPER_LIMIT} 题上限，请缩小筛选或逐题加入。`);
    } else if (this.auth.state() !== 'signed-out') {
      void this.load();
    }
  }

  protected close(event?: Event): void {
    const dialog = this.dialog().nativeElement;
    if (!event || event.target === dialog) dialog.close();
  }

  protected loginUrl(): string {
    return this.auth.entry('login', this.router.url);
  }

  protected async load(): Promise<void> {
    this.loading.set(true);
    this.error.set('');
    try {
      if (this.auth.state() !== 'signed-in' && !await this.auth.check()) return;
      const drafts = await this.api.list();
      if (!this.lifecycle.destroyed && this.auth.state() === 'signed-in') {
        this.drafts.set(drafts);
        this.creating.set(drafts.length === 0);
      }
    } catch (error) {
      this.failed(error, '暂时无法读取组卷草稿，请重试。');
    } finally {
      this.loading.set(false);
    }
  }

  protected add(id: number): Promise<void> | void {
    if (this.saving()) return;
    return this.complete(this.api.add(id, this.selection, this.sourceTitle));
  }

  protected create(event: Event, title: string): Promise<void> | void {
    event.preventDefault();
    if (this.saving()) return;
    return this.complete(this.api.create(title, this.selection));
  }

  private async complete(request: Promise<DraftSummary>): Promise<void> {
    this.saving.set(true);
    this.error.set('');
    try {
      const draft = await request;
      if (this.lifecycle.destroyed || this.auth.state() !== 'signed-in') return;
      this.joined.set(draft);
      this.close();
    } catch (error) {
      this.failed(error, '未能加入草稿，请重试。');
    } finally {
      this.saving.set(false);
    }
  }

  private failed(error: unknown, fallback: string): void {
    if (error instanceof HttpErrorResponse) {
      if (error.status === 401) {
        this.auth.expire();
        return;
      }
      if (error.error?.error === 'draft_full') {
        this.error.set(`这份草稿加上选中的题会超过 ${PAPER_LIMIT} 题，请选另一份草稿。`);
        return;
      }
      if (error.error?.error === 'paper_question_unavailable') {
        this.error.set('有题目已下架，请刷新题目后再加入。');
        return;
      }
      if (error.error?.error === 'draft_not_found') {
        this.error.set('这份草稿已删除，请刷新列表。');
        this.drafts.set([]);
        this.creating.set(false);
        return;
      }
    }
    this.error.set(fallback);
  }
}
