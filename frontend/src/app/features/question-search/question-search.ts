import { Component, ElementRef, computed, inject, signal, viewChild } from '@angular/core';

import { QueryFilters, Question, QuestionsApi, defaultQuestionFilters } from '../../core/api/questions-api';
import { LatexContent } from '../../shared/latex/latex-content';
import { QuestionRating } from '../../shared/question-rating/question-rating';
import { FavoritePicker } from '../favorites/favorite-picker';
import { QuestionDetail } from './question-detail';
import { QuestionFilters } from './question-filters';

type ResultState = 'loading' | 'ready' | 'error';

@Component({
  selector: 'app-question-search',
  imports: [QuestionFilters, LatexContent, QuestionDetail, QuestionRating, FavoritePicker],
  templateUrl: './question-search.html',
  styleUrl: './question-search.css',
})
export class QuestionSearch {
  private readonly api = inject(QuestionsApi);
  protected readonly filters = signal(defaultQuestionFilters());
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
    void this.runSearch();
  }

  protected apply(filters: QueryFilters): void {
    this.filters.set(filters);
    void this.runSearch();
  }

  protected goToPage(page: number): void {
    if (page < 1 || page > this.pageCount() || this.page() === page) return;

    const heading = this.resultsHeading().nativeElement;
    heading.focus({ preventScroll: true });
    heading.scrollIntoView({ block: 'start', behavior: 'instant' });
    void this.runSearch(page);
  }

  protected async runSearch(page = 1): Promise<void> {
    const id = ++this.requestId;
    this.page.set(page);
    this.resultState.set('loading');
    this.items.set([]);
    try {
      const result = await this.api.search(this.filters(), page);
      if (id !== this.requestId) return;

      const lastPage = Math.max(1, Math.ceil(result.total / result.page_size));
      if (result.page > lastPage) {
        await this.runSearch(lastPage);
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
}
