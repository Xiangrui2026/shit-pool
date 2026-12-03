import { Component, input, signal } from '@angular/core';

@Component({
  selector: 'app-user-avatar',
  host: { 'aria-hidden': 'true', '[style.--avatar-size.px]': 'size()' },
  template: `
    <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round">
      <circle cx="12" cy="8" r="3.25" />
      <path d="M5.5 19v-1.25A4.75 4.75 0 0 1 10.25 13h3.5a4.75 4.75 0 0 1 4.75 4.75V19" />
    </svg>
    @if (source(); as url) {
      <img [src]="url" alt="" [width]="size()" [height]="size()" [attr.loading]="lazy() ? 'lazy' : null"
        [class.pending]="ready() !== url" (load)="ready.set(url)" (error)="ready.set(null)" />
    }
  `,
  styles: `
    :host { position: relative; display: inline-grid; flex: none; place-items: center; overflow: hidden;
      width: var(--avatar-size, 30px); height: var(--avatar-size, 30px); border-radius: 50%;
      background: var(--avatar-bg, #eee5fa); color: var(--avatar-color, #6744a2); }
    img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; }
    img.pending { opacity: 0; }
  `,
})
export class UserAvatar {
  readonly source = input<string>();
  readonly size = input(30);
  readonly lazy = input(true);
  protected readonly ready = signal<string | null>(null);
}
