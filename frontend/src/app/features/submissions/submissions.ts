import { HttpErrorResponse } from '@angular/common/http';
import { DOCUMENT, Component, DestroyRef, effect, inject, signal, untracked } from '@angular/core';
import { RouterLink } from '@angular/router';

import { SUBMISSION_MAX_MIB, SubmissionStatus, SubmissionsApi, submissionError, submissionLabels } from '../../core/api/submissions-api';
import { SiteAuth } from '../../core/api/site-auth';

const STORAGE_KEY = 'shit-pool-last-submission';
const receiptPattern = /^[a-f0-9]{32}$/;

@Component({
  imports: [RouterLink],
  templateUrl: './submissions.html',
  styleUrl: './submissions.css',
})
export class Submissions {
  private readonly api = inject(SubmissionsApi);
  protected readonly auth = inject(SiteAuth);
  private readonly lifetime = inject(DestroyRef);
  private readonly document = inject(DOCUMENT);
  private timer?: ReturnType<typeof setTimeout>;
  protected readonly labels = submissionLabels;
  protected readonly maxUploadMib = SUBMISSION_MAX_MIB;
  protected readonly chosen = signal<File | null>(null);
  protected readonly throwSequence = signal(0);
  protected readonly uploading = signal(false);
  protected readonly checking = signal(false);
  protected readonly receipt = signal('');
  protected readonly job = signal<SubmissionStatus | null>(null);
  protected readonly uploadError = signal('');
  protected readonly statusError = signal('');
  protected readonly email = '3340650690@qq.com';
  protected readonly emailLink = 'mailto:' + this.email + '?subject=' + encodeURIComponent('石库投稿');

  constructor() {
    this.lifetime.onDestroy(() => clearTimeout(this.timer));
    effect(() => {
      if (this.auth.state() !== 'signed-in') {
        clearTimeout(this.timer);
        return;
      }
      const saved = this.readReceipt();
      if (receiptPattern.test(saved)) untracked(() => { void this.lookup(saved); });
    });
  }

  protected select(file: File | null): void {
    this.uploadError.set('');
    if (file && (!/\.(zip|7z|rar)$/i.test(file.name) || file.size <= 0 || file.size > this.maxUploadMib * 1024 * 1024)) {
      this.chosen.set(null);
      this.uploadError.set(`请选择 ${this.maxUploadMib} MiB 以内的 ZIP、7z 或 RAR 文件。`);
      return;
    }
    this.chosen.set(file);
  }

  protected async submit(event: Event, input: HTMLInputElement): Promise<void> {
    event.preventDefault();
    const file = this.chosen();
    if (!file || this.uploading() || this.checking() || this.auth.state() !== 'signed-in') return;
    this.uploading.set(true);
    this.throwSequence.update((sequence) => sequence + 1);
    this.uploadError.set('');
    clearTimeout(this.timer);
    try {
      const job = await this.api.submit(file);
      if (this.lifetime.destroyed) return;
      this.chosen.set(null);
      input.value = '';
      this.statusError.set('');
      this.show(job);
    } catch (error) {
      if (!this.lifetime.destroyed) {
        if (error instanceof HttpErrorResponse && error.status === 401) {
          this.auth.expire();
          return;
        }
        this.uploadError.set(submissionError(error, '未能确认投稿是否已收到，请稍后重试。'));
        this.poll();
      }
    } finally {
      this.uploading.set(false);
    }
  }

  protected async lookup(id: string, event?: Event): Promise<void> {
    event?.preventDefault();
    if (this.checking() || this.uploading() || this.auth.state() !== 'signed-in') return;
    id = id.trim().toLowerCase();
    if (!receiptPattern.test(id)) {
      this.statusError.set('请输入 32 位投稿回执。');
      return;
    }
    this.checking.set(true);
    this.statusError.set('');
    clearTimeout(this.timer);
    try {
      const job = await this.api.status(id);
      if (!this.lifetime.destroyed) this.show(job);
    } catch (error) {
      if (!this.lifetime.destroyed) {
        if (error instanceof HttpErrorResponse && error.status === 401) {
          this.auth.expire();
          return;
        }
        this.job.set(null);
        this.statusError.set(submissionError(error, '暂时无法查询，请稍后重试。'));
      }
    } finally {
      this.checking.set(false);
    }
  }

  private show(job: SubmissionStatus): void {
    this.job.set(job);
    this.receipt.set(job.id);
    try { this.document.defaultView?.localStorage.setItem(STORAGE_KEY, job.id); } catch {}
    this.poll();
  }

  private poll(): void {
    const job = this.job();
    if (job?.status === 'queued' || job?.status === 'processing') {
      this.timer = setTimeout(() => { void this.lookup(job.id); }, 2800);
    }
  }

  private readReceipt(): string {
    try { return this.document.defaultView?.localStorage.getItem(STORAGE_KEY) ?? ''; } catch { return ''; }
  }
}
