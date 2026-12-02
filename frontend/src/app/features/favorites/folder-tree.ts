import { FavoriteFolder } from '../../core/api/favorites-api';

export function folderTree(folders: readonly FavoriteFolder[]) {
  const children = new Map<number | null, FavoriteFolder[]>();
  for (const folder of folders) {
    const siblings = children.get(folder.parent_id) ?? [];
    siblings.push(folder);
    children.set(folder.parent_id, siblings);
  }
  const ordered: { folder: FavoriteFolder; depth: number; path: string }[] = [];
  const pending = (children.get(null) ?? []).map((folder) => ({ folder, depth: 0, path: folder.name })).reverse();
  while (pending.length) {
    const current = pending.pop()!;
    ordered.push(current);
    const nested = children.get(current.folder.id) ?? [];
    for (let index = nested.length - 1; index >= 0; index--) {
      pending.push({
        folder: nested[index],
        depth: current.depth + 1,
        path: current.path + ' / ' + nested[index].name,
      });
    }
  }
  return ordered;
}
