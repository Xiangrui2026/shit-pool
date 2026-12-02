import { HttpErrorResponse } from '@angular/common/http';
import { Component, DestroyRef, computed, inject, output, signal } from '@angular/core';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';

import { DraftSummary, PAPER_LIMIT, PaperDraft, PaperDraftsApi } from '../../core/api/paper-drafts-api';
import { RenderJob } from '../../core/api/render-jobs-api';
import { SiteAuth } from '../../core/api/site-auth';
import { LatexContent } from '../../shared/latex/latex-content';
import { forgetLegacyDraft, readLegacyDraft } from './legacy-draft';

const DRAFT_ERRORS: Record<string, string> = {
  draft_changed: '这份草稿已在别处更新，请刷新后重试。',
  draft_not_found: '这份草稿已删除，请刷新草稿列表。',
  draft_full: '每份草稿最多 40 道题。',
  invalid_paper_title: '请输入 120 字以内的有效卷名。',
  invalid_paper_questions: '题目列表无效，请刷新草稿。',
  paper_question_unavailable: '有题目已下架，请移除后重试。',
  render_queue_full: '排版队列已满，请稍后再试。',
  render_disabled: '排版服务暂未开启。',
};

@Component({
  selector: 'app-draft-editor',
  imports: [RouterLink, LatexContent],
  templateUrl: './draft-editor.html',
  styleUrl: './draft-editor.css',
})
export class DraftEditor {
  private readonly api = inject(PaperDraftsApi);
  private readonly auth = inject(SiteAuth);
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  private readonly lifecycle = inject(DestroyRef);
  readonly submitted = output<RenderJob>();
  protected readonly active = signal<PaperDraft | null>(null);
  protected readonly drafts = signal<DraftSummary[]>([]);
  protected readonly title = signal('');
  protected readonly loading = signal(true);
  protected readonly busy = signal(false);
  protected readonly sending = signal(false);
  protected readonly editingNew = signal(false);
  protected readonly confirmDelete = signal(false);
  protected readonly error = signal('');
  protected readonly legacy = signal(readLegacyDraft());
  protected readonly limit = PAPER_LIMIT;
  protected readonly canSubmit = computed(() => {
    const draft = this.active();
    return !!draft?.items.length && draft.items.every(({ stem }) => stem !== null)
      && this.title().trim().length > 0 && !this.busy() && !this.loading();
  });

  constructor() {
    const requested = Number(this.route.snapshot.queryParamMap.get('draft'));
    void this.reload(Number.isSafeInteger(requested) && requested > 0 ? requested : undefined);
  }

  protected async reload(preferred = this.active()?.id): Promise<void> {
    this.loading.set(true);
    this.error.set('');
    try {
      const drafts = await this.api.list();
      if (!this.live()) return;
      this.drafts.set(drafts);
      const next = drafts.find(({ id }) => id === preferred) ?? drafts[0];
      if (next) {
        await this.read(next.id);
      } else {
        this.active.set(null);
        this.title.set('');
      }
    } catch (error) {
      this.failed(error, '暂时无法读取草稿列表。');
    } finally {
      this.loading.set(false);
    }
  }

  protected async select(id: number): Promise<void> {
    if (id === this.active()?.id || this.busy() || this.loading()) return;
    this.loading.set(true);
    this.error.set('');
    try {
      await this.read(id);
    } catch (error) {
      this.failed(error, '暂时无法读取这份草稿。');
    } finally {
      this.loading.set(false);
    }
  }

  protected async create(event: Event, title: string): Promise<void> {
    event.preventDefault();
    await this.createDraft(title);
  }

  protected async importLegacy(): Promise<void> {
    const saved = this.legacy();
    if (saved) await this.createDraft(saved.title || '本机草稿', saved.ids);
  }

  protected async saveTitle(): Promise<void> {
    const current = this.active();
    if (current) await this.update(current, { title: this.title() });
  }

