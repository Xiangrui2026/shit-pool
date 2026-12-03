import { HttpClient, HttpErrorResponse } from '@angular/common/http';
import { Injectable, inject } from '@angular/core';
import { firstValueFrom, timeout } from 'rxjs';

import { ResultPage } from './result-page';

export interface Contribution {
  id: number;
  question_id: number;
  source: string;
  title: string;
  body: string;
  contributor: string;
  contributed_at_ms: number;
}

@Injectable({ providedIn: 'root' })
export class ContributionsApi {
  private readonly http = inject(HttpClient);

  own(question: number) {
    return firstValueFrom(this.http.get<number[]>(this.path(question)).pipe(timeout(6000)));
  }

  publish(question: number, submission: FormData) {
    return firstValueFrom(this.http.post<{ id: number }>(this.path(question), submission).pipe(timeout(45000)));
  }

  remove(question: number, id: number) {
    return firstValueFrom(this.http.delete<void>(this.path(question) + '/' + id).pipe(timeout(10000)));
  }

  recent(page: number) {
    return firstValueFrom(this.http.get<ResultPage<Contribution>>('/api/admin/contributions', { params: { page } }).pipe(timeout(10000)));
  }

  private path(question: number): string {
    return '/api/me/questions/' + question + '/contributions';
  }
}

export function contributionError(error: unknown, fallback: string): string {
  if (!(error instanceof HttpErrorResponse)) return fallback;
  switch (error.error?.error) {
    case 'invalid_solution_formula': return '有公式无法转换。请检查括号是否成对，并使用常见的 LaTeX 数学命令。';
    case 'invalid_solution_body': return '请填写解答正文。转换后的 LaTeX 最多 8,000 字，列表最多嵌套四层。';
    case 'invalid_solution_title': return '请检查解答标题，最多 120 字。';
    case 'invalid_contribution_image': return '有图片无法提交，请删除外链图片并重新从本机选择。';
    case 'invalid_image':
    case 'unsupported_image': return '请选择有效的 PNG 或 JPEG，宽高各不超过 4,096 像素。';
    case 'image_too_large':
    case 'contribution_too_large': return '解答或图片超出限制。单图最多 8 MB，图片总计最多 16 MB。';
    case 'contribution_images_busy': return '图片处理繁忙，请稍后重试。';
    case 'question_not_found': return '题目已下架，无法贡献解答。';
    case 'solution_not_found': return '这份解答已不可用。';
    default: return fallback;
  }
}
