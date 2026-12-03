import { Component, DestroyRef, ElementRef, computed, effect, inject, signal, viewChild } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';

import { QueryFilters, Question, QuestionsApi } from '../../core/api/questions-api';
import { positiveRouteNumber } from '../../core/routing/route-number';
import { LatexContent } from '../../shared/latex/latex-content';
import { QuestionRating } from '../../shared/question-rating/question-rating';
import { FavoritePicker } from '../favorites/favorite-picker';
import { QuestionFilters } from './question-filters';

type ResultState = 'loading' | 'ready' | 'error';

@Component({
  selector: 'app-question-search',
  imports: [QuestionFilters, LatexContent, RouterLink, QuestionRating, FavoritePicker],
  templateUrl: './question-search.html',
  styleUrl: './question-search.css',
})
export class QuestionSearch {
  private readonly api = inject(QuestionsApi);
  private readonly lifetime = inject(DestroyRef);
  private readonly route = inject(ActivatedRoute);
  protected readonly router = inject(Router);
  private readonly params = toSignal(this.route.queryParamMap, { requireSync: true });
  protected readonly filters = computed<QueryFilters>(() => {
    const params = this.params();
    return {
      keyword: (params.get('q') ?? '').trim().slice(0, 120),
      category: positiveRouteNumber(params.get('category_id')),
      tags: [...new Set((params.get('tags') ?? '').split(',').map((tag) => tag.trim()).filter(Boolean))],
      tagMatch: params.get('tag_match') === 'all' ? 'all' : 'any',
    };
  });
  protected readonly items = signal<Question[]>([]);
  protected readonly resultState = signal<ResultState>('loading');
  protected readonly page = signal(1);
  protected readonly pageSize = signal(10);
  protected readonly total = signal(0);
  protected readonly pageCount = computed(() => Math.ceil(this.total() / this.pageSize()));
  protected readonly visiblePages = computed(() => {
    const count = this.pageCount();
    const start = Math.max(1, Math.min(this.page() - 2, count - 4));
    return Array.from({ length: Math.min(count, 5) }, (_, index) => start + index);
  });
  private readonly resultsHeading = viewChild.required<ElementRef<HTMLElement>>('resultsHeading');
  private requestId = 0;

  constructor() {
    effect(() => { void this.runSearch(positiveRouteNumber(this.params().get('page')) ?? 1); });
  }

  protected apply(filters: QueryFilters): void {
    void this.router.navigate([], {
      relativeTo: this.route,
      queryParams: {
        q: filters.keyword || null,
        category_id: filters.category,
        tags: filters.tags.join(',') || null,
        tag_match: filters.tagMatch === 'all' ? 'all' : null,
        page: null,
      },
      queryParamsHandling: 'merge',
      replaceUrl: true,
    });
  }

  protected goToPage(page: number): void {
    if (page < 1 || page > this.pageCount() || this.page() === page) return;

    const heading = this.resultsHeading().nativeElement;
    heading.focus({ preventScroll: true });
    void this.setPage(page).then((navigated) => {
      if (navigated && !this.lifetime.destroyed) heading.scrollIntoView({ block: 'start', behavior: 'instant' });
    });
  }

  protected async runSearch(page = 1): Promise<void> {
    const id = ++this.requestId;
    this.page.set(page);
    this.resultState.set('loading');
    this.items.set([]);
    try {
      const result = await this.api.search(this.filters(), page);
      if (id !== this.requestId || this.lifetime.destroyed) return;

      const lastPage = Math.max(1, Math.ceil(result.total / result.page_size));
      if (result.page > lastPage) {
        await this.setPage(lastPage);
        return;
      }

      this.items.set(result.items);
      this.page.set(result.page);
      this.pageSize.set(result.page_size);
      this.total.set(result.total);
      this.resultState.set('ready');
    } catch {
      if (id === this.requestId) this.resultState.set('error');
    }
  }

  private setPage(page: number): Promise<boolean> {
    return this.router.navigate([], {
      relativeTo: this.route,
      queryParams: { page: page === 1 ? null : page },
      queryParamsHandling: 'merge',
      replaceUrl: true,
    });
  }
}
