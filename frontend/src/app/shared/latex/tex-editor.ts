import { Component, input, model, viewChild } from '@angular/core';
import { StreamLanguage } from '@codemirror/language';
import { stex } from '@codemirror/legacy-modes/mode/stex';

import { SourceEditor } from '../code-editor/source-editor';

@Component({
  selector: 'app-tex-editor',
  imports: [SourceEditor],
  template: `
    <app-source-editor [label]="label()" [language]="tex" [(value)]="value"
      [maxLength]="maxLength()" [required]="required()" [disabled]="disabled()" />
  `,
})
export class TexEditor {
  readonly label = input.required<string>();
  readonly value = model('');
  readonly maxLength = input<number>();
  readonly required = input(false);
  readonly disabled = input(false);
  private readonly editor = viewChild.required(SourceEditor);
  protected readonly tex = StreamLanguage.define(stex);

  validate(): boolean {
    return this.editor().validate();
  }
}
