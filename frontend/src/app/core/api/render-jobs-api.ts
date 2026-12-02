import { HttpClient } from '@angular/common/http';
import { Injectable, inject } from '@angular/core';
import { firstValueFrom, timeout } from 'rxjs';

import { ResultPage } from './result-page';

export type RenderStatus = 'queued' | 'running' | 'completed' | 'failed' | 'expired';
export type PaperFile = 'questions' | 'answers';

export interface RenderJob {
  id: string;
  title: string;
  status: RenderStatus;
  has_answers: boolean;
  error: string | null;
  created_at_ms: number;
  download_until_ms: number | null;
}

@Injectable({ providedIn: 'root' })
export class RenderJobsApi {
  private readonly http = inject(HttpClient);

  submit(title: string, questionIds: number[]): Promise<RenderJob> {
    return firstValueFrom(this.http.post<RenderJob>('/api/render-jobs', {
      title,
      question_ids: questionIds,
      template: 'ccho',
    }).pipe(timeout(10000)));
  }

  history(page: number): Promise<ResultPage<RenderJob>> {
    return firstValueFrom(this.http.get<ResultPage<RenderJob>>('/api/render-jobs', { params: { page } }).pipe(timeout(6000)));
  }

  retry(id: string): Promise<RenderJob> {
    return firstValueFrom(this.http.post<RenderJob>(this.jobUrl(id) + '/retry', null).pipe(timeout(10000)));
  }

  downloadUrl(id: string, file: PaperFile): string {
    return this.jobUrl(id) + '/files/' + file;
  }

  private jobUrl(id: string): string {
    return '/api/render-jobs/' + encodeURIComponent(id);
  }
}
