import { HttpErrorResponse } from '@angular/common/http';
import { Component, DestroyRef, computed, effect, inject, signal } from '@angular/core';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';

import { FavoriteFolder, FavoritesApi, SavedQuestion } from '../../core/api/favorites-api';
import { SiteAuth } from '../../core/api/site-auth';
import { positiveRouteNumber } from '../../core/routing/route-number';
import { LatexContent } from '../../shared/latex/latex-content';
import { PAPER_LIMIT } from '../../core/api/paper-drafts-api';
import { DraftPicker } from '../compose/draft-picker';
import { folderTree } from './folder-tree';

@Component({
  selector: 'app-favorites',
  imports: [RouterLink, LatexContent, DraftPicker],
  templateUrl: './favorites.html',
  styleUrl: './favorites.css',
})
export class Favorites {
  protected readonly auth = inject(SiteAuth);
  private readonly api = inject(FavoritesApi);
  private readonly lifecycle = inject(DestroyRef);
  private readonly route = inject(ActivatedRoute);
  protected readonly router = inject(Router);
  private readonly folders = signal<FavoriteFolder[]>([]);
  protected readonly tree = computed(() => folderTree(this.folders()));
  private readonly selected = signal<number | null>(null);
  protected readonly folder = computed(() => this.folders().find(({ id }) => id === this.selected()));
  protected readonly items = signal<SavedQuestion[]>([]);
  protected readonly page = signal(1);
  protected readonly hasNext = signal(false);
  protected readonly loading = signal(false);
  protected readonly busy = signal(false);
  protected readonly editor = signal<'root' | 'child' | 'rename' | null>(null);
  protected readonly error = signal('');
  private questionRequest = 0;

  protected readonly folderQuestionIds = async (): Promise<number[]> => {
    const folder = this.folder();
    if (!folder) throw new Error('请先选择收藏夹。');
    const ids: number[] = [];
    let page = 1;
    let hasNext = true;
    while (hasNext) {
      const result = await this.api.questions(folder.id, page++);
      ids.push(...result.items.filter((item) => item.stem !== null).map((item) => item.id));
      if (ids.length > PAPER_LIMIT) throw new Error(`此收藏夹超过每份草稿的 ${PAPER_LIMIT} 题上限，请逐题加入。`);
      hasNext = result.has_next;
    }
    return ids;
  };

  constructor() {
    effect(() => {
      if (this.auth.state() === 'signed-in') {
        void this.reloadFolders();
      } else {
        this.questionRequest++;
        this.folders.set([]);
        this.selected.set(null);
        this.items.set([]);
        this.editor.set(null);
      }
    });
  }

  protected async reloadFolders(preferred?: number): Promise<void> {
    this.error.set('');
    try {
      const folders = await this.api.folders();
      if (!this.active()) return;
      this.folders.set(folders);
      const params = this.route.snapshot.queryParamMap;
      const id = preferred ?? this.selected() ?? positiveRouteNumber(params.get('folder'));
      const next = folders.find((folder) => folder.id === id) ?? folders[0];
      const page = preferred === undefined && next?.id === id ? positiveRouteNumber(params.get('page')) ?? 1 : 1;
      if (next) await this.select(next.id, page);
    } catch (error) {
      this.failed(error);
    }
  }

  protected async select(folder: number, page = 1): Promise<void> {
    if (folder !== this.selected()) {
      this.selected.set(folder);
      this.editor.set(null);
      this.items.set([]);
    }
    this.loading.set(true);
    this.error.set('');
    const request = ++this.questionRequest;
    try {
      const result = await this.api.questions(folder, page);
      if (request !== this.questionRequest || !this.active()) return;
      if (page > 1 && !result.items.length) {
        await this.select(folder);
        return;
      }
      this.items.set(result.items);
      this.page.set(page);
      this.hasNext.set(result.has_next);
      await this.router.navigate([], {
        relativeTo: this.route,
        queryParams: { folder, page: page === 1 ? null : page },
        queryParamsHandling: 'merge',
        replaceUrl: true,
      });
    } catch (error) {
      if (request === this.questionRequest) this.failed(error);
    } finally {
      if (request === this.questionRequest) this.loading.set(false);
    }
  }

  protected async saveFolder(event: Event, name: string): Promise<void> {
    event.preventDefault();
    const mode = this.editor();
    if (!mode || !name.trim() || this.busy()) return;
    this.error.set('');
    this.busy.set(true);
    try {
      const previous = this.folder()?.id;
      let focus = previous;
      if (mode === 'rename' && previous !== undefined) {
        await this.api.rename(previous, name);
      } else {
        const folder = await this.api.create(name, mode === 'child' ? previous ?? null : null);
        focus = folder.id;
      }
      if (!this.active()) return;
      this.editor.set(null);
      await this.reloadFolders(focus);
    } catch (error) {
      this.failed(error);
    } finally {
      this.busy.set(false);
    }
  }

  protected async removeFolder(folder: FavoriteFolder): Promise<void> {
    if (folder.fixed || this.busy()) return;
    this.busy.set(true);
    this.error.set('');
    try {
      await this.api.delete(folder.id);
      if (this.active()) await this.reloadFolders(folder.parent_id ?? undefined);
    } catch (error) {
      this.failed(error);
    } finally {
      this.busy.set(false);
    }
  }

  protected async uncollect(folder: number, question: number): Promise<void> {
    if (this.busy()) return;
    this.busy.set(true);
    this.error.set('');
    try {
      await this.api.setQuestion(folder, question, false);
      if (this.active() && this.selected() === folder) {
        const targetPage = this.items().length === 1 && this.page() > 1 ? this.page() - 1 : this.page();
        await this.select(folder, targetPage);
      }
    } catch (error) {
      this.failed(error);
    } finally {
      this.busy.set(false);
    }
  }

  private active(): boolean {
    return !this.lifecycle.destroyed && this.auth.state() === 'signed-in';
  }

  private failed(error: unknown): void {
    if (!this.active()) return;
    if (error instanceof HttpErrorResponse && error.status === 401) {
      this.auth.expire();
      return;
    }
    const code = error instanceof HttpErrorResponse ? (error.error?.error as string) : '';
    const messages: Record<string, string> = {
      folder_name_taken: '同级收藏夹已有这个名称。',
      invalid_folder_name: '请输入 1 到 80 个字符的名称。',
      folder_not_empty: '请先移除收藏的题目和子目录，再删除此收藏夹。',
      fixed_folder: '错题集是固定收藏夹。',
      favorite_not_found: '收藏夹或题目已不存在，请刷新。',
    };
    this.error.set(Object.hasOwn(messages, code) ? messages[code] : '暂时无法完成此操作，请重试。');
  }
}
