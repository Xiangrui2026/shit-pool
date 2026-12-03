import { inject } from '@angular/core';
import { CanActivateFn } from '@angular/router';

import { SiteAuth } from './site-auth';

export function isLoginFailure(value: string | null | undefined): boolean {
  return value === 'failed' || value === 'unavailable';
}

export const requireAccount: CanActivateFn = async (route, state) => {
  const auth = inject(SiteAuth);
  await auth.check();
  if (auth.state() === 'signed-out' && !isLoginFailure(route.queryParamMap.get('login'))) {
    auth.redirectToLogin(state.url);
    return false;
  }
  return true;
};
