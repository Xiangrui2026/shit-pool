import { Component, ElementRef, ViewEncapsulation, afterRenderEffect, computed, input, viewChild } from '@angular/core';
import katex from 'katex';
import { Marked, TokenizerAndRendererExtension } from 'marked';

function escaped(text: string): string {
  return text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;');
}

const blockMath: TokenizerAndRendererExtension = {
  name: 'forumBlockMath',
  level: 'block',
  start: (source) => source.indexOf('$$'),
  tokenizer(source) {
    const match = /^\$\$[ \t]*\r?\n([\s\S]+?)\r?\n\$\$[ \t]*(?=\r?\n|$)/.exec(source);
    if (match) return { type: 'forumBlockMath', raw: match[0], text: match[1] };
    return undefined;
  },
  renderer: (token) => '<div class="forum-math-display">' + escaped(token['text']) + '</div>',
};

const inlineMath: TokenizerAndRendererExtension = {
  name: 'forumInlineMath',
  level: 'inline',
  start: (source) => source.indexOf('$'),
  tokenizer(source) {
    const match = /^\$(?!\$|\s)((?:\\.|[^$\r\n\\])+?)\$(?!\$)/.exec(source);
    if (match) return { type: 'forumInlineMath', raw: match[0], text: match[1] };
    return undefined;
  },
  renderer: (token) => '<span class="forum-math-inline">' + escaped(token['text']) + '</span>',
};

const parser = new Marked({
  gfm: true,
  extensions: [blockMath, inlineMath],
  renderer: {
    html: (token) => escaped(token.text),
    image: ({ href, text }) => {
      const label = escaped(text || '图片');
      if (!/^(https?:\/\/|\/(?!\/))/i.test(href)) return label;
      const url = escaped(href).replaceAll('"', '&quot;');
      return '<a href="' + url + '">' + label + '</a>';
    },
  },
});

@Component({
  selector: 'app-markdown-content',
  template: '<div #content class="forum-markdown" [innerHTML]="html()"></div>',
  styleUrl: './markdown-content.css',
  encapsulation: ViewEncapsulation.None,
})
export class MarkdownContent {
  readonly source = input.required<string>();
  protected readonly html = computed(() => parser.parse(this.source(), { async: false }));
  private readonly content = viewChild.required<ElementRef<HTMLElement>>('content');

  constructor() {
    afterRenderEffect({
      write: () => {
        this.html();
        for (const node of this.content().nativeElement.querySelectorAll<HTMLElement>('.forum-math-inline, .forum-math-display')) {
          if (node.querySelector('.katex, .katex-error')) continue;
          katex.render(node.textContent ?? '', node, {
            displayMode: node.classList.contains('forum-math-display'),
            throwOnError: false, trust: false, maxExpand: 200, maxSize: 10,
          });
        }
      },
    });
  }
}
