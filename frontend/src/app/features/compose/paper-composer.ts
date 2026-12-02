import { DatePipe } from '@angular/common';
import { HttpErrorResponse } from '@angular/common/http';
import { Component, DestroyRef, computed, effect, inject, signal } from '@angular/core';
import { RouterLink } from '@angular/router';

import { SiteAuth } from '../../core/api/site-auth';
import { PaperFile, RenderJob, RenderJobsApi, RenderStatus } from '../../core/api/render-jobs-api';
import { LatexContent } from '../../shared/latex/latex-content';
import { PAPER_LIMIT, PaperDraft } from './paper-draft';

const ERROR_LABELS: Record<string, string> = {
  render_disabled: '此站点尚未开启排版，可以继续在本地组卷。',
  render_queue_full: '排版队列已满，请稍后再试。',
  render_retry_not_ready: '任务仍在排版或文件仍可下载，请先刷新记录。',
  paper_question_unavailable: '有题目已不在题库中，请移除后重试。',
  invalid_paper_title: '请输入有效的卷名。',
  invalid_paper_questions: '题目列表无效，请检查选题。',
  missing_question_image: '有配图找不到，暂时无法编译。',
  unsupported_image_reference: '题目或解答含不支持的配图路径。',
  render_images_too_large: '试卷引用的图片太多或太大。',
  render_pdf_too_large: '生成的 PDF 超过大小限制。',
  render_timeout: '编译超时，请缩小试卷规模后重试。',
  queue_timeout: '排版等待超时，请重新送排。',
  render_interrupted: '排版执行中断，请重新送排。',
  render_template_error: '站点的 CChO 模板配置有误，请联系维护者。',
  render_engine_unavailable: '排版服务暂不可用，请稍后重试。',
  render_compile_failed: 'CChO 编译未通过，请检查题干和解答的 LaTeX，或联系站点维护者。',
};

@Component({
  selector: 'app-paper-composer',
  imports: [RouterLink, LatexContent, DatePipe],
  templateUrl: './paper-composer.html',
  styleUrl: './paper-composer.css',
})
export class PaperComposer {
  protected readonly auth = inject(SiteAuth);
  protected readonly draft = inject(PaperDraft);
  protected readonly limit = PAPER_LIMIT;
  protected readonly sending = signal(false);
  protected readonly submitError = signal('');
  protected readonly jobs = signal<RenderJob[]>([]);
  protected readonly page = signal(1);
  protected readonly hasNext = signal(false);
  protected readonly historyLoading = signal(false);
  protected readonly historyError = signal('');
  protected readonly retrying = signal<string | null>(null);
  protected readonly canSubmit = computed(() => {
    const { title, items } = this.draft.value();
    return this.auth.state() === 'signed-in' && title.trim().length > 0 && items.length > 0 && !this.sending();
  });
  private readonly api = inject(RenderJobsApi);
  private readonly lifecycle = inject(DestroyRef);
  private timer: ReturnType<typeof setTimeout> | undefined;
  private historyRequest = 0;

  constructor() {
    this.lifecycle.onDestroy(() => clearTimeout(this.timer));
    effect(() => {
      if (this.auth.state() === 'signed-in') {
        void this.refresh(1);
        return;
      }
      clearTimeout(this.timer);
      this.historyRequest++;
      this.jobs.set([]);
      this.page.set(1);
    });
    void this.checkSession();
  }

  protected async checkSession(): Promise<void> {
    await this.auth.check();
  }

  protected async submit(event: Event): Promise<void> {
    event.preventDefault();
    if (!this.canSubmit()) return;
    const submitted = this.draft.value();
    const sentTitle = submitted.title.trim();
    this.sending.set(true);
    this.submitError.set('');
    try {
      const job = await this.api.submit(sentTitle, submitted.items.map((item) => item.id));
      this.draft.clearSubmitted(submitted);
      if (this.lifecycle.destroyed) return;
      this.showNewJob(job);
    } catch (error) {
      if (error instanceof HttpErrorResponse && error.status === 401) this.auth.expire();
      if (!this.lifecycle.destroyed) this.submitError.set(this.errorLabel(
        error instanceof HttpErrorResponse ? error.error?.error : null,
        '未能确认送排结果，请稍后检查或重试。',
      ));
    } finally {
      if (!this.lifecycle.destroyed) this.sending.set(false);
    }
  }

  protected async refresh(page = this.page(), quiet = false): Promise<void> {
    if (this.lifecycle.destroyed || this.auth.state() !== 'signed-in') return;
    const request = ++this.historyRequest;
    clearTimeout(this.timer);
    this.historyLoading.set(!quiet);
    try {
      const result = await this.api.history(page);
      if (request !== this.historyRequest || this.lifecycle.destroyed || this.auth.state() !== 'signed-in') return;
      this.jobs.set(result.items);
      this.page.set(page);
      this.hasNext.set(result.has_next);
      this.historyError.set('');
    } catch (error) {
      if (request === this.historyRequest && !this.lifecycle.destroyed) {
        if (error instanceof HttpErrorResponse && error.status === 401) this.auth.expire();
        this.historyError.set('暂时无法读取排版记录，请刷新重试。');
      }
    } finally {
      if (request === this.historyRequest && !this.lifecycle.destroyed) {
        this.historyLoading.set(false);
        this.schedule();
      }
    }
  }

  protected async retry(job: RenderJob): Promise<void> {
    if (this.retrying()) return;
    this.retrying.set(job.id);
    this.historyError.set('');
    try {
      const next = await this.api.retry(job.id);
      if (!this.lifecycle.destroyed) this.showNewJob(next);
    } catch (error) {
      if (this.lifecycle.destroyed) return;
      if (error instanceof HttpErrorResponse && error.status === 401) this.auth.expire();
      this.historyError.set(this.errorLabel(
        error instanceof HttpErrorResponse ? error.error?.error : null,
        '暂时无法再次排版，请稍后重试。',
      ));
    } finally {
      if (!this.lifecycle.destroyed) this.retrying.set(null);
    }
  }

  protected label(state: RenderStatus): string {
    return { queued: '排队中', running: '排版中', completed: '可下载', failed: '排版失败', expired: '文件已过期' }[state];
  }

  protected errorLabel(code: string | null, fallback = '排版未完成。'): string {
    return code && Object.hasOwn(ERROR_LABELS, code) ? ERROR_LABELS[code] : fallback;
  }

  protected download(id: string, file: PaperFile): string {
    return this.api.downloadUrl(id, file);
  }

  private showNewJob(job: RenderJob): void {
    if (this.auth.state() !== 'signed-in') return;
    this.page.set(1);
    this.jobs.update((items) => [job, ...items.filter(({ id }) => id !== job.id)].slice(0, 20));
    void this.refresh(1, true);
  }

  private schedule(): void {
    clearTimeout(this.timer);
    if (this.lifecycle.destroyed || this.auth.state() !== 'signed-in') return;
    const jobs = this.jobs();
    const pending = jobs.some(({ status }) => status === 'queued' || status === 'running');
    const deadlines = jobs.filter(({ status, download_until_ms }) => status === 'completed' && download_until_ms != null)
      .map(({ download_until_ms }) => download_until_ms!);
    if (pending || deadlines.length) {
      const delay = pending ? 3000 : Math.max(2000, Math.min(...deadlines) - Date.now() + 500);
      this.timer = setTimeout(() => void this.refresh(this.page(), true), delay);
    }
  }
}
