import { Routes } from '@angular/router';

import { requireAccount } from './core/api/require-account';

export const routes: Routes = [
  {
    path: '',
    pathMatch: 'full',
    title: 'SHIT-POOL 石库',
    loadComponent: () => import('./features/rankings/rankings').then((module) => module.Rankings),
  },
  {
    path: 'search',
    title: '查石 · SHIT-POOL 石库',
    loadComponent: () => import('./features/question-search/question-search').then((module) => module.QuestionSearch),
  },
  {
    path: 'papers',
    title: '套题 · SHIT-Pool 石库',
    loadComponent: () => import('./features/papers/paper-browser').then((module) => module.PaperBrowser),
  },
  {
    path: 'compose',
    title: '组卷 · SHIT-Pool 石库',
    canActivate: [requireAccount],
    loadComponent: () => import('./features/compose/paper-composer').then((module) => module.PaperComposer),
  },
  {
    path: 'favorites',
    title: '我的收藏 · SHIT-Pool 石库',
    canActivate: [requireAccount],
    loadComponent: () => import('./features/favorites/favorites').then((module) => module.Favorites),
  },
  {
    path: 'admin',
    title: '题目管理 · SHIT-Pool 石库',
    loadComponent: () => import('./features/admin/questions-admin').then((module) => module.QuestionsAdmin),
  },
  {
    path: 'feedback',
    title: '反馈问题 · SHIT-Pool 石库',
    loadComponent: () => import('./features/site-info/feedback').then((module) => module.Feedback),
  },
  {
    path: 'about',
    title: '关于 · SHIT-Pool 石库',
    loadComponent: () => import('./features/site-info/about').then((module) => module.About),
  },
  { path: '**', redirectTo: '' },
];
