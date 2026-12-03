import { HttpClient } from '@angular/common/http';
import { Injectable, inject } from '@angular/core';
import { firstValueFrom, timeout } from 'rxjs';

import { QueryFilters, QuestionDetails, SearchPage, questionSearchParams } from './questions-api';

export interface QuestionEdit {
  category: string;
  source: string;
  original_number: number | null;
  stem: string;
  notes: string;
  tags: string;
}

export interface SolutionEdit {
  title: string;
  body: string;
  make_default: boolean;
}

@Injectable({ providedIn: 'root' })
export class AdminQuestionsApi {
  private readonly http = inject(HttpClient);
  private readonly path = '/api/admin/questions';

  check(): Promise<void> {
    return firstValueFrom(this.http.get<void>('/api/admin/check').pipe(timeout(10000)));
  }

  search(filters: QueryFilters, page: number): Promise<SearchPage> {
    return firstValueFrom(this.http.get<SearchPage>(this.path, { params: questionSearchParams(filters, page) }).pipe(timeout(10000)));
  }

  get(id: number): Promise<QuestionDetails> {
    return firstValueFrom(this.http.get<QuestionDetails>(this.path + '/' + id).pipe(timeout(10000)));
  }

  save(id: number | undefined, form: QuestionEdit): Promise<{ id: number }> {
    const request = id === undefined
      ? this.http.post<{ id: number }>(this.path, form)
      : this.http.patch<{ id: number }>(this.path + '/' + id, form);
    return firstValueFrom(request.pipe(timeout(10000)));
  }

  delete(id: number): Promise<{ id: number }> {
    return firstValueFrom(this.http.delete<{ id: number }>(this.path + '/' + id).pipe(timeout(10000)));
  }

  saveSolution(question: number, id: number | null, form: Partial<SolutionEdit>): Promise<{ id: number }> {
    const path = this.path + '/' + question + '/solutions';
    const request = id === null
      ? this.http.post<{ id: number }>(path, form)
      : this.http.patch<{ id: number }>(path + '/' + id, form);
    return firstValueFrom(request.pipe(timeout(10000)));
  }

  deleteSolution(question: number, id: number): Promise<{ id: number }> {
    return firstValueFrom(this.http.delete<{ id: number }>(this.path + '/' + question + '/solutions/' + id).pipe(timeout(10000)));
  }
}
