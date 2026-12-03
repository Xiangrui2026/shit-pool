import { Component, DestroyRef, computed, inject, signal, viewChild } from '@angular/core';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';
import { markdown } from '@codemirror/lang-markdown';

import { ForumApi, ForumBoard, ForumPost, ForumQuestion, forumError, forumId } from '../../core/api/forum-api';
import { QuestionsApi } from '../../core/api/questions-api';
import { SiteAuth } from '../../core/api/site-auth';
import { SourceEditor } from '../../shared/code-editor/source-editor';
import { MarkdownContent } from '../../shared/markdown/markdown-content';
import { RichMarkdownEditor } from '../../shared/markdown/rich-markdown-editor';

type Mode = 'rich' | 'markdown' | 'preview';
const EMPTY_SEARCH = { keyword: '', category: null, tags: [], tagMatch: 'any' as const };

@Component({
  imports: [RouterLink, MarkdownContent, SourceEditor, RichMarkdownEditor],
  templateUrl: './forum-composer.html',
  styleUrls: ['./forum.css', './forum-composer.css'],
})
export class ForumComposer {
  private readonly api = inject(ForumApi);
  private readonly bank = inject(QuestionsApi);
  private readonly router = inject(Router);
  private readonly route = inject(ActivatedRoute);
  private readonly lifetime = inject(DestroyRef);
  private readonly rich = viewChild(RichMarkdownEditor);
  protected readonly auth = inject(SiteAuth);
  protected readonly openBoards = signal<ForumBoard[]>([]);
  protected readonly post = signal<ForumPost | null>(null);
  private readonly editing = this.route.snapshot.paramMap.has('id');
  protected readonly id = forumId(this.route.snapshot.paramMap.get('id'));
  protected readonly board = signal<number | undefined>(undefined);
  protected readonly body = signal('');
  protected readonly questions = signal<ForumQuestion[]>([]);
  protected readonly candidates = signal<ForumQuestion[]>([]);
  protected readonly selected = computed(() => new Set(this.questions().map((question) => question.id)));
  protected readonly mode = signal<Mode>('rich');
  protected readonly markdownLanguage = markdown();
  protected readonly importSource = signal<string | null>(null);
  protected readonly loading = signal(true);
  protected readonly available = signal(false);
  protected readonly busy = signal(false);
  protected readonly finding = signal(false);
  protected readonly searched = signal(false);
  protected readonly searchError = signal('');
  protected readonly error = signal('');
  private searchId = 0;

  constructor() { void this.load(); }

  protected async load(): Promise<void> {
    this.loading.set(true);
    this.error.set('');
    try {
      if (this.editing && !this.id) {
        this.error.set('帖子 ID 无效。');
        return;
      }
      const [boards, post] = await Promise.all([this.api.boards(), this.id ? this.api.detail(this.id) : null]);
      if (this.lifetime.destroyed) return;
      const open = boards.filter((board) => !board.archived);
      this.openBoards.set(open);
      if (post?.archived || (post && !post.can_edit)) {
        this.error.set(post.archived ? '该板块已归档。' : '只有作者可以编辑这篇帖子。');
        return;
      }
      this.post.set(post);
      const requested = post?.board_id ?? forumId(this.route.snapshot.queryParamMap.get('board'));
      this.board.set(open.some(({ id }) => id === requested) ? requested : open[0]?.id);
      this.body.set(post?.body ?? '');
      this.questions.set(post?.questions ?? []);
      const linked = !post && forumId(this.route.snapshot.queryParamMap.get('question'));
      if (linked) {
        try { this.questions.set([await this.bank.detail(linked)]); }
        catch { this.searchError.set('预选题目暂时无法读取，可以重新搜索。'); }
      }
      this.available.set(true);
    } catch (error) {
      this.error.set(forumError(error, '暂时无法打开编辑器。'));
    } finally {
      this.loading.set(false);
    }
  }

