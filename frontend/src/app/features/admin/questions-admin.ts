import { HttpErrorResponse } from '@angular/common/http';
import { Component, DestroyRef, ElementRef, effect, inject, signal, viewChild } from '@angular/core';

import { AdminQuestionsApi, QuestionEdit } from '../../core/api/admin-questions-api';
import { Question, QuestionDetails } from '../../core/api/questions-api';
import { SiteAuth } from '../../core/api/site-auth';
import { LatexContent } from '../../shared/latex/latex-content';
import { TexEditor } from '../../shared/latex/tex-editor';
import { SolutionsAdmin } from './solutions-admin';

const FIELDS: Record<string, string> = {
  invalid_category: '请输入有效的分类名。',
  invalid_source: '请输入有效的题目来源。',
  invalid_stem: '请输入有效的 LaTeX 题干。',
  invalid_original_number: '原题号应为空或正整数。',
  invalid_notes: '备注超出允许长度。',
  invalid_tags: '请用逗号分隔标签，并检查长度。',
  question_not_found: '题目不存在或已下架。',
};

const emptyQuestion = (): QuestionEdit => ({ category: '', source: '', original_number: null, stem: '', tags: '', notes: '' });

@Component({
  selector: 'app-questions-admin',
  imports: [LatexContent, SolutionsAdmin, TexEditor],
  templateUrl: './questions-admin.html',
  styleUrl: './questions-admin.css',
})
export class QuestionsAdmin {
  protected readonly auth = inject(SiteAuth);
  private readonly api = inject(AdminQuestionsApi);
  private readonly lifecycle = inject(DestroyRef);
  private readonly dialog = viewChild<ElementRef<HTMLDialogElement>>('questionEditor');
  protected readonly access = signal<'checking' | 'allowed' | 'denied' | 'unavailable'>('checking');
  protected readonly listLoading = signal(false);
  protected readonly editorBusy = signal(false);
  protected readonly error = signal('');
  protected readonly notice = signal('');
  protected readonly rows = signal<Question[]>([]);
  protected readonly page = signal(1);
  protected readonly total = signal(0);
  protected readonly pageSize = signal(10);
  protected readonly selected = signal<QuestionDetails | null>(null);
  protected readonly editor = signal<'new' | 'edit' | null>(null);
  protected readonly confirmDelete = signal(false);
  protected form = emptyQuestion();
  private keyword = '';
  private listRequest = 0;

  constructor() {
    effect(() => {
      if (this.auth.state() === 'signed-in') {
        void this.check();
      } else {
        this.access.set('checking');
        this.rows.set([]);
        this.selected.set(null);
        this.editor.set(null);
      }
    });
  }

  protected async check(): Promise<void> {
    this.access.set('checking');
    try {
      await this.api.check();
      if (!this.active()) return;
      this.access.set('allowed');
      await this.loadList();
    } catch (error) {
      this.failed(error, '暂时无法校验管理员权限。');
    }
  }

  protected async search(event: Event, query: string): Promise<void> {
    event.preventDefault();
    const term = query.trim();
    if (/^\d+$/.test(term)) {
      await this.open(Number(term));
      return;
    }
    this.keyword = term;
    await this.loadList(1);
  }

  protected async loadList(page = this.page()): Promise<void> {
    const id = ++this.listRequest;
    this.listLoading.set(true);
    this.error.set('');
    try {
      const result = await this.api.search(this.keyword, page);
      if (!this.active() || id !== this.listRequest) return;
      this.rows.set(result.items);
      this.page.set(result.page);
      this.total.set(result.total);
      this.pageSize.set(result.page_size);
    } catch (error) {
      if (id === this.listRequest) this.failed(error, '暂时无法读取题目列表。');
    } finally {
      if (id === this.listRequest) this.listLoading.set(false);
    }
  }

  protected async open(id: number): Promise<void> {
    if (this.editorBusy()) return;
    if (!Number.isInteger(id) || id < 1 || id > 2147483647) {
      this.error.set('请输入有效的题目 ID。');
      return;
    }
    await this.write(async () => this.apply(await this.api.get(id)), '暂时无法读取题目。');
  }

