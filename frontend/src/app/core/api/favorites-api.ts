import { HttpClient } from '@angular/common/http';
import { Injectable, inject } from '@angular/core';
import { firstValueFrom, timeout } from 'rxjs';

import { ResultPage } from './result-page';

export interface FavoriteFolder {
  id: number;
  parent_id: number | null;
  name: string;
  fixed: boolean;
  saved: boolean;
}

export interface SavedQuestion {
  id: number;
  source: string | null;
  stem: string | null;
}

@Injectable({ providedIn: 'root' })
export class FavoritesApi {
  private readonly http = inject(HttpClient);
  private readonly url = '/api/me/folders';

  folders(questionId?: number): Promise<FavoriteFolder[]> {
    return firstValueFrom(this.http.get<FavoriteFolder[]>(this.url, {
      params: questionId === undefined ? {} : { question_id: questionId },
    }).pipe(timeout(6000)));
  }

  create(name: string, parentId: number | null): Promise<FavoriteFolder> {
    return firstValueFrom(this.http.post<FavoriteFolder>(this.url, { name, parent_id: parentId }).pipe(timeout(6000)));
  }

  rename(folder: number, name: string): Promise<void> {
    return firstValueFrom(this.http.patch<void>(this.url + '/' + folder, { name }).pipe(timeout(6000)));
  }

  delete(folder: number): Promise<void> {
    return firstValueFrom(this.http.delete<void>(this.url + '/' + folder).pipe(timeout(6000)));
  }

  questions(folder: number, page: number): Promise<ResultPage<SavedQuestion>> {
    return firstValueFrom(this.http.get<ResultPage<SavedQuestion>>(this.url + '/' + folder + '/questions', {
      params: { page },
    }).pipe(timeout(6000)));
  }

  setQuestion(folder: number, question: number, saved: boolean): Promise<void> {
    const path = this.url + '/' + folder + '/questions/' + question;
    const request = saved ? this.http.put<void>(path, null) : this.http.delete<void>(path);
    return firstValueFrom(request.pipe(timeout(6000)));
  }
}
