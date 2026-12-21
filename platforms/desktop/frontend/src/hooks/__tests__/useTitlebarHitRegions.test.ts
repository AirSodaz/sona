import { describe, expect, it } from 'vitest';
import {
  computeCaptionHitRects,
  computeModalStripHitRects,
  HEADER_INTERACTIVE_SELECTOR,
  toPhysicalRect,
} from '../useTitlebarHitRegions';

describe('useTitlebarHitRegions helpers', () => {
  it('excludes explicit non-drag regions from header hit-testing', () => {
    const header = document.createElement('header');
    const customControl = document.createElement('div');
    customControl.setAttribute('data-tauri-drag-region', 'false');
    header.appendChild(customControl);

    expect(Array.from(header.querySelectorAll(HEADER_INTERACTIVE_SELECTOR))).toContain(
      customControl
    );
  });

  it('converts CSS rects to rounded physical-pixel rects', () => {
    expect(toPhysicalRect({ left: 10, top: 0, right: 56, bottom: 48 }, 1.25)).toEqual({
      x: 13,
      y: 0,
      width: 57,
      height: 60,
    });
    expect(toPhysicalRect({ left: 10, top: 0, right: 10, bottom: 48 }, 1)).toBeNull();
  });

  it('subtracts overlapping interactive rects and merges adjacent exclusions', () => {
    const header = { left: 0, top: 0, right: 1200, bottom: 48 };
    const exclusions = [
      { left: 60, top: 8, right: 200, bottom: 40 },
      { left: 450, top: 6, right: 750, bottom: 42 },
      { left: 740, top: 6, right: 780, bottom: 42 },
      { left: 950, top: 8, right: 1050, bottom: 40 },
      { left: 1062, top: 0, right: 1200, bottom: 48 },
      // Below the header band: ignored.
      { left: 250, top: 60, right: 400, bottom: 120 },
    ];

    expect(computeCaptionHitRects(header, exclusions, 1)).toEqual([
      { x: 0, y: 0, width: 60, height: 48 },
      { x: 200, y: 0, width: 250, height: 48 },
      { x: 780, y: 0, width: 170, height: 48 },
      { x: 1050, y: 0, width: 12, height: 48 },
    ]);
  });

  it('scales draggable strips cleanly by devicePixelRatio', () => {
    const header = { left: 0, top: 0, right: 400, bottom: 48 };
    const exclusions = [{ left: 100, top: 0, right: 200, bottom: 48 }];
    expect(computeCaptionHitRects(header, exclusions, 2)).toEqual([
      { x: 0, y: 0, width: 200, height: 96 },
      { x: 400, y: 0, width: 400, height: 96 },
    ]);
  });

  it('subtracts an overlapping modal shell from the 48px modal drag strip in 2D', () => {
    const strip = { left: 0, top: 0, right: 1062, bottom: 48 };

    // Modal shell below the title bar leaves the full 48px strip intact.
    expect(
      computeModalStripHitRects(strip, { left: 100, top: 64, right: 900, bottom: 600 }, 1)
    ).toEqual([{ x: 0, y: 0, width: 1062, height: 48 }]);

    // Short viewport: modal shell reaches y=24 into the 48px strip, leaving top, left, and right strips.
    expect(
      computeModalStripHitRects(strip, { left: 100, top: 24, right: 900, bottom: 600 }, 1)
    ).toEqual([
      { x: 0, y: 0, width: 1062, height: 24 },
      { x: 0, y: 24, width: 100, height: 24 },
      { x: 900, y: 24, width: 162, height: 24 },
    ]);

    // Shell spanning the full top band leaves only left and right side strips.
    expect(
      computeModalStripHitRects(strip, { left: 200, top: 0, right: 800, bottom: 500 }, 2)
    ).toEqual([
      { x: 0, y: 0, width: 400, height: 96 },
      { x: 1600, y: 0, width: 524, height: 96 },
    ]);
  });
});