  protected searchOnEnter(event: Event, keyword: string): void {
    if (!(event instanceof KeyboardEvent) || event.key !== 'Enter' || event.isComposing || event.keyCode === 229) return;
    event.preventDefault();
    void this.find(keyword);
  }

  protected async find(keyword: string): Promise<void> {
    const term = keyword.trim();
    if (!term) return;
    const request = ++this.searchId;
    this.finding.set(true);
    this.searchError.set('');
    this.searched.set(false);
    try {
      const id = forumId(term);
      const result = id ? [await this.bank.detail(id)] : (await this.bank.search({ ...EMPTY_SEARCH, keyword: term }, 1)).items;
      if (request !== this.searchId || this.lifetime.destroyed) return;
      this.candidates.set(result);
      this.searched.set(true);
    } catch {
      if (request === this.searchId) {
        this.candidates.set([]);
        this.searchError.set('没有找到题目，或题库暂时无法查询。');
      }
    } finally {
      if (request === this.searchId) this.finding.set(false);
    }
  }

  protected add(question: ForumQuestion): void {
    if (!this.selected().has(question.id) && this.questions().length < 20) this.questions.update((current) => [...current, question]);
  }

  protected remove(id: number): void {
    this.questions.update((current) => current.filter((question) => question.id !== id));
  }

  protected show(mode: Mode): void {
    if (mode === this.mode()) return;
    this.capture();
    this.mode.set(mode);
  }

  protected fallback(): void {
    this.mode.set('markdown');
    this.error.set('富文本编辑器暂时无法打开，已切换到 Markdown。');
  }

  protected async readFile(field: HTMLInputElement): Promise<void> {
    const file = field.files?.[0];
    field.value = '';
    if (!file) return;
    this.error.set('');
    try {
      if (!/\.(md|markdown)$/i.test(file.name) || file.size > 256 * 1024) throw new Error();
      const text = new TextDecoder('utf-8', { fatal: true }).decode(await file.arrayBuffer());
      if (!text.trim() || text.includes('\0')) throw new Error();
      if (this.lifetime.destroyed) return;
      this.capture();
      this.importSource.set(text);
      if (!this.body().trim()) this.insertImport(false);
    } catch {
      this.error.set('请选择非空的 UTF-8 Markdown 文件，最大 256 KB。');
    }
  }

  protected insertImport(append: boolean): void {
    const imported = this.importSource();
    if (imported === null) return;
    this.capture();
    this.show('markdown');
    this.body.set(append && this.body().trim() ? this.body() + '\n\n' + imported : imported);
    this.importSource.set(null);
  }

  protected async save(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (this.busy() || this.auth.state() !== 'signed-in' || !(event.currentTarget instanceof HTMLFormElement)) return;
    this.capture();
    const data = new FormData(event.currentTarget);
    const title = String(data.get('title') ?? '').trim();
    const board_id = Number(data.get('board_id'));
    const tags = [...new Set(String(data.get('tags') ?? '').split(/[,，]/).map((tag) => tag.trim().toLowerCase()).filter(Boolean))];
    const body = this.body();
    if (!title || !board_id || !body.trim() || Array.from(body).length > 60000 || body.includes('\0')) {
      this.error.set('请填写板块、标题和正文。正文最多 60000 字。');
      return;
    }
    if (tags.length > 10 || tags.some((tag) => Array.from(tag).length > 40)) {
      this.error.set('最多 10 个标签，每个标签最多 40 字。');
      return;
    }
    this.busy.set(true);
    this.error.set('');
    try {
      const { id } = await this.api.savePost(this.id, { title, board_id, body, tags, question_ids: this.questions().map(({ id }) => id) });
      if (!this.lifetime.destroyed) await this.router.navigate(['/forum/posts', id], { replaceUrl: true });
    } catch (error) {
      this.error.set(forumError(error, '暂时无法确认保存结果，请到论坛查看后再试。'));
    } finally {
      this.busy.set(false);
    }
  }

  private capture(): void {
    const current = this.rich();
    if (this.mode() === 'rich' && current) this.body.set(current.read());
  }
}
