import { HttpClient } from '@angular/common/http';
import { Injectable, inject } from '@angular/core';
import { firstValueFrom, timeout } from 'rxjs';

import { ResultPage } from './result-page';

export interface AccessToken {
  id: number;
  name: string;
  created_at_ms: number;
  expires_at_ms: number;
  expired: boolean;
  revoked: boolean;
}

export interface IssuedAccessToken extends AccessToken {
  token: string;
}

@Injectable({ providedIn: 'root' })
export class AccessTokensApi {
  private readonly http = inject(HttpClient);
  private readonly url = '/api/me/access-tokens';

  list(page: number) {
    return firstValueFrom(this.http.get<ResultPage<AccessToken>>(this.url, { params: { page } }).pipe(timeout(10000)));
  }

  issue(name: string, days: number) {
    return firstValueFrom(this.http.post<IssuedAccessToken>(this.url, { name, days }).pipe(timeout(15000)));
  }

  revoke(id: number) {
    return firstValueFrom(this.http.delete<void>(this.url + '/' + id).pipe(timeout(10000)));
  }
}
