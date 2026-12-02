import {
  Component, DestroyRef, ElementRef, afterNextRender, computed, effect, inject, input, model,
  signal, untracked, viewChild,
} from '@angular/core';
import { defaultKeymap, history, historyKeymap } from '@codemirror/commands';
import { StreamLanguage, defaultHighlightStyle, syntaxHighlighting } from '@codemirror/language';
import { stex } from '@codemirror/legacy-modes/mode/stex';
import { Compartment, EditorState } from '@codemirror/state';
import { EditorView, keymap, lineNumbers } from '@codemirror/view';

const tex = StreamLanguage.define(stex);
const theme = EditorView.theme({
  '&': {
    color: '#29213d', backgroundColor: '#fcfbfe', border: '1px solid #ddd3eb',
    borderRadius: '8px', overflow: 'hidden',
  },
  '&.cm-focused': { outline: '2px solid #7956c4', outlineOffset: '1px' },
  '.cm-scroller': {
    minHeight: '9.5rem', maxHeight: 'min(21rem, 48dvh)', overflow: 'auto',
    fontFamily: 'ui-monospace, Consolas, monospace', fontSize: '14px', lineHeight: '1.6',
  },
  '.cm-content': { padding: '8px 0' },
  '.cm-line': { padding: '0 8px' },
  '.cm-gutters': { color: '#605775', backgroundColor: '#f3eff9', borderColor: '#e9e1f1' },
  '@media (pointer: coarse)': { '.cm-scroller': { fontSize: '16px' } },
});

@Component({
  selector: 'app-tex-editor',
  template: `
    <span class="label">{{ label() }}</span>
    <div #mount></div>
    @if (error()) { <p class="error" role="alert">{{ error() }}</p> }
  `,
  styles: `
    :host { display: grid; gap: 4px; min-inline-size: 0; }
    .label { font-size: 13px; font-weight: 650; }
    .error { margin: 0; color: #a33150; font-size: 13px; }
  `,
})
export class TexEditor {
  readonly label = input.required<string>();
  readonly value = model('');
  readonly required = input(false);
  readonly maxLength = input<number>();
  readonly disabled = input(false);

  private readonly mount = viewChild.required<ElementRef<HTMLElement>>('mount');
  private readonly view = signal<EditorView | null>(null);
  private readonly validationRequested = signal(false);
  private readonly settings = new Compartment();

  protected readonly error = computed(() => {
    if (!this.validationRequested()) return '';
    const value = this.value();
    if (this.required() && !value.trim()) return '请输入 LaTeX 内容。';
    if (value.includes('\0')) return 'LaTeX 内容不能包含空字符。';
    const max = this.maxLength();
    return max !== undefined && Array.from(value).length > max ? `LaTeX 内容最多 ${max} 字。` : '';
  });

  private readonly configuration = computed(() => [
    EditorView.editable.of(!this.disabled()),
    EditorState.readOnly.of(this.disabled()),
    EditorView.contentAttributes.of({
      'aria-label': this.label(),
      'aria-required': String(this.required()),
      'aria-invalid': String(!!this.error()),
      'aria-disabled': String(this.disabled()),
      autocapitalize: 'off',
      autocorrect: 'off',
      spellcheck: 'false',
    }),
  ]);

  constructor() {
    afterNextRender(() => {
      this.view.set(new EditorView({
        parent: this.mount().nativeElement,
        state: this.createState(),
      }));
    });
    effect(() => {
      const view = this.view();
      const value = this.value();
      if (view && !view.state.doc.eq(view.state.toText(value))) {
        this.validationRequested.set(false);
        // External replacements get a fresh undo history, independent of the previous document.
        view.setState(untracked(() => this.createState()));
      }
    });
    effect(() => {
      const configuration = this.configuration();
      this.view()?.dispatch({ effects: this.settings.reconfigure(configuration) });
    });
    inject(DestroyRef).onDestroy(() => this.view()?.destroy());
  }

  validate(): boolean {
    this.validationRequested.set(true);
    if (!this.error()) return true;
    this.view()?.focus();
    return false;
  }

  private createState(): EditorState {
    return EditorState.create({
      doc: this.value(),
      extensions: [
        this.settings.of(this.configuration()),
        tex,
        syntaxHighlighting(defaultHighlightStyle),
        theme,
        lineNumbers(),
        history(),
        keymap.of([...defaultKeymap, ...historyKeymap]),
        EditorView.lineWrapping,
        EditorView.updateListener.of((update) => {
          if (update.docChanged) this.value.set(update.state.doc.toString());
        }),
      ],
    });
  }
}
