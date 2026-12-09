import {describe, it, expect} from 'vitest';
import {POPUP_MARGIN, popupTop} from './popup.js';

describe('popupTop', () => {
  it('opens under the selection when the popup has room', () => {
    expect(popupTop(200, 180, 240, 768)).toBe(200);
    // The last position with room: the popup ends at the margin.
    expect(popupTop(520, 500, 240, 768)).toBe(520);
  });

  it('opens above the selection when the popup has no room under it', () => {
    // 521 + 240 = 761: one pixel below the margin.
    expect(popupTop(521, 500, 240, 768)).toBe(260);
    expect(popupTop(740, 720, 300, 768)).toBe(420);
  });

  it('never goes above the top of the window', () => {
    expect(popupTop(740, 100, 300, 768)).toBe(POPUP_MARGIN);
    // A popup taller than the window starts at the margin.
    expect(popupTop(500, 480, 900, 768)).toBe(POPUP_MARGIN);
  });

  it('uses the bottom of the selection when its top is unknown', () => {
    expect(popupTop(700, 700, 200, 768)).toBe(500);
  });
});
