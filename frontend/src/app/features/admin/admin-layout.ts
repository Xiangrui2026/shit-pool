import { Component, effect, inject } from '@angular/core';
import { RouterLink, RouterLinkActive, RouterOutlet } from '@angular/router';

import { SiteAuth } from '../../core/api/site-auth';
import { AdminAccess } from './admin-access';

@Component({
  imports: [RouterLink, RouterLinkActive, RouterOutlet],
  providers: [AdminAccess],
  templateUrl: './admin-layout.html',
  styleUrl: './admin-layout.css',
})
export class AdminLayout {
  protected readonly auth = inject(SiteAuth);
  protected readonly access = inject(AdminAccess);

  constructor() {
    effect(() => {
      if (this.auth.state() === 'signed-in') void this.access.check();
    });
  }
}
