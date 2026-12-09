import { describe, it, expect } from 'vitest';
import { isSafeHref, isSafeImageSrc, renderMarkdown } from './renderMarkdown.js';

describe('renderMarkdown: the raw HTML is escaped', () => {
  it('shows the text of a script tag and writes no tag', () => {
    const html = renderMarkdown('Before.\n\n<script>alert(1)</script>\n\nAfter.\n');
    expect(html).not.toContain('<script');
    expect(html).toContain('&lt;script&gt;alert(1)&lt;/script&gt;');
  });

  it('shows an image with an event handler as text', () => {
    const html = renderMarkdown('Text <img src=x onerror=alert(1)> end.\n');
    expect(html).not.toContain('<img');
    expect(html).toContain('&lt;img src=x onerror=alert(1)&gt;');
  });

  it('shows an HTML block as text', () => {
    const html = renderMarkdown('<div class="box">\nText.\n</div>\n');
    expect(html).not.toContain('<div');
    expect(html).toContain('&lt;div class=&quot;box&quot;&gt;');
  });

  it('shows an iframe as text', () => {
    const html = renderMarkdown('<iframe src="https://evil.example"></iframe>\n');
    expect(html).not.toContain('<iframe');
  });
});

describe('renderMarkdown: a link with an unsafe scheme is text', () => {
  it('renders a javascript link as its text', () => {
    const html = renderMarkdown('Click [here](javascript:alert(1)) now.\n');
    expect(html).not.toContain('<a');
    expect(html).not.toContain('javascript:');
    expect(html).toContain('Click here now.');
  });

  it('renders a data link as its text', () => {
    const html = renderMarkdown('[file](data:text/html;base64,PHNjcmlwdD4=)\n');
    expect(html).not.toContain('<a');
    expect(html).toContain('file');
  });

  it('renders an autolink with an unsafe scheme as its text', () => {
    const html = renderMarkdown('<javascript:alert(1)>\n');
    expect(html).not.toContain('<a');
  });

  it.each([
    ['https://example.com/a?b=1'],
    ['http://example.com'],
    ['mailto:nova@example.com'],
    ['/items/7'],
    ['/items/7#block-abcd1234'],
    ['#block-abcd1234'],
    ['../doc/page']
  ])('renders a link with the target %s as a link', (href) => {
    const html = renderMarkdown(`[text](${href})\n`);
    expect(html).toContain('<a href="');
    expect(html).toContain('>text</a>');
  });

  it('keeps the title of a safe link', () => {
    const html = renderMarkdown('[text](https://example.com "the title")\n');
    expect(html).toContain('<a href="https://example.com" title="the title">text</a>');
  });

  it('renders the markup inside an unsafe link', () => {
    const html = renderMarkdown('[**bold** text](vbscript:msgbox)\n');
    expect(html).toContain('<strong>bold</strong> text');
    expect(html).not.toContain('<a');
  });
});

describe('renderMarkdown: an image with an unsafe source is its alternative text', () => {
  it('renders an image with a data URL as its alternative text', () => {
    const html = renderMarkdown('![the logo](data:image/png;base64,iVBORw0KGgo=)\n');
    expect(html).toBe('<p>the logo</p>\n');
  });

  it('renders an image with a javascript URL as its alternative text', () => {
    const html = renderMarkdown('![x](javascript:alert(1))\n');
    expect(html).toBe('<p>x</p>\n');
  });

  it('renders an image with a relative path as its alternative text', () => {
    const html = renderMarkdown('![the schema](/files/schema.png)\n');
    expect(html).toBe('<p>the schema</p>\n');
  });

  it('escapes the alternative text of an unsafe image', () => {
    const html = renderMarkdown('![a <b> & c](data:image/png;base64,x)\n');
    expect(html).toContain('a &lt;b&gt; &amp; c');
    expect(html).not.toContain('<b>');
  });

  it('renders an image with an https URL as an image', () => {
    const html = renderMarkdown('![the logo](https://example.com/logo.png "the title")\n');
    expect(html).toBe(
      '<p><img src="https://example.com/logo.png" alt="the logo" title="the title"></p>\n'
    );
  });

  it('renders an image with an http URL as an image', () => {
    const html = renderMarkdown('![the logo](http://example.com/logo.png)\n');
    expect(html).toContain('<img src="http://example.com/logo.png" alt="the logo">');
  });

  it('renders an image with markup in its alternative text as that text', () => {
    const html = renderMarkdown('![**bold**](https://example.com/a.png)\n');
    expect(html).toContain('<img src="https://example.com/a.png" alt="bold">');
  });

  it('renders an image inside a link with an unsafe source as text', () => {
    const html = renderMarkdown('[![x](data:image/png;base64,x)](https://example.com)\n');
    expect(html).not.toContain('<img');
    expect(html).toContain('<a href="https://example.com">x</a>');
  });
});

