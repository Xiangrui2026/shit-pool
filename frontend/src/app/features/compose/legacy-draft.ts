import { PAPER_LIMIT } from '../../core/api/paper-drafts-api';

const STORAGE_KEY = 'shit-pool.paper-draft.v1';

export function readLegacyDraft(): { title: string; ids: number[] } | null {
  try {
    const saved = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? 'null');
    if (!saved || !Array.isArray(saved.items) || typeof saved.title !== 'string') return null;
    const ids = [...new Set<number>(
      saved.items.flatMap((item: { id?: number } | null) =>
        item?.id && Number.isSafeInteger(item.id) && item.id > 0 ? [item.id] : []),
    )].slice(0, PAPER_LIMIT);
    if (!ids.length && !saved.title.trim()) return null;
    return { title: Array.from(saved.title.trim()).slice(0, 120).join(''), ids };
  } catch {
    return null;
  }
}

export function forgetLegacyDraft(): void {
  try {
    localStorage.removeItem(STORAGE_KEY);
  } catch {
    // The server copy is already saved.
  }
}
