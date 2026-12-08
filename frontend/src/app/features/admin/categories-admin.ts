import { HttpErrorResponse } from '@angular/common/http';
import { Component, DestroyRef, computed, inject, signal } from '@angular/core';

import { AdminCategoriesApi } from '../../core/api/admin-categories-api';
import { Category } from '../../core/api/questions-api';
import { AdminAccess } from './admin-access';

@Component({
  templateUrl: './categories-admin.html',
  styleUrl: './categories-admin.css',
})
export class CategoriesAdmin {
  private readonly api = inject(AdminCategoriesApi);
  private readonly access = inject(AdminAccess);
  private readonly lifetime = inject(DestroyRef);
  protected readonly items = signal<Category[]>([]);
  protected readonly query = signal('');
  protected readonly visible = computed(() => this.items().filter((item) => item.name.toLowerCase().includes(this.query().trim().toLowerCase())));
  protected readonly editing = signal<Category | 'new' | null>(null);
  protected readonly deleting = signal<number | null>(null);
  protected readonly loading = signal(true);
  protected readonly busy = signal(false);
  protected readonly error = signal('');

  constructor() { void this.reload(); }

  protected async reload(): Promise<void> {
    this.loading.set(true);
    this.error.set('');
    try {
      const items = await this.api.list();
      if (!this.lifetime.destroyed) this.items.set(items);
    } catch (error) {
      this.report(error, '暂时无法读取分类，请重试。');
    } finally {
      this.loading.set(false);
    }
  }

  protected start(item: Category | 'new'): void {
    this.error.set('');
    this.deleting.set(null);
    this.editing.set(item);
  }

  protected async save(event: Event, name: string): Promise<void> {
    event.preventDefault();
    const editing = this.editing();
    if (editing === null || this.busy()) return;
    this.busy.set(true);
    this.error.set('');
    try {
      await this.api.save(editing === 'new' ? null : editing.id, name);
      if (!this.lifetime.destroyed) {
        this.editing.set(null);
        await this.reload();
      }
    } catch (error) {
      this.report(error, '保存分类失败，请重试。');
    } finally {
      this.busy.set(false);
    }
  }

  protected async remove(item: Category): Promise<void> {
    if (this.busy() || this.deleting() !== item.id) return;
    this.busy.set(true);
    this.error.set('');
    try {
      await this.api.delete(item.id);
      if (!this.lifetime.destroyed) {
        this.deleting.set(null);
        await this.reload();
      }
    } catch (error) {
      this.report(error, '删除分类失败，请重试。');
    } finally {
      this.busy.set(false);
    }
  }

  private report(error: unknown, fallback: string): void {
    if (this.access.handle(error)) return;
    const code = error instanceof HttpErrorResponse ? error.error?.error : null;
    const messages: Record<string, string> = {
      category_name_taken: '分类名称已存在。',
      invalid_category: '分类名称必须为 1–120 个字符。',
      category_not_empty: '该分类仍有题目（含已下架题目），请先调整题目分类。',
      category_not_found: '分类已不存在，请刷新列表。',
    };
    this.error.set(typeof code === 'string' && code in messages ? messages[code] : fallback);
  }
}
