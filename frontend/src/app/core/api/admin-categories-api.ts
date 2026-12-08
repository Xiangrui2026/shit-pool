import { HttpClient } from '@angular/common/http';
import { Injectable, inject } from '@angular/core';
import { firstValueFrom, timeout } from 'rxjs';

import { Category } from './questions-api';

@Injectable({ providedIn: 'root' })
export class AdminCategoriesApi {
  private readonly http = inject(HttpClient);
  private readonly url = '/api/admin/categories';

  list(): Promise<Category[]> {
    return firstValueFrom(this.http.get<Category[]>(this.url).pipe(timeout(10000)));
  }

  save(id: number | null, name: string): Promise<Category> {
    const request = id === null
      ? this.http.post<Category>(this.url, { name })
      : this.http.patch<Category>(`${this.url}/${id}`, { name });
    return firstValueFrom(request.pipe(timeout(10000)));
  }

  delete(id: number): Promise<void> {
    return firstValueFrom(this.http.delete<void>(`${this.url}/${id}`).pipe(timeout(10000)));
  }
}
