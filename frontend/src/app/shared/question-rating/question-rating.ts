import { ChangeDetectionStrategy, Component, computed, effect, inject, input, linkedSignal, signal, untracked } from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { Router } from '@angular/router';

import { Vote } from '../../core/api/questions-api';
import { SiteAuth } from '../../core/api/site-auth';
import { QuestionRatings } from './question-ratings';

@Component({
  selector: 'app-question-rating',
  templateUrl: './question-rating.html',
  styleUrl: './question-rating.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class QuestionRating {
  private readonly ratings = inject(QuestionRatings);
  private readonly auth = inject(SiteAuth);
  private readonly router = inject(Router);
  readonly questionId = input.required<number>();
  readonly score = input.required<number>();

  protected readonly displayedScore = linkedSignal(() => this.score());
  protected readonly pending = computed(() => this.ratings.pendingIds().has(this.questionId()));
  protected readonly error = signal(false);
  protected readonly loginRequired = signal(false);
  protected readonly selected = computed(() => this.ratings.personalVotes().get(this.questionId()));

  constructor() {
    effect(() => {
      const id = this.questionId();
      if (this.auth.state() === 'signed-in') untracked(() => this.ratings.load(id));
    });
    this.ratings.updated.pipe(takeUntilDestroyed()).subscribe(({ id, score }) => {
      if (id === this.questionId()) this.displayedScore.set(score);
    });
  }

  protected async vote(vote: Vote): Promise<void> {
    this.error.set(false);
    this.loginRequired.set(false);
    try {
      this.loginRequired.set(!await this.ratings.vote(this.questionId(), vote));
    } catch {
      this.error.set(true);
    }
  }

  protected loginUrl(): string {
    return this.auth.entry('login', this.router.url);
  }
}
