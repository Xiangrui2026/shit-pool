import { HttpErrorResponse } from '@angular/common/http';
import { Component, DestroyRef, effect, inject, input, output, signal } from '@angular/core';

import { ContributionsApi, contributionError } from '../../core/api/contributions-api';
import { Solution } from '../../core/api/questions-api';
import { SiteAuth } from '../../core/api/site-auth';
import { LatexContent } from '../../shared/latex/latex-content';
import { ContributionEditor } from './contribution-editor';

@Component({
  selector: 'app-question-solutions',
  imports: [LatexContent, ContributionEditor],
  templateUrl: './question-solutions.html',
  styleUrl: './question-solutions.css',
})
export class QuestionSolutions {
  readonly questionId = input.required<number>();
  readonly solutions = input.required<Solution[]>();
  readonly refreshFailed = input(false);
  readonly changed = output<void>();
  protected readonly auth = inject(SiteAuth);
  private readonly api = inject(ContributionsApi);
  private readonly lifetime = inject(DestroyRef);
  protected readonly owning = signal<ReadonlySet<number>>(new Set());
  protected readonly editor = signal(false);
  protected readonly confirming = signal<number | null>(null);
  protected readonly removing = signal(false);
  protected readonly notice = signal('');
  protected readonly error = signal('');
  private ownershipRequest = 0;

  constructor() {
    effect(() => {
      const id = this.questionId();
      const signedIn = this.auth.state() === 'signed-in';
      this.ownershipRequest++;
      this.owning.set(new Set());
      this.editor.set(false);
      this.confirming.set(null);
      if (signedIn) void this.refreshOwnership(id);
    });
  }

  protected openEditor(): void {
    this.editor.set(true);
    this.error.set('');
    this.notice.set('');
  }

  protected published(): void {
    this.editor.set(false);
    this.notice.set('解答已发布。');
    this.refresh();
  }

  protected async remove(id: number): Promise<void> {
    if (this.confirming() !== id || this.removing()) return;
    this.removing.set(true);
    this.error.set('');
    this.notice.set('');
    try {
      await this.api.remove(this.questionId(), id);
      if (this.lifetime.destroyed) return;
      this.confirming.set(null);
      this.notice.set('解答已删除。');
      this.refresh();
    } catch (error) {
      if (this.lifetime.destroyed) return;
      if (error instanceof HttpErrorResponse && error.status === 401) this.auth.expire();
      else this.error.set(contributionError(error, '未能确认解答是否已删除，请刷新后重试。'));
    } finally {
      this.removing.set(false);
    }
  }

  protected refresh(): void {
    this.changed.emit();
    if (this.auth.state() === 'signed-in') void this.refreshOwnership(this.questionId());
  }

  private async refreshOwnership(id: number): Promise<void> {
    const request = ++this.ownershipRequest;
    try {
      const ids = await this.api.own(id);
      if (request === this.ownershipRequest && !this.lifetime.destroyed) this.owning.set(new Set(ids));
    } catch {
      if (request === this.ownershipRequest) this.owning.set(new Set());
    }
  }
}