  protected create(): void {
    this.form = emptyQuestion();
    this.editor.set('new');
    this.selected.set(null);
    this.error.set('');
    this.notice.set('');
    this.confirmDelete.set(false);
    this.showEditor();
  }

  protected async save(event: SubmitEvent, editor: TexEditor): Promise<void> {
    event.preventDefault();
    if (!(event.currentTarget instanceof HTMLFormElement) || !editor.validate()) return;
    const data = new FormData(event.currentTarget);
    const number = String(data.get('original_number') ?? '');
    const question: QuestionEdit = {
      category: String(data.get('category') ?? ''),
      original_number: number ? Number(number) : null,
      source: String(data.get('source') ?? ''),
      stem: this.form.stem,
      tags: String(data.get('tags') ?? ''),
      notes: String(data.get('notes') ?? ''),
    };
    await this.write(async () => {
      const { id } = await this.api.save(this.selected()?.id, question);
      if (!this.active()) return;
      this.notice.set(`已保存题目 #${id}`);
      try {
        this.apply(await this.api.get(id));
      } catch (error) {
        this.dialog()?.nativeElement.close();
        this.closed();
        this.failed(error, `题目 #${id} 已保存，请重新打开。`);
        return;
      }
      await this.loadList();
    }, '暂时无法确认保存结果，请按题目 ID 或来源查询。');
  }

  protected async remove(): Promise<void> {
    const question = this.selected();
    if (!question || !this.confirmDelete()) return;
    await this.write(async () => {
      await this.api.delete(question.id);
      if (!this.active()) return;
      this.dialog()?.nativeElement.close();
      this.selected.set(null);
      this.editor.set(null);
      this.notice.set(`已下架题目 #${question.id}`);
      await this.loadList(this.page() > 1 && this.rows().length === 1 ? this.page() - 1 : this.page());
    }, '暂时无法下架题目。');
  }

  protected close(): void {
    if (!this.editorBusy()) this.dialog()?.nativeElement.close();
  }

  protected closed(): void {
    this.editor.set(null);
    this.selected.set(null);
    this.confirmDelete.set(false);
  }

  protected async refreshSolutions(): Promise<void> {
    const question = this.selected();
    if (!question) return;
    try {
      const next = await this.api.get(question.id);
      if (this.active() && this.selected()?.id === question.id) this.selected.set(next);
    } catch (error) {
      this.failed(error, '已提交解答操作，暂时无法刷新解答列表。');
    }
  }

  protected failed(error: unknown, fallback = '暂时无法完成此操作。'): void {
    if (!this.active()) return;
    if (error instanceof HttpErrorResponse) {
      if (error.status === 401) {
        this.auth.expire();
        return;
      }
      if (error.status === 403 || error.error?.error === 'admin_authorization_unavailable') {
        this.access.set(error.status === 403 ? 'denied' : 'unavailable');
        return;
      }
      const code = error.error?.error as string;
      if (Object.hasOwn(FIELDS, code)) {
        this.error.set(FIELDS[code]);
        return;
      }
    }
    if (this.access() === 'checking') this.access.set('unavailable');
    this.error.set(fallback);
  }

  private apply(question: QuestionDetails): void {
    if (!this.active()) return;
    const { category, source, original_number, stem, notes, tags } = question;
    this.form = { category, source, original_number, stem, notes, tags };
    this.selected.set(question);
    this.editor.set('edit');
    this.confirmDelete.set(false);
    this.showEditor();
  }

  private showEditor(): void {
    const dialog = this.dialog()?.nativeElement;
    if (dialog && !dialog.open) dialog.showModal();
  }

  private async write(action: () => Promise<void>, fallback: string): Promise<void> {
    if (this.editorBusy()) return;
    this.editorBusy.set(true);
    this.error.set('');
    this.notice.set('');
    try {
      await action();
    } catch (error) {
      this.failed(error, fallback);
    } finally {
      this.editorBusy.set(false);
    }
  }

  private active(): boolean {
    return !this.lifecycle.destroyed && this.auth.state() === 'signed-in';
  }
}
