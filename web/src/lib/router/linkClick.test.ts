import {describe, it, expect, afterEach} from 'vitest';
import {isReplaceLink, linkAnchorOf, locationOfLinkClick} from './linkClick.js';

/** Makes an anchor in the page, with the attributes of the test. */
function anchor(attrs: Record<string, string> = {}, text = 'link'): HTMLAnchorElement {
  const element = document.createElement('a');
  element.href = '/items/7';
  for (const [name, value] of Object.entries(attrs)) {
    element.setAttribute(name, value);
  }
  element.textContent = text;
  document.body.append(element);
  return element;
}

/** The click on an element, with the values of the test. The click bubbles and can be prevented. */
function click(target: Element, init: MouseEventInit = {}): MouseEvent {
  const event = new MouseEvent('click', {bubbles: true, cancelable: true, button: 0, ...init});
  target.dispatchEvent(event);
  return event;
}

describe('locationOfLinkClick', () => {
  afterEach(() => {
    document.body.innerHTML = '';
  });

  it('gives the location of a plain click on a link of the same origin', () => {
    const link = anchor();

    expect(locationOfLinkClick(click(link))).toEqual({
      path: '/items/7',
      search: new URLSearchParams(),
      hash: ''
    });
  });

  it('reads the query string and the hash', () => {
    const link = anchor({href: '/search?query=a%20b&kinds=task#x'});

    expect(locationOfLinkClick(click(link))).toEqual({
      path: '/search',
      search: new URLSearchParams('query=a%20b&kinds=task'),
      hash: '#x'
    });
  });

  it('gives the location when the target is a child of the link', () => {
    const link = anchor();
    link.innerHTML = '<span>the <b>text</b></span>';

    const event = locationOfLinkClick(click(link.querySelector('b')!));

    expect(event).toEqual({path: '/items/7', search: new URLSearchParams(), hash: ''});
  });

  it.each(['metaKey', 'ctrlKey', 'shiftKey', 'altKey'] as const)(
    'gives null when %s is down',
    (key) => {
      const link = anchor();

      expect(locationOfLinkClick(click(link, {[key]: true}))).toBeNull();
    }
  );

  it.each([1, 2])('gives null when the button is %i', (button) => {
    const link = anchor();

    expect(locationOfLinkClick(click(link, {button}))).toBeNull();
  });

  it('gives null when a handler prevented the event before', () => {
    anchor();

    const prevented = new MouseEvent('click', {bubbles: true, cancelable: true, button: 0});
    prevented.preventDefault();

    expect(locationOfLinkClick(prevented)).toBeNull();
  });

  it('gives null when the link has target or download', () => {
    expect(locationOfLinkClick(click(anchor({target: '_blank'})))).toBeNull();
    expect(locationOfLinkClick(click(anchor({download: 'x.md'})))).toBeNull();
  });

  it('gives null for mailto and for an address of another origin', () => {
    expect(locationOfLinkClick(click(anchor({href: 'mailto:a@b.c'})))).toBeNull();
    expect(locationOfLinkClick(click(anchor({href: 'https://example.com/items/7'})))).toBeNull();
  });

  it('gives null when the click is not on a link, or has no element as its target', () => {
    const button = document.createElement('button');
    document.body.append(button);

    expect(locationOfLinkClick(click(button))).toBeNull();
    expect(linkAnchorOf(new MouseEvent('click'))).toBeNull();
  });

  it('resolves a hash and a relative address against the page', () => {
    const hash = locationOfLinkClick(click(anchor({href: '#block-abc'})));
    expect(hash!.hash).toBe('#block-abc');

    const relative = locationOfLinkClick(click(anchor({href: '../history'})));
    expect(relative!.path).toBe('/history');
  });

  it('gives the location of an anchor of SVG from its attribute href, when the click is on a shape in it', () => {
    // A node of the page `/graph`: an `<a>` in an `<svg>`. jsdom has no `SVGAElement`, thus
    // the anchor has its attribute only.
    const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    const svgAnchor = document.createElementNS('http://www.w3.org/2000/svg', 'a');
    svgAnchor.setAttribute('href', '/items/7?view=page#block-abc');
    const circle = document.createElementNS('http://www.w3.org/2000/svg', 'circle');
    svgAnchor.append(circle);
    svg.append(svgAnchor);
    document.body.append(svg);

    const event = click(circle);

    expect(linkAnchorOf(event)).toBe(svgAnchor);
    expect(locationOfLinkClick(event)).toEqual({
      path: '/items/7',
      search: new URLSearchParams('view=page'),
      hash: '#block-abc'
    });
  });
});

describe('isReplaceLink', () => {
  afterEach(() => {
    document.body.innerHTML = '';
  });

  it('is true when the link has data-router="replace"', () => {
    expect(isReplaceLink(click(anchor({'data-router': 'replace'})))).toBe(true);
  });

  it('is false for another link, and for a click that is not a plain click', () => {
    expect(isReplaceLink(click(anchor()))).toBe(false);
    expect(isReplaceLink(click(anchor({'data-router': 'replace'}), {metaKey: true}))).toBe(false);
  });

  it('is true for an anchor of SVG with data-router="replace"', () => {
    const svgAnchor = document.createElementNS('http://www.w3.org/2000/svg', 'a');
    svgAnchor.setAttribute('href', '/items/7');
    svgAnchor.setAttribute('data-router', 'replace');
    document.body.append(svgAnchor);

    expect(isReplaceLink(click(svgAnchor))).toBe(true);
  });
});
