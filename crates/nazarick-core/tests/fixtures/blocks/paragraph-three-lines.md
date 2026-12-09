The parser reads the text with pulldown-cmark and uses the source ranges of the events.
A block is a range of whole lines of the source, and its text is the source text.
The lines that no event covers join the previous block.

A second paragraph follows the first.
