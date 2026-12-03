import { Component, computed, inject, input, linkedSignal, output, signal } from '@angular/core';

import { Category, QueryFilters, QuestionsApi, Tag, defaultQuestionFilters } from '../../core/api/questions-api';
import { CategorySidebar } from './category-sidebar';
import { TagFilter } from './tag-filter';

type State = 'loading' | 'ready' | 'error';

@Component({
  selector: 'app-question-filters',
  imports: [CategorySidebar, TagFilter],
  templateUrl: './question-filters.html',
  styleUrl: './question-filters.css',
})
export class QuestionFilters {
  readonly filters = input.required<QueryFilters>();
  readonly allowId = input(false);
  readonly changed = output<QueryFilters>();
  readonly openId = output<number>();
  private readonly api = inject(QuestionsApi);
  protected readonly categories = signal<Category[]>([]);
  protected readonly tags = signal<Tag[]>([]);
  protected readonly categoryState = signal<State>('loading');
  protected readonly tagState = signal<State>('loading');
  private readonly keyword = computed(() => this.filters().keyword);
  protected readonly draft = linkedSignal(this.keyword);
  readonly categoryLabel = computed(() =>
    this.categories().find(({ id }) => id === this.filters().category)?.name ?? '全部分类',
  );
  protected readonly canReset = computed(() => {
    const filters = this.filters();
    return !!(this.draft() || filters.keyword || filters.category !== null || filters.tags.length || filters.tagMatch === 'all');
  });

  constructor() {
    void this.loadCategories();
    void this.loadTags();
  }

  protected async loadCategories(): Promise<void> {
    this.categoryState.set('loading');
    try {
      this.categories.set(await this.api.categories());
      this.categoryState.set('ready');
    } catch {
      this.categoryState.set('error');
    }
  }

  protected async loadTags(): Promise<void> {
    this.tagState.set('loading');
    try {
      this.tags.set(await this.api.tags());
      this.tagState.set('ready');
    } catch {
      this.tagState.set('error');
    }
  }

  protected submit(event: Event): void {
    event.preventDefault();
    const term = this.draft().trim();
    if (this.allowId() && /^#?\d+$/.test(term)) {
      this.openId.emit(Number(term.replace(/^#/, '')));
      return;
    }
    this.update({ keyword: term });
  }

  protected toggleTag(tag: string): void {
    const tags = this.filters().tags;
    this.update({ tags: tags.includes(tag) ? tags.filter((value) => value !== tag) : [...tags, tag] });
  }

  protected update(changes: Partial<QueryFilters>): void {
    this.changed.emit({ ...this.filters(), ...changes });
  }

  protected reset(): void {
    this.draft.set('');
    this.changed.emit(defaultQuestionFilters());
  }
}