describe('isSafeImageSrc', () => {
  it.each([
    ['https://example.com/a.png', true],
    ['HTTP://example.com/a.png', true],
    ['/files/a.png', false],
    ['files/a.png', false],
    ['', false],
    ['data:image/png;base64,x', false],
    ['javascript:alert(1)', false],
    ['java\tscript:alert(1)', false],
    ['&#106;avascript:alert(1)', false],
    ['file:///etc/passwd', false],
    ['mailto:a@b.c', false]
  ])('gives %s for %j', (src, expected) => {
    expect(isSafeImageSrc(src)).toBe(expected);
  });
});

describe('isSafeHref', () => {
  it.each([
    ['https://example.com', true],
    ['HTTPS://example.com', true],
    ['mailto:a@b.c', true],
    ['/items/7', true],
    ['#anchor', true],
    ['', true],
    ['javascript:alert(1)', false],
    ['JAVASCRIPT:alert(1)', false],
    ['java\tscript:alert(1)', false],
    ['java\nscript:alert(1)', false],
    [' javascript:alert(1)', false],
    ['&#106;avascript:alert(1)', false],
    ['&#x6A;avascript:alert(1)', false],
    ['data:text/html,x', false],
    ['vbscript:x', false],
    ['file:///etc/passwd', false],
    ['ftp://example.com', false]
  ])('gives %s for %j', (href, expected) => {
    expect(isSafeHref(href)).toBe(expected);
  });
});

describe('renderMarkdown: the constructs of GFM and of Markdown', () => {
  it('renders emphasis and code', () => {
    expect(renderMarkdown('**text** and `code` and *em*.\n')).toBe(
      '<p><strong>text</strong> and <code>code</code> and <em>em</em>.</p>\n'
    );
  });

  it('renders a table', () => {
    const html = renderMarkdown('| a | b |\n|---|---|\n| 1 | 2 |\n');
    expect(html).toContain('<table>');
    expect(html).toContain('<th>a</th>');
    expect(html).toContain('<td>1</td>');
  });

  it('renders a task list', () => {
    const html = renderMarkdown('- [x] done\n- [ ] todo\n');
    expect(html).toContain('<input disabled="" type="checkbox"');
    expect(html).toContain('checked=""');
  });

  it('escapes the text of a code block and of a code span', () => {
    expect(renderMarkdown('```\n<script>\n```\n')).toBe('<pre><code>&lt;script&gt;\n</code></pre>\n');
    expect(renderMarkdown('`<b>`\n')).toBe('<p><code>&lt;b&gt;</code></p>\n');
  });

  it('renders a blockquote and a nested list', () => {
    const html = renderMarkdown('> quoted\n\n- parent\n  - child\n');
    expect(html).toContain('<blockquote>');
    expect(html).toContain('<li>parent<ul>\n<li>child</li>\n</ul>\n</li>');
  });

  it('renders a safe link with its target encoded', () => {
    expect(renderMarkdown('[a & b](/items/7?x=1&y=2)\n')).toBe(
      '<p><a href="/items/7?x=1&amp;y=2">a &amp; b</a></p>\n'
    );
  });

  it('gives an empty string for an empty text', () => {
    expect(renderMarkdown('')).toBe('');
  });
});
