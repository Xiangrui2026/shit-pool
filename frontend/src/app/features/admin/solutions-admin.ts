import { NgTemplateOutlet } from '@angular/common';
import { HttpErrorResponse } from '@angular/common/http';
import { Component, DestroyRef, effect, inject, input, output, signal } from '@angular/core';

import { AdminQuestionsApi, SolutionEdit } from '../../core/api/admin-questions-api';
import { Solution } from '../../core/api/questions-api';
import { LatexContent } from '../../shared/latex/latex-content';
import { TexEditor } from '../../shared/latex/tex-editor';

@Component({
  selector: 'app-solutions-admin',
  imports: [LatexContent, NgTemplateOutlet, TexEditor],
  templateUrl: './solutions-admin.html',
  styleUrl: './questions-admin.css',
})
export class SolutionsAdmin {
  readonly questionId = input.required<number>();
  readonly solutions = input.required<Solution[]>();
  readonly disabled = input(false);
  readonly changed = output<void>();
  readonly rejected = output<unknown>();
  private readonly api = inject(AdminQuestionsApi);
  private readonly lifecycle = inject(DestroyRef);
  protected readonly editing = signal<number | 'new' | null>(null);
  protected readonly deleting = signal<number | null>(null);
  protected readonly busy = signal(false);
  protected readonly error = signal('');
  protected form: Pick<SolutionEdit, 'title' | 'body'> = { title: '', body: '' };

  constructor() {
    effect(() => {
      this.questionId();
      this.editing.set(null);
      this.deleting.set(null);
      this.error.set('');
    });
  }

  protected edit(solution?: Solution): void {
    this.editing.set(solution?.id ?? 'new');
    this.deleting.set(null);
    this.error.set('');
    this.form = { title: solution?.title ?? '', body: solution?.body ?? '' };
  }

  protected async save(event: SubmitEvent, editor: TexEditor): Promise<void> {
    event.preventDefault();
    const choice = this.editing();
    if (choice === null || !(event.currentTarget instanceof HTMLFormElement) || !editor.validate()) return;
    const data = new FormData(event.currentTarget);
    await this.write((question) => this.api.saveSolution(question, choice === 'new' ? null : choice, {
      title: String(data.get('title') ?? ''),
      body: this.form.body,
      make_default: data.has('make_default'),
    }));
  }

  protected async makeDefault(id: number): Promise<void> {
    await this.write((question) => this.api.saveSolution(question, id, { make_default: true }));
  }

  protected async remove(id: number): Promise<void> {
    if (this.deleting() !== id) return;
    await this.write((question) => this.api.deleteSolution(question, id));
  }

  private async write(action: (question: number) => Promise<{ id: number }>): Promise<void> {
    if (this.busy() || this.disabled()) return;
    const question = this.questionId();
    this.busy.set(true);
    this.error.set('');
    try {
      await action(question);
      if (!this.lifecycle.destroyed && this.questionId() === question) {
        this.editing.set(null);
        this.deleting.set(null);
        this.changed.emit();
      }
    } catch (error) {
      if (this.lifecycle.destroyed || this.questionId() !== question) return;
      if (error instanceof HttpErrorResponse && ([401, 403].includes(error.status) || error.error?.error === 'admin_authorization_unavailable')) {
        this.rejected.emit(error);
      } else {
        this.error.set('解答操作未完成。请确认标题、LaTeX 正文和当前解答仍然有效。');
      }
    } finally {
      this.busy.set(false);
    }
  }
}
