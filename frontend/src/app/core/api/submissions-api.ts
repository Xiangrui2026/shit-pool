import { HttpClient, HttpErrorResponse } from '@angular/common/http';
import { Injectable, inject } from '@angular/core';
import { firstValueFrom, timeout } from 'rxjs';

import { ResultPage } from './result-page';

export const SUBMISSION_MAX_MIB = 150;

export const submissionLabels = {
  queued: '已收到',
  processing: '整理中',
  review: '待管理员审核',
  published: '已发布',
  rejected: '未通过审核',
  failed: '整理失败',
} as const;

export interface SubmissionStatus {
  id: string;
  status: keyof typeof submissionLabels;
  question_count: number;
  published_ids: number[];
  error: string | null;
  created_at_ms: number;
}

export interface SubmissionQuestion {
  question: {
    category: string;
    source: string;
    original_number: number;
    tags: string;
    notes: string;
    stem: string;
  };
  solutions: { title: string; body: string; make_default: boolean }[];
}

@Injectable({ providedIn: 'root' })
export class SubmissionsApi {
  private readonly http = inject(HttpClient);
  private readonly admin = '/api/admin/submissions';

  submit(file: File) {
    return firstValueFrom(this.http.post<SubmissionStatus>('/api/submissions', file, {
      headers: { 'Content-Type': 'application/octet-stream' },
    }).pipe(timeout(630000)));
  }

  status(id: string) {
    return firstValueFrom(this.http.get<SubmissionStatus>('/api/submissions/' + id).pipe(timeout(8000)));
  }

  list(page: number, all: boolean) {
    return firstValueFrom(this.http.get<ResultPage<SubmissionStatus>>(this.admin, {
      params: { page, all },
    }).pipe(timeout(10000)));
  }

  review(id: string) {
    return firstValueFrom(this.http.get<{ id: string; questions: SubmissionQuestion[] }>(
      this.admin + '/' + id,
    ).pipe(timeout(12000)));
  }

  moderate(id: string, action: 'publish' | 'reject') {
    return firstValueFrom(this.http.post<{ published_ids: number[] } | null>(
      this.admin + '/' + id + '/' + action, null,
    ).pipe(timeout(45000)));
  }

  imageBase(id: string): string {
    return this.admin + '/' + id + '/images/';
  }
}

export function submissionError(error: unknown, fallback: string): string {
  if (!(error instanceof HttpErrorResponse)) return fallback;
  switch (error.error?.error) {
    case 'invalid_archive':
    case 'expected_archive': return '请选择有效的 ZIP、7z 或 RAR 文件。';
    case 'archive_too_large': return `压缩包最多 ${SUBMISSION_MAX_MIB} MiB。`;
    case 'submissions_queue_full': return '投稿队列繁忙，请稍后再试。';
    case 'upload_timeout': return '上传超时，请稍后重试。';
    case 'submission_not_found': return '找不到这条投稿，请检查回执。';
    case 'duplicate_questions': return '公开题库已存在相同题源和原题号。请核对后再处理，整包尚未发布。';
    case 'submission_not_reviewable': return '这条投稿的审核状态已变更，请刷新列表。';
    default: return fallback;
  }
}
