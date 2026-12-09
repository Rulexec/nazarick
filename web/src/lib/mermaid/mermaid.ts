/**
 * The render of a Mermaid diagram to SVG, with the package `mermaid`.
 *
 * The package is large. The module loads it with a dynamic `import` at the first call of
 * `renderMermaid`, and one time only: Vite puts the package in a chunk that a page loads
 * when it shows a diagram, not at the load of the page.
 *
 * The SVG goes to the DOM with `{@html}`, and the text of a diagram comes from the base:
 * an agent can write it. Thus `initialize` sets `securityLevel` to `strict`. With this
 * value, the tags in the labels are encoded and the clicks are disabled.
 *
 * The module reads nothing before its first call: a page with no diagram does not load the
 * package and does not touch the document.
 */

/** The type of the default export of the package `mermaid`. */
export type MermaidPackage = typeof import('mermaid')['default'];

/** The promise of the package after its `initialize`, or `null` before the first call. */
let loaded: Promise<MermaidPackage> | null = null;

/** Grows on each render: the id of the SVG of Mermaid is unique in the page. */
let renderCounter = 0;

/**
 * Loads the package and sets its configuration, one time.
 *
 * When the load fails, the next call loads the package again.
 *
 * @returns The package, after `initialize`.
 */
export function loadMermaid(): Promise<MermaidPackage> {
  if (loaded === null) {
    loaded = import('mermaid')
      .then((module) => {
        module.default.initialize({
          startOnLoad: false,
          securityLevel: 'strict',
          theme: 'default'
        });
        return module.default;
      })
      .catch((error: unknown) => {
        loaded = null;
        throw error;
      });
  }
  return loaded;
}

/**
 * Renders the text of a diagram.
 *
 * After the render, the function removes the element `#d<id>` when Mermaid left it in the
 * document (it does so on some errors).
 *
 * @param source - The Mermaid text of the diagram, without the fences.
 * @returns The SVG of the diagram.
 * @throws The error of Mermaid when the text is not a diagram that Mermaid reads.
 */
export async function renderMermaid(source: string): Promise<string> {
  const id = `mermaid-${++renderCounter}`;
  const mermaid = await loadMermaid();
  try {
    const { svg } = await mermaid.render(id, source);
    return svg;
  } finally {
    document.getElementById(`d${id}`)?.remove();
  }
}
