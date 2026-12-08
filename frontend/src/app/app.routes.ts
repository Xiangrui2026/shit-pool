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
    path: 'questions/:id',
    title: '题目详情 · SHIT-Pool 石库',
    loadComponent: () => import('./features/question-detail/question-detail').then((module) => module.QuestionDetail),
  },
  {
    path: 'papers',
    title: '套题 · SHIT-Pool 石库',
    loadComponent: () => import('./features/papers/paper-browser').then((module) => module.PaperBrowser),
  },
  {
    path: 'forum',
    title: '论坛 · SHIT-Pool 石库',
    loadComponent: () => import('./features/forum/forum-list').then((module) => module.ForumList),
  },
  {
    path: 'forum/new',
    title: '发帖 · SHIT-Pool 石库',
    canActivate: [requireAccount],
    loadComponent: () => import('./features/forum/forum-composer').then((module) => module.ForumComposer),
  },
  {
    path: 'forum/posts/:id/edit',
    title: '编辑帖子 · SHIT-Pool 石库',
    canActivate: [requireAccount],
    loadComponent: () => import('./features/forum/forum-composer').then((module) => module.ForumComposer),
  },
  {
    path: 'forum/posts/:id',
    title: '帖子 · SHIT-Pool 石库',
    loadComponent: () => import('./features/forum/forum-detail').then((module) => module.ForumDetail),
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
    path: 'access-tokens',
    title: '访问令牌 · SHIT-Pool 石库',
    canActivate: [requireAccount],
    loadComponent: () => import('./features/access-tokens/access-tokens').then((module) => module.AccessTokens),
  },
  {
    path: 'admin',
    title: '管理后台 · SHIT-Pool 石库',
    loadComponent: () => import('./features/admin/admin-layout').then((module) => module.AdminLayout),
    children: [
      { path: '', pathMatch: 'full', redirectTo: 'questions' },
      { path: 'questions', loadComponent: () => import('./features/admin/questions-admin').then((module) => module.QuestionsAdmin) },
      { path: 'categories', title: '分类管理 · SHIT-Pool 石库', loadComponent: () => import('./features/admin/categories-admin').then((module) => module.CategoriesAdmin) },
      { path: 'contributions', title: '贡献解答 · SHIT-Pool 石库', loadComponent: () => import('./features/admin/contributions-admin').then((module) => module.ContributionsAdmin) },
      { path: 'submissions', title: '投稿审核 · SHIT-Pool 石库', loadComponent: () => import('./features/admin/submissions-admin').then((module) => module.SubmissionsAdmin) },
      { path: 'boards', loadComponent: () => import('./features/admin/forum-boards-admin').then((module) => module.ForumBoardsAdmin) },
      { path: 'posts', loadComponent: () => import('./features/admin/forum-posts-admin').then((module) => module.ForumPostsAdmin) },
    ],
  },
  {
    path: 'submit',
    title: '投石 · SHIT-Pool 石库',
    canActivate: [requireAccount],
    loadComponent: () => import('./features/submissions/submissions').then((module) => module.Submissions),
  },
  {
    path: 'about',
    title: '关于 · SHIT-Pool 石库',
    loadComponent: () => import('./features/site-info/about').then((module) => module.About),
  },
  { path: '**', redirectTo: '' },
];
