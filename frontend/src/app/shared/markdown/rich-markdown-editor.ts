import { Component, DestroyRef, ElementRef, afterNextRender, effect, inject, input, model, output, signal, viewChild } from '@angular/core';
import { Crepe } from '@milkdown/crepe';

@Component({
  selector: 'app-rich-markdown-editor',
  template: '<div #mount class="rich-markdown-editor"></div>',
  styles: '.rich-markdown-editor { min-height: 12rem; min-width: 0; border: 1px solid var(--line); border-radius: 8px; background: #fff; }',
})
export class RichMarkdownEditor {
  readonly value = model('');
  readonly disabled = input(false);
  readonly label = input('帖子正文');
  readonly imageUpload = input<(file: File) => Promise<string>>();
  readonly failed = output<void>();
  private readonly mount = viewChild.required<ElementRef<HTMLElement>>('mount');
  private readonly lifecycle = inject(DestroyRef);
  private readonly editor = signal<Crepe | null>(null);
  private initialSource = '';
  private initialSerialization = '';

  constructor() {
    afterNextRender(() => { void this.create(); });
    effect(() => this.editor()?.setReadonly(this.disabled()));
    this.lifecycle.onDestroy(() => { void this.editor()?.destroy(); });
  }

  read(): string {
    const editor = this.editor();
    return editor ? this.sourceFor(editor.getMarkdown()) : this.value();
  }

  private sourceFor(markdown: string): string {
    return markdown === this.initialSerialization ? this.initialSource : markdown;
  }

  private async create(): Promise<void> {
    const root = this.mount().nativeElement;
    this.initialSource = this.value();
    const upload = this.imageUpload();
    const editor = new Crepe({
      root,
      defaultValue: this.initialSource,
      features: {
        [Crepe.Feature.ImageBlock]: !!upload,
        [Crepe.Feature.BlockEdit]: false,
        [Crepe.Feature.TopBar]: true,
      },
      featureConfigs: upload ? {
        [Crepe.Feature.ImageBlock]: {
          onUpload: upload,
          inlineUploadButton: '选择图片',
          blockUploadButton: '选择图片',
          blockCaptionPlaceholderText: '图片说明',
          inlineUploadPlaceholderText: '请从本机选择图片',
          blockUploadPlaceholderText: '请从本机选择图片',
          proxyDomURL: (url) => url.startsWith('blob:') ? url : '',
        },
      } : undefined,
    });
    editor.on((listeners) => listeners.markdownUpdated((_, markdown) => {
      if (this.editor() === editor && !this.lifecycle.destroyed) this.value.set(this.sourceFor(markdown));
    }));
    try {
      await editor.create();
      if (this.lifecycle.destroyed) {
        await editor.destroy();
        return;
      }
      const content = root.querySelector<HTMLElement>('.ProseMirror');
      content?.setAttribute('aria-label', this.label());
      content?.setAttribute('role', 'textbox');
      content?.setAttribute('aria-multiline', 'true');
      this.initialSerialization = editor.getMarkdown();
      this.editor.set(editor);
    } catch {
      await editor.destroy().catch(() => undefined);
      if (!this.lifecycle.destroyed) this.failed.emit();
    }
  }
}
