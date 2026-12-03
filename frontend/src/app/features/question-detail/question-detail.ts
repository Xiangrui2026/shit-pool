import { Location } from '@angular/common';
import { HttpErrorResponse } from '@angular/common/http';
import { Component, DOCUMENT, DestroyRef, computed, effect, inject, signal } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';

import { AdminQuestionsApi } from '../../core/api/admin-questions-api';
import { QuestionDetails, QuestionsApi, Solution } from '../../core/api/questions-api';
import { SiteAuth } from '../../core/api/site-auth';
import { positiveRouteNumber } from '../../core/routing/route-number';
import { LatexContent } from '../../shared/latex/latex-content';
import { QuestionRating } from '../../shared/question-rating/question-rating';
import { DraftPicker } from '../compose/draft-picker';
import { FavoritePicker } from '../favorites/favorite-picker';
import { QuestionSolutions } from './question-solutions';

const BACK_LABELS = new Map([
  ['/', '返回排行榜'],
  ['/search', '返回查石'],
  ['/papers', '返回套题'],
  ['/favorites', '返回收藏'],
]);

@Component({
  selector: 'app-question-detail',
  imports: [LatexContent, QuestionRating, FavoritePicker, DraftPicker, RouterLink, QuestionSolutions],
  templateUrl: './question-detail.html',
  styleUrl: './question-detail.css',
})
export class QuestionDetail {
  private readonly api = inject(QuestionsApi);
  private readonly admin = inject(AdminQuestionsApi);
  private readonly auth = inject(SiteAuth);
  private readonly document = inject(DOCUMENT);
  private readonly router = inject(Router);
  private readonly location = inject(Location);
  private readonly lifetime = inject(DestroyRef);
  private readonly params = toSignal(inject(ActivatedRoute).paramMap, { requireSync: true });
  protected readonly questionId = computed(() => positiveRouteNumber(this.params().get('id')));
  protected readonly question = signal<QuestionDetails | null>(null);
  protected readonly status = signal<'loading' | 'ready' | 'missing' | 'error'>('loading');
  protected readonly exporting = signal(false);
  protected readonly exportError = signal('');
  protected readonly canEdit = signal(false);
  protected readonly back = computed(() => {
    this.params();
    const state = this.router.currentNavigation()?.extras.state ?? this.location.getState() as { questionFrom?: unknown };
    const from = state?.['questionFrom'];
    if (typeof from === 'string') {
      const path = from.split(/[?#]/, 1)[0];
      const label = BACK_LABELS.get(path) ?? (/^\/forum\/posts\/\d+$/.test(path) ? '返回帖子' : undefined);
      if (label) return { label, url: this.router.parseUrl(from) };
    }
    return { label: '返回查石', url: this.router.parseUrl('/search') };
  });
  protected readonly solutions = computed<Solution[]>(() => {
    const question = this.question();
    return question?.solutions ?? (question?.answer.trim()
      ? [{ id: 0, title: '答案', body: question.answer, is_default: true }]
      : []);
  });
  private pendingDetail = 0;
  private pendingExport = 0;

  constructor() {
    effect(() => {
      const id = this.questionId();
      this.pendingExport++;
      this.exporting.set(false);
      this.exportError.set('');
      void this.load(id);
    });
    effect((onCleanup) => {
      this.canEdit.set(false);
      if (!this.questionId() || this.auth.state() !== 'signed-in') return;
      let current = true;
      onCleanup(() => { current = false; });
      void this.admin.check().then(() => {
        if (current && this.auth.state() === 'signed-in') this.canEdit.set(true);
      }).catch(() => undefined);
    });
  }

  protected async load(id = this.questionId(), refresh = false): Promise<void> {
    const request = ++this.pendingDetail;
    if (!refresh) this.question.set(null);
    if (id === null) {
      this.status.set('missing');
      return;
    }
    this.status.set('loading');
    try {
      const question = await this.api.detail(id);
      if (request !== this.pendingDetail || this.lifetime.destroyed || this.questionId() !== id) return;
      this.question.set(question);
      this.status.set('ready');
    } catch (error) {
      if (request !== this.pendingDetail || this.lifetime.destroyed || this.questionId() !== id) return;
      if (error instanceof HttpErrorResponse && error.status === 404) {
        this.question.set(null);
        this.status.set('missing');
      } else {
        this.status.set('error');
      }
    }
  }

  protected async download(id: number): Promise<void> {
    const request = ++this.pendingExport;
    this.exporting.set(true);
    this.exportError.set('');
    try {
      const file = await this.api.export(id);
      if (!this.exportCurrent(request, id)) return;
      if (file.type !== 'application/zip') throw new Error('Expected a ZIP archive');
      const url = URL.createObjectURL(file);
      const anchor = this.document.createElement('a');
      anchor.href = url;
      anchor.download = 'question-' + id + '.zip';
      anchor.click();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
    } catch {
      if (this.exportCurrent(request, id)) this.exportError.set('无法导出，请稍后重试。');
    } finally {
      if (this.exportCurrent(request, id)) this.exporting.set(false);
    }
  }

  private exportCurrent(request: number, id: number): boolean {
    return request === this.pendingExport && !this.lifetime.destroyed && this.questionId() === id;
  }
}
