import { HttpClient } from '@angular/common/http';
import { Injectable, inject } from '@angular/core';
import { firstValueFrom, timeout } from 'rxjs';

import { RenderJob } from './render-jobs-api';

export const PAPER_LIMIT = 40;

export interface DraftSummary {
  id: number;
  title: string;
  question_count: number;
}

export interface DraftItem {
  id: number;
  source: string | null;
  stem: string | null;
}

export interface PaperDraft {
  id: number;
  title: string;
  version: number;
  items: DraftItem[];
}

interface DraftPatch {
  title?: string;
  question_ids?: number[];
}

interface RenderedDraft {
  job: RenderJob;
  draft: PaperDraft;
}

@Injectable({ providedIn: 'root' })
export class PaperDraftsApi {
  private readonly http = inject(HttpClient);
  private readonly url = '/api/compose-drafts';

  list(): Promise<DraftSummary[]> {
    return firstValueFrom(this.http.get<DraftSummary[]>(this.url).pipe(timeout(6000)));
  }

  get(id: number): Promise<PaperDraft> {
    return firstValueFrom(this.http.get<PaperDraft>(this.url + '/' + id).pipe(timeout(6000)));
  }

  create(title: string, questionIds: readonly number[] = []): Promise<DraftSummary> {
    return firstValueFrom(this.http.post<DraftSummary>(this.url, { title, question_ids: questionIds }).pipe(timeout(6000)));
  }

  add(id: number, questionIds: readonly number[], sourceTitle?: string): Promise<DraftSummary> {
    return firstValueFrom(this.http.post<DraftSummary>(this.url + '/' + id + '/questions', {
      question_ids: questionIds,
      source_title: sourceTitle,
    }).pipe(timeout(6000)));
  }

  update(draft: PaperDraft, patch: DraftPatch): Promise<PaperDraft> {
    return firstValueFrom(this.http.patch<PaperDraft>(this.url + '/' + draft.id, {
      version: draft.version,
      ...patch,
    }).pipe(timeout(6000)));
  }

  delete(draft: PaperDraft): Promise<void> {
    return firstValueFrom(this.http.delete<void>(this.url + '/' + draft.id, {
      params: { version: draft.version },
    }).pipe(timeout(6000)));
  }

  render(draft: PaperDraft, title: string): Promise<RenderedDraft> {
    return firstValueFrom(this.http.post<RenderedDraft>(this.url + '/' + draft.id + '/render', {
      version: draft.version,
      title,
    }).pipe(timeout(10000)));
  }
}
