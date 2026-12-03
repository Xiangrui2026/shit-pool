import { DatePipe } from '@angular/common';
import { Component, inject, signal } from '@angular/core';

import { ForumApi, ForumBoard, ForumPost, ForumPostRow, forumError } from '../../core/api/forum-api';
import { MarkdownContent } from '../../shared/markdown/markdown-content';
import { AdminAccess } from './admin-access';

@Component({
  imports: [DatePipe, MarkdownContent],
  templateUrl: './forum-posts-admin.html',
  styleUrls: ['../forum/forum.css', './forum-admin.css'],
})
export class ForumPostsAdmin {
  private readonly api = inject(ForumApi);
  private readonly access = inject(AdminAccess);
  private filters: { q?: string; board?: number; hidden?: boolean } = {};
  private listRequest = 0;
  private detailRequest = 0;
  protected readonly boards = signal<ForumBoard[]>([]);
  protected readonly rows = signal<ForumPostRow[]>([]);
  protected readonly detail = signal<ForumPost | null>(null);
  protected readonly inspected = signal<number | null>(null);
  protected readonly page = signal(1);
  protected readonly hasNext = signal(false);
  protected readonly loading = signal(false);
  protected readonly busy = signal(false);
  protected readonly error = signal('');

  constructor() {
    void this.loadBoards();
    void this.load(1);
  }

  private async loadBoards(): Promise<void> {
    try { this.boards.set(await this.api.boards()); }
    catch (error) { this.report(error, '暂时无法读取板块。'); }
  }

  protected search(event: Event, keyword: string, board: string, status: string): void {
    event.preventDefault();
    this.filters = {
      q: keyword.trim() || undefined,
      board: Number(board) || undefined,
      hidden: status ? status === 'hidden' : undefined,
    };
    void this.load(1);
  }

  protected async load(page: number): Promise<void> {
    const request = ++this.listRequest;
    this.loading.set(true);
    this.error.set('');
    this.inspected.set(null);
    this.detailRequest++;
    try {
      const result = await this.api.posts({ ...this.filters, page }, true);
      if (request !== this.listRequest) return;
      this.rows.set(result.items);
      this.hasNext.set(result.has_next);
      this.page.set(page);
    } catch (error) {
      if (request === this.listRequest) this.report(error, '暂时无法读取帖子。');
    } finally {
      if (request === this.listRequest) this.loading.set(false);
    }
  }

  protected async inspect(id: number): Promise<void> {
    const request = ++this.detailRequest;
    this.detail.set(null);
    this.inspected.set(this.inspected() === id ? null : id);
    if (this.inspected() === null) return;
    try {
      const post = await this.api.detail(id, true);
      if (request === this.detailRequest) this.detail.set(post);
    } catch (error) {
      if (request !== this.detailRequest) return;
      this.inspected.set(null);
      this.report(error, '暂时无法读取正文。');
    }
  }

  protected async edit(id: number, input: { board_id?: number; locked?: boolean; hidden?: boolean }): Promise<void> {
    if (this.busy()) return;
    this.busy.set(true);
    try {
      await this.api.moderate(id, input);
      await this.load(this.page());
    } catch (error) {
      this.report(error, '操作失败，请稍后重试。');
    } finally {
      this.busy.set(false);
    }
  }

  private report(error: unknown, fallback: string): void {
    if (!this.access.handle(error)) this.error.set(forumError(error, fallback));
  }
}
