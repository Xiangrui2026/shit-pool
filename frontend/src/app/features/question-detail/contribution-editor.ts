import { HttpErrorResponse } from '@angular/common/http';
import { Component, DestroyRef, inject, input, output, signal, viewChild } from '@angular/core';

import { ContributionsApi, contributionError } from '../../core/api/contributions-api';
import { SiteAuth } from '../../core/api/site-auth';
import { RichMarkdownEditor } from '../../shared/markdown/rich-markdown-editor';

const MEGABYTE = 1024 * 1024;

@Component({
  selector: 'app-contribution-editor',
  imports: [RichMarkdownEditor],
  templateUrl: './contribution-editor.html',
  styleUrl: './contribution-editor.css',
})
export class ContributionEditor {
  readonly questionId = input.required<number>();
  readonly published = output<void>();
  readonly cancelled = output<void>();
  private readonly api = inject(ContributionsApi);
  private readonly auth = inject(SiteAuth);
  private readonly lifetime = inject(DestroyRef);
  private readonly editor = viewChild.required(RichMarkdownEditor);
  private readonly images = new Map<string, { key: string; file: File }>();
  protected readonly error = signal('');
  protected readonly busy = signal(false);
  protected readonly unavailable = signal(false);

  constructor() {
    this.lifetime.onDestroy(() => {
      for (const url of this.images.keys()) URL.revokeObjectURL(url);
      this.images.clear();
    });
  }

  protected readonly addImage = async (file: File): Promise<string> => {
    if (!['image/png', 'image/jpeg'].includes(file.type) || file.size > 8 * MEGABYTE || this.images.size >= 24) {
      this.error.set(this.images.size >= 24 ? '当前草稿暂存的图片太多。请复制正文后重新打开编辑器。' : '请选择不超过 8 MB 的 PNG 或 JPEG 图片。');
      return '';
    }
    const url = URL.createObjectURL(file);
    const key = crypto.randomUUID().replaceAll('-', '');
    this.images.set(url, { key, file });
    this.error.set('');
    return url;
  };

  protected async submit(event: SubmitEvent, title: string): Promise<void> {
    event.preventDefault();
    if (this.busy() || this.unavailable()) return;
    let markdown = this.editor().read().trim();
    if (!markdown) {
      this.error.set('请输入解答正文。');
      return;
    }
    const attachments = [...this.images].filter(([url]) => markdown.includes(url));
    if (attachments.length > 6 || attachments.reduce((total, [, { file }]) => total + file.size, 0) > 16 * MEGABYTE) {
      this.error.set('最多可以插入 6 张图片，总计不超过 16 MB。');
      return;
    }
    const submission = new FormData();
    if (title.trim()) submission.set('title', title.trim());
    for (const [url, { key, file }] of attachments) {
      markdown = markdown.replaceAll(url, 'contribution-image:' + key);
      submission.set('image-' + key, file, 'image');
    }
    submission.set('markdown', markdown);
    this.busy.set(true);
    this.error.set('');
    try {
      await this.api.publish(this.questionId(), submission);
      if (!this.lifetime.destroyed) this.published.emit();
    } catch (error) {
      if (this.lifetime.destroyed) return;
      if (error instanceof HttpErrorResponse && error.status === 401) this.auth.expire();
      else this.error.set(contributionError(error, '未能确认解答是否发布，请检查页面上的解答后再试。'));
    } finally {
      this.busy.set(false);
    }
  }
}
