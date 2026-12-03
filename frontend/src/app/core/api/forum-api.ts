import { HttpClient, HttpErrorResponse, HttpParams } from '@angular/common/http';
import { Injectable, inject } from '@angular/core';
import { firstValueFrom, timeout } from 'rxjs';

import { TagMatch } from './questions-api';
import { ResultPage } from './result-page';

export interface BoardInput {
  name: string;
  description: string;
  position: number;
  archived: boolean;
}

export interface ForumBoard extends BoardInput {
  id: number;
}

export interface ForumPostRow {
  id: number;
  board_id: number;
  board: string;
  author: string;
  title: string;
  excerpt: string;
  tags: string[];
  active_at_ms: number;
  locked: boolean;
  hidden: boolean;
  reply_count: number;
}

export interface ForumQuestion {
  id: number;
  source: string | null;
  original_number: number | null;
}

export interface ForumPost {
  id: number;
  board_id: number;
  board: string;
  archived: boolean;
  author: string;
  title: string;
  body: string;
  tags: string[];
  created_at_ms: number;
  locked: boolean;
  can_edit: boolean;
  questions: ForumQuestion[];
}

export interface PostInput {
  board_id: number;
  title: string;
  body: string;
  tags: string[];
  question_ids: number[];
}

export interface ForumReply {
  id: number;
  author: string;
  body: string;
  created_at_ms: number;
}

export type SearchScope = 'all' | 'title' | 'body';

export interface ForumFilters {
  page: number;
  board?: number;
  question?: number;
  q?: string;
  scope?: SearchScope;
  tags?: string[];
  tag_match?: TagMatch;
  hidden?: boolean;
}

type Moderation = Partial<Pick<ForumPostRow, 'board_id' | 'hidden' | 'locked'>>;

@Injectable({ providedIn: 'root' })
export class ForumApi {
  private readonly http = inject(HttpClient);
  private readonly postsUrl = '/api/forum/posts';
  private readonly adminUrl = '/api/admin/forum';

  boards() {
    return this.fetch<ForumBoard[]>('/api/forum/boards');
  }

  tags() {
    return this.fetch<{ name: string; post_count: number }[]>('/api/forum/tags');
  }

  posts(filters: ForumFilters, admin = false) {
    const { tags, ...fields } = filters;
    let params = new HttpParams();
    for (const [key, value] of Object.entries(fields)) {
      if (value !== undefined && value !== '') params = params.set(key, value);
    }
    if (tags?.length) params = params.set('tags', tags.join(','));
    return this.fetch<ResultPage<ForumPostRow>>(admin ? this.adminUrl + '/posts' : this.postsUrl, params);
  }

  detail(id: number, admin = false) {
    return this.fetch<ForumPost>((admin ? this.adminUrl + '/posts' : this.postsUrl) + '/' + id);
  }

  replies(id: number, page: number) {
    return this.fetch<ResultPage<ForumReply>>(this.postsUrl + '/' + id + '/replies', new HttpParams().set('page', page));
  }

  savePost(id: number | undefined, input: PostInput) {
    return this.save<{ id: number }>(this.postsUrl, id, input);
  }

  addReply(id: number, body: string) {
    return this.save<ForumReply>(this.postsUrl + '/' + id + '/replies', undefined, { body });
  }

  deletePost(id: number) {
    return firstValueFrom(this.http.delete<void>(this.postsUrl + '/' + id).pipe(timeout(10000)));
  }

  saveBoard(id: number | undefined, input: BoardInput) {
    return this.save<ForumBoard>(this.adminUrl + '/boards', id, input);
  }

  moderate(id: number, input: Moderation) {
    return this.save<void>(this.adminUrl + '/posts', id, input);
  }

  private fetch<T>(url: string, params?: HttpParams): Promise<T> {
    return firstValueFrom(this.http.get<T>(url, { params }).pipe(timeout(10000)));
  }

  private save<T>(url: string, id: number | undefined, body: object): Promise<T> {
    const request = id === undefined ? this.http.post<T>(url, body) : this.http.patch<T>(url + '/' + id, body);
    return firstValueFrom(request.pipe(timeout(10000)));
  }
}

export function forumId(value: string | null | undefined): number | undefined {
  if (!value || !/^\d+$/.test(value)) return undefined;
  const number = Number(value);
  return number > 0 && number <= 2147483647 ? number : undefined;
}

export function forumError(error: unknown, fallback: string): string {
  if (!(error instanceof HttpErrorResponse)) return fallback;
  switch (error.error?.error) {
    case 'invalid_forum_questions': return '部分关联题目已下架，请移除后再试。';
    case 'invalid_forum_tags': return '最多 10 个标签，每个标签最多 40 字。';
    case 'invalid_forum_body': return '请检查正文是否为空或超出长度限制。';
    case 'forum_board_archived': return '该板块已归档。';
    case 'forum_replies_locked': return '此帖已关闭回复。';
    case 'forum_board_name_taken': return '已有同名板块。';
    case 'forum_not_found': return '帖子或板块不存在，或已被隐藏。';
    default: return fallback;
  }
}
