import {describe, it, expect} from 'vitest';
import {falseMermaid} from './falseMermaid.js';
import {loadMermaid, renderMermaid} from './mermaid.js';

describe('loadMermaid', () => {
  it('sets the configuration of Mermaid one time, with the strict security level', async () => {
    await loadMermaid();
    await loadMermaid();

    expect(falseMermaid.initialize).toHaveBeenCalledTimes(1);
    expect(falseMermaid.initialize).toHaveBeenCalledWith({
      startOnLoad: false,
      securityLevel: 'strict',
      theme: 'default'
    });
  });
});

describe('renderMermaid', () => {
  it('gives the SVG of Mermaid, and gives a new id on each call', async () => {
    falseMermaid.render.mockResolvedValue({svg: '<svg data-mermaid="a"></svg>'});

    const first = await renderMermaid('graph LR\n  A --> B');
    const second = await renderMermaid('graph LR\n  A --> B');

    expect(first).toBe('<svg data-mermaid="a"></svg>');
    expect(second).toBe('<svg data-mermaid="a"></svg>');
    expect(falseMermaid.render).toHaveBeenCalledTimes(2);
    const ids = falseMermaid.render.mock.calls.map((call) => call[0]);
    expect(ids[0]).toMatch(/^mermaid-[1-9][0-9]*$/);
    expect(ids[1]).not.toBe(ids[0]);
    // The text of the diagram is the second argument, without change.
    expect(falseMermaid.render.mock.calls[0]![1]).toBe('graph LR\n  A --> B');
  });

  it('removes the element of the id that Mermaid left in the document', async () => {
    falseMermaid.render.mockImplementation((id: string) => {
      const left = document.createElement('div');
      left.id = `d${id}`;
      left.textContent = 'the element of an error';
      document.body.appendChild(left);
      return Promise.resolve({svg: '<svg></svg>'});
    });

    await renderMermaid('graph LR\n  A --> B');

    expect(document.body.querySelector('[id^="dmermaid-"]')).toBeNull();
  });

  it('is the rejection of Mermaid when the text is not a diagram, and removes the element too', async () => {
    falseMermaid.render.mockImplementation((id: string) => {
      const left = document.createElement('div');
      left.id = `d${id}`;
      document.body.appendChild(left);
      return Promise.reject(new Error('Parse error on line 2'));
    });

    await expect(renderMermaid('flowchart LR\n  A -->')).rejects.toThrow('Parse error on line 2');
    expect(document.body.querySelector('[id^="dmermaid-"]')).toBeNull();
  });
});
