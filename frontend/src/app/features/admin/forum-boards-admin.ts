import { Component, inject, signal } from '@angular/core';

import { BoardInput, ForumApi, ForumBoard, forumError } from '../../core/api/forum-api';
import { AdminAccess } from './admin-access';

@Component({
  templateUrl: './forum-boards-admin.html',
  styleUrls: ['../forum/forum.css', './forum-admin.css'],
})
export class ForumBoardsAdmin {
  private readonly api = inject(ForumApi);
  private readonly access = inject(AdminAccess);
  protected readonly items = signal<ForumBoard[]>([]);
  protected readonly form = signal<(BoardInput & { id?: number }) | null>(null);
  protected readonly loading = signal(true);
  protected readonly busy = signal(false);
  protected readonly error = signal('');

  constructor() { void this.load(); }

  protected async load(): Promise<void> {
    this.loading.set(true);
    try { this.items.set(await this.api.boards()); }
    catch (error) { this.report(error, '暂时无法读取板块。'); }
    finally { this.loading.set(false); }
  }

  protected edit(board?: ForumBoard): void {
    this.error.set('');
    const position = Math.min(100000, (this.items().at(-1)?.position ?? 0) + 10);
    this.form.set(board ? { ...board } : { name: '', description: '', position, archived: false });
  }

  protected async submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    const form = this.form();
    if (!form || !(event.currentTarget instanceof HTMLFormElement)) return;
    const data = new FormData(event.currentTarget);
    await this.save(form.id, {
      name: String(data.get('name') ?? ''),
      description: String(data.get('description') ?? ''),
      position: Number(data.get('position')),
      archived: form.archived,
    });
  }

  protected archive(board: ForumBoard): void {
    const { id, ...input } = board;
    void this.save(id, { ...input, archived: !input.archived });
  }

  private async save(id: number | undefined, input: BoardInput): Promise<void> {
    if (this.busy()) return;
    this.busy.set(true);
    this.error.set('');
    try {
      const saved = await this.api.saveBoard(id, input);
      this.items.update((items) => [...items.filter((item) => item.id !== saved.id), saved]
        .sort((a, b) => a.position - b.position || a.id - b.id));
      this.form.set(null);
    } catch (error) {
      this.report(error, '板块保存失败，请检查名称、简介和顺序。');
    } finally {
      this.busy.set(false);
    }
  }

  private report(error: unknown, message: string): void {
    if (!this.access.handle(error)) this.error.set(forumError(error, message));
  }
}
