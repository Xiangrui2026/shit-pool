import { DatePipe } from '@angular/common';
import { Component, DestroyRef, effect, inject, signal } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';
import { HttpErrorResponse } from '@angular/common/http';

import { ForumApi, ForumPost, ForumReply, forumError, forumId } from '../../core/api/forum-api';
import { SiteAuth } from '../../core/api/site-auth';
import { MarkdownContent } from '../../shared/markdown/markdown-content';
import { UserAvatar } from '../../shared/user-avatar/user-avatar';
import { QuestionDetail } from '../question-search/question-detail';

@Component({
  imports: [DatePipe, RouterLink, MarkdownContent, QuestionDetail, UserAvatar],
  templateUrl: './forum-detail.html',
  styleUrls: ['./forum.css', './forum-detail.css'],
})
export class ForumDetail {
  private readonly api = inject(ForumApi);
  private readonly router = inject(Router);
  private readonly route = inject(ActivatedRoute);
  private readonly lifetime = inject(DestroyRef);
  private readonly params = toSignal(this.route.paramMap, { requireSync: true });
  protected readonly auth = inject(SiteAuth);
  protected readonly post = signal<ForumPost | null>(null);
  protected readonly replies = signal<ForumReply[]>([]);
  protected readonly hasNext = signal(false);
  protected readonly page = signal(1);
  protected readonly loading = signal(true);
  protected readonly repliesLoading = signal(false);
  protected readonly busy = signal(false);
  protected readonly confirming = signal(false);
  protected readonly error = signal('');
  protected readonly replyError = signal('');
  private postRequest = 0;
  private repliesRequest = 0;

  constructor() {
    effect(() => {
      const id = forumId(this.params().get('id'));
      if (this.auth.state() === 'checking') return;
      void this.load(id);
      if (id) void this.loadReplies(id, 1);
    });
  }

  protected async load(id: number | undefined): Promise<void> {
    const request = ++this.postRequest;
    this.loading.set(true);
    this.error.set('');
    this.post.set(null);
    this.confirming.set(false);
    try {
      if (!id) throw new Error();
      const post = await this.api.detail(id);
      if (request === this.postRequest) this.post.set(post);
    } catch (error) {
      if (request === this.postRequest) this.error.set(forumError(error, '暂时无法读取该帖子。'));
    } finally {
      if (request === this.postRequest) this.loading.set(false);
    }
  }

  protected async loadReplies(id: number, page: number): Promise<void> {
    const request = ++this.repliesRequest;
    this.repliesLoading.set(true);
    this.replyError.set('');
    try {
      const result = await this.api.replies(id, page);
      if (request !== this.repliesRequest) return;
      this.replies.set(result.items);
      this.hasNext.set(result.has_next);
      this.page.set(page);
    } catch {
      if (request === this.repliesRequest) this.replyError.set('暂时无法读取回复。');
    } finally {
      if (request === this.repliesRequest) this.repliesLoading.set(false);
    }
  }

  protected async reply(event: SubmitEvent, id: number, field: HTMLTextAreaElement): Promise<void> {
    event.preventDefault();
    const body = field.value;
    if (!body.trim() || this.busy()) return;
    this.busy.set(true);
    this.replyError.set('');
    try {
      await this.api.addReply(id, body);
      if (this.lifetime.destroyed || this.post()?.id !== id) return;
      field.value = '';
      await this.loadReplies(id, this.page());
    } catch (error) {
      this.failure(error, '暂时无法确认回复是否已发布。');
    } finally {
      this.busy.set(false);
    }
  }

  protected async remove(id: number): Promise<void> {
    if (this.busy() || !this.confirming() || !this.post()?.can_edit) return;
    this.busy.set(true);
    this.replyError.set('');
    try {
      await this.api.deletePost(id);
      if (!this.lifetime.destroyed) await this.router.navigateByUrl('/forum');
    } catch (error) {
      this.failure(error, '暂时无法删除帖子。');
    } finally {
      this.busy.set(false);
    }
  }

  private failure(error: unknown, fallback: string): void {
    if (this.lifetime.destroyed) return;
    if (error instanceof HttpErrorResponse && error.status === 401) this.auth.expire();
    this.replyError.set(forumError(error, fallback));
  }
}
