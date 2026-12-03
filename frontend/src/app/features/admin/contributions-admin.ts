import { DatePipe } from '@angular/common';
import { Component, inject, signal } from '@angular/core';
import { RouterLink } from '@angular/router';

import { AdminQuestionsApi } from '../../core/api/admin-questions-api';
import { Contribution, ContributionsApi, contributionError } from '../../core/api/contributions-api';
import { LatexContent } from '../../shared/latex/latex-content';
import { AdminAccess } from './admin-access';

@Component({
  imports: [DatePipe, RouterLink, LatexContent],
  templateUrl: './contributions-admin.html',
  styleUrls: ['../forum/forum.css', './forum-admin.css', './contributions-admin.css'],
})
export class ContributionsAdmin {
  private readonly api = inject(ContributionsApi);
  private readonly questions = inject(AdminQuestionsApi);
  private readonly access = inject(AdminAccess);
  protected readonly rows = signal<Contribution[]>([]);
  protected readonly page = signal(1);
  protected readonly hasNext = signal(false);
  protected readonly loading = signal(false);
  protected readonly deleting = signal(false);
  protected readonly inspected = signal<number | null>(null);
  protected readonly error = signal('');

  constructor() {
    void this.load(1);
  }

  protected async load(page: number): Promise<void> {
    if (this.loading()) return;
    this.loading.set(true);
    this.error.set('');
    this.inspected.set(null);
    try {
      let result = await this.api.recent(page);
      if (!result.items.length && page > 1) {
        page--;
        result = await this.api.recent(page);
      }
      this.rows.set(result.items);
      this.hasNext.set(result.has_next);
      this.page.set(page);
    } catch (error) {
      this.report(error, '暂时无法读取贡献解答。');
    } finally {
      this.loading.set(false);
    }
  }

  protected async remove(row: Contribution): Promise<void> {
    if (this.deleting() || !window.confirm('删除「' + row.title + '」？删除后读者将无法查看这份解答。')) return;
    this.deleting.set(true);
    this.error.set('');
    try {
      await this.questions.deleteSolution(row.question_id, row.id);
      this.rows.update((rows) => rows.filter((item) => item.id !== row.id));
      await this.load(this.page());
    } catch (error) {
      this.report(error, '删除失败，请稍后重试。');
    } finally {
      this.deleting.set(false);
    }
  }

  private report(error: unknown, fallback: string): void {
    if (!this.access.handle(error)) this.error.set(contributionError(error, fallback));
  }
}
