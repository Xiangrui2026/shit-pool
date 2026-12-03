import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';
import { toObservable, toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';
import { auditTime, catchError, distinctUntilChanged, map, merge, of, startWith, Subject, switchMap } from 'rxjs';

import { QuestionsApi, RankOrder, RankedQuestion, Tag, TagMatch } from '../../core/api/questions-api';
import { LatexContent } from '../../shared/latex/latex-content';
import { QuestionRating } from '../../shared/question-rating/question-rating';
import { QuestionRatings } from '../../shared/question-rating/question-ratings';
import { FavoritePicker } from '../favorites/favorite-picker';
import { TagFilter } from '../question-search/tag-filter';

interface RankingFilters {
  order: RankOrder;
  tags: string[];
  tagMatch: TagMatch;
}

type RankingState =
  | { status: 'loading' | 'error' }
  | { status: 'ready'; items: RankedQuestion[] };

@Component({
  selector: 'app-rankings',
  imports: [LatexContent, QuestionRating, RouterLink, TagFilter, FavoritePicker],
  templateUrl: './rankings.html',
  styleUrl: './rankings.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class Rankings {
  private readonly api = inject(QuestionsApi);
  private readonly votes = inject(QuestionRatings);
  private readonly route = inject(ActivatedRoute);
  protected readonly router = inject(Router);
  private readonly params = toSignal(this.route.queryParamMap, { requireSync: true });
  protected readonly tags = signal<Tag[]>([]);
  protected readonly tagState = signal<'loading' | 'ready' | 'error'>('loading');
  protected readonly filters = computed<RankingFilters>(() => {
    const params = this.params();
    return {
      order: params.get('order') === 'bad' ? 'bad' : 'good',
      tags: [...new Set((params.get('tags') ?? '').split(',').map((tag) => tag.trim()).filter(Boolean))],
      tagMatch: params.get('tag_match') === 'all' ? 'all' : 'any',
    };
  });
  protected readonly reloadRanking = new Subject<void>();
  protected readonly ranking = toSignal(
    toObservable(this.filters).pipe(
      distinctUntilChanged((previous, current) =>
        previous.order === current.order && previous.tags.length === current.tags.length
        && current.tags.every((tag, index) => tag === previous.tags[index])
        && (!current.tags.length || previous.tagMatch === current.tagMatch),
      ),
      switchMap(({ order, tags, tagMatch }) =>
        merge(this.reloadRanking, this.votes.updated.pipe(auditTime(160))).pipe(
          startWith(null),
          switchMap(() => this.api.ranking(order, tags, tagMatch).pipe(
            map((items): RankingState => ({ status: 'ready', items })),
            catchError(() => of({ status: 'error' } as const)),
          )),
          startWith({ status: 'loading' } as const),
        ),
      ),
    ),
    { initialValue: { status: 'loading' } as const },
  );

  constructor() {
    void this.loadTags();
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

  protected toggleTag(tag: string): void {
    const { tags } = this.filters();
    this.updateFilters({ tags: tags.includes(tag) ? tags.filter((name) => name !== tag) : [...tags, tag] });
  }

  protected updateFilters(changes: Partial<RankingFilters>): void {
    const filters = { ...this.filters(), ...changes };
    void this.router.navigate([], {
      relativeTo: this.route,
      queryParams: {
        order: filters.order === 'bad' ? 'bad' : null,
        tags: filters.tags.join(',') || null,
        tag_match: filters.tagMatch === 'all' ? 'all' : null,
      },
      queryParamsHandling: 'merge',
      replaceUrl: true,
    });
  }
}