  protected async removeQuestion(index: number): Promise<void> {
    const current = this.active();
    if (current) await this.update(current, { question_ids: current.items.filter((_, position) => position !== index).map(({ id }) => id) });
  }

  protected async moveQuestion(index: number, direction: -1 | 1): Promise<void> {
    const current = this.active();
    if (!current) return;
    const ids = current.items.map(({ id }) => id);
    const target = index + direction;
    if (target < 0 || target >= ids.length) return;
    [ids[index], ids[target]] = [ids[target], ids[index]];
    await this.update(current, { question_ids: ids });
  }

  protected async removeDraft(): Promise<void> {
    const current = this.active();
    if (!current || this.busy()) return;
    this.busy.set(true);
    this.error.set('');
    try {
      await this.api.delete(current);
      if (this.live()) {
        this.active.set(null);
        this.confirmDelete.set(false);
        await this.reload();
      }
    } catch (error) {
      this.failed(error, '暂时无法删除草稿。');
    } finally {
      this.busy.set(false);
    }
  }

  protected async render(event: Event): Promise<void> {
    event.preventDefault();
    const current = this.active();
    if (!current || !this.canSubmit()) return;
    this.busy.set(true);
    this.sending.set(true);
    this.error.set('');
    try {
      const result = await this.api.render(current, this.title());
      if (this.live()) {
        this.accept(result.draft);
        this.submitted.emit(result.job);
      }
    } catch (error) {
      this.failed(error, '未能确认送排结果，请刷新草稿与排版记录后再试。');
    } finally {
      this.busy.set(false);
      this.sending.set(false);
    }
  }

  private async createDraft(title: string, importedIds?: number[]): Promise<void> {
    if (this.busy()) return;
    this.busy.set(true);
    this.error.set('');
    try {
      const draft = await this.api.create(title, importedIds);
      if (importedIds) {
        forgetLegacyDraft();
        this.legacy.set(null);
      }
      if (this.live()) {
        this.drafts.update((drafts) => [draft, ...drafts]);
        this.editingNew.set(false);
        await this.read(draft.id);
      }
    } catch (error) {
      this.failed(error, '暂时无法保存新草稿。');
    } finally {
      this.busy.set(false);
    }
  }

  private async read(id: number): Promise<void> {
    const draft = await this.api.get(id);
    if (!this.live()) return;
    this.accept(draft);
    this.confirmDelete.set(false);
    void this.router.navigate([], { relativeTo: this.route, queryParams: { draft: id }, queryParamsHandling: 'merge', replaceUrl: true });
  }

  private async update(current: PaperDraft, patch: { title?: string; question_ids?: number[] }): Promise<void> {
    if (this.busy() || this.loading()) return;
    this.busy.set(true);
    this.error.set('');
    try {
      const next = await this.api.update(current, patch);
      if (this.live()) this.accept(next, patch.title === undefined);
    } catch (error) {
      this.failed(error, '暂时无法保存草稿。');
    } finally {
      this.busy.set(false);
    }
  }

  private accept(draft: PaperDraft, keepTitle = false): void {
    this.active.set(draft);
    if (!keepTitle) this.title.set(draft.title);
    this.drafts.update((drafts) => drafts.map((entry) =>
      entry.id === draft.id ? { id: draft.id, title: draft.title, question_count: draft.items.length } : entry,
    ));
  }

  private live(): boolean {
    return !this.lifecycle.destroyed && this.auth.state() === 'signed-in';
  }

  private failed(error: unknown, fallback: string): void {
    if (!this.live()) return;
    if (error instanceof HttpErrorResponse) {
      if (error.status === 401) {
        this.auth.expire();
        return;
      }
      const code = error.error?.error as string;
      if (Object.hasOwn(DRAFT_ERRORS, code)) {
        this.error.set(DRAFT_ERRORS[code]);
        return;
      }
    }
    this.error.set(fallback);
  }
}
