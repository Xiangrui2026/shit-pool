import { DatePipe } from '@angular/common';
import { Component, computed, inject, signal } from '@angular/core';
import { RouterLink } from '@angular/router';

import {
  SubmissionQuestion, SubmissionStatus, SubmissionsApi, submissionError, submissionLabels,
} from '../../core/api/submissions-api';
import { LatexContent } from '../../shared/latex/latex-content';
import { AdminAccess } from './admin-access';

@Component({
  imports: [DatePipe, RouterLink, LatexContent],
  templateUrl: './submissions-admin.html',
  styleUrls: ['../forum/forum.css', './forum-admin.css', './submissions-admin.css'],
})
export class SubmissionsAdmin {
  protected readonly api = inject(SubmissionsApi);
  private readonly access = inject(AdminAccess);
  protected readonly labels = submissionLabels;
  protected readonly items = signal<SubmissionStatus[]>([]);
  protected readonly all = signal(false);
  protected readonly page = signal(1);
  protected readonly hasNext = signal(false);
  protected readonly loading = signal(false);
  protected readonly inspecting = signal<string | null>(null);
  protected readonly draft = signal<{ id: string; questions: SubmissionQuestion[] } | null>(null);
  protected readonly active = signal(0);
  protected readonly question = computed(() => this.draft()?.questions[this.active()]);
  protected readonly busy = signal(false);
  protected readonly error = signal('');
  protected readonly notice = signal('');

  constructor() { void this.load(); }

  protected changeView(all: boolean): void {
    this.all.set(all);
    void this.load(1);
  }

  protected async load(page = this.page()): Promise<void> {
    if (this.loading() || this.inspecting()) return;
    this.draft.set(null);
    this.error.set('');
    this.loading.set(true);
    try {
      let result = await this.api.list(page, this.all());
      if (page > 1 && !result.items.length) {
        page--;
        result = await this.api.list(page, this.all());
      }
      this.items.set(result.items);
      this.page.set(page);
      this.hasNext.set(result.has_next);
    } catch (error) {
      this.report(error, '暂时无法读取投稿。');
    } finally {
      this.loading.set(false);
    }
  }

  protected async inspect(id: string): Promise<void> {
    if (this.inspecting() || this.busy()) return;
    const open = this.draft()?.id === id;
    this.draft.set(null);
    this.error.set('');
    if (open) return;
    this.inspecting.set(id);
    try {
      const draft = await this.api.review(id);
      this.active.set(0);
      this.draft.set(draft);
    } catch (error) {
      this.report(error, '暂时无法打开投稿。');
    } finally {
      this.inspecting.set(null);
    }
  }

  protected async moderate(id: string, action: 'publish' | 'reject'): Promise<void> {
    if (this.busy() || this.draft()?.id !== id) return;
    const prompt = action === 'publish' ? '确认把这批题目发布到公开题库？' : '确认退回这批题目？';
    if (!window.confirm(prompt)) return;
    this.busy.set(true);
    this.error.set('');
    this.notice.set('');
    try {
      const result = await this.api.moderate(id, action);
      this.notice.set(result ? '已发布 ' + result.published_ids.length + ' 道题。' : '已退回投稿。');
      await this.load();
    } catch (error) {
      this.report(error, '未能确认审核结果，请刷新列表。');
    } finally {
      this.busy.set(false);
    }
  }

  private report(error: unknown, fallback: string): void {
    if (!this.access.handle(error)) this.error.set(submissionError(error, fallback));
  }
}
