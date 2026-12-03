import { DatePipe } from '@angular/common';
import { Component, computed, effect, inject, signal } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, Params, Router, RouterLink } from '@angular/router';

import { ForumApi, ForumBoard, ForumFilters, ForumPostRow, forumId } from '../../core/api/forum-api';
import { Tag } from '../../core/api/questions-api';
import { UserAvatar } from '../../shared/user-avatar/user-avatar';
import { TagFilter } from '../question-search/tag-filter';

@Component({
  imports: [RouterLink, DatePipe, TagFilter, UserAvatar],
  templateUrl: './forum-list.html',
  styleUrls: ['./forum.css', './forum-list.css'],
})
export class ForumList {
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  private readonly api = inject(ForumApi);
  private readonly params = toSignal(this.route.queryParamMap, { requireSync: true });
  private request = 0;
  protected readonly boards = signal<ForumBoard[]>([]);
  protected readonly boardError = signal(false);
  protected readonly rows = signal<ForumPostRow[]>([]);
  protected readonly hasNext = signal(false);
  protected readonly loading = signal(true);
  protected readonly error = signal(false);
  protected readonly tags = signal<Tag[]>([]);
  protected readonly tagState = signal<'loading' | 'ready' | 'error'>('loading');
  protected readonly filters = computed(() => {
    const params = this.params();
    const scope = params.get('scope');
    return {
      board: forumId(params.get('board')),
      question: forumId(params.get('question')),
      q: (params.get('q') ?? '').slice(0, 120),
      scope: scope === 'title' || scope === 'body' ? scope : 'all',
      tags: [...new Set((params.get('tags') ?? '').split(',').map((tag) => tag.trim()).filter((tag) => tag && tag.length <= 40))].slice(0, 10),
      tag_match: params.get('tag_match') === 'all' ? 'all' : 'any',
      page: Math.min(10_000, forumId(params.get('page')) ?? 1),
    } satisfies ForumFilters;
  });
  protected readonly selectedBoard = computed(() => this.boards().find((board) => board.id === this.filters().board));
  protected readonly composerParams = computed(() => ({
    question: this.filters().question,
    board: this.selectedBoard()?.archived ? undefined : this.filters().board,
  }));

  constructor() {
    void this.loadBoards();
    void this.loadTags();
    effect(() => { void this.load(this.filters()); });
  }

  protected async loadBoards(): Promise<void> {
    this.boardError.set(false);
    try { this.boards.set(await this.api.boards()); }
    catch { this.boardError.set(true); }
  }

  protected async loadTags(): Promise<void> {
    this.tagState.set('loading');
    try {
      this.tags.set((await this.api.tags()).map(({ name, post_count }) => ({ name, question_count: post_count })));
      this.tagState.set('ready');
    } catch {
      this.tagState.set('error');
    }
  }

  protected async load(filters: ForumFilters): Promise<void> {
    const request = ++this.request;
    this.loading.set(true);
    this.error.set(false);
    try {
      const result = await this.api.posts(filters);
      if (request !== this.request) return;
      this.rows.set(result.items);
      this.hasNext.set(result.has_next);
    } catch {
      if (request === this.request) this.error.set(true);
    } finally {
      if (request === this.request) this.loading.set(false);
    }
  }

  protected search(event: Event, keyword: string, scope: string): void {
    event.preventDefault();
    this.update({ q: keyword.trim() || null, scope: scope === 'all' ? null : scope });
  }

  protected toggleTag(tag: string): void {
    const tags = this.filters().tags;
    const next = tags.includes(tag) ? tags.filter((name) => name !== tag) : [...tags, tag];
    if (next.length <= 10) this.update({ tags: next.join(',') || null });
  }

  protected update(params: Params): void {
    void this.router.navigate([], { relativeTo: this.route, queryParams: { page: null, ...params }, queryParamsHandling: 'merge' });
  }
}
