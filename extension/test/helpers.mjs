// Shared helpers for the tests: load bga.js the way Chrome does (a plain
// script that sets globalThis.C4BGA), and build BGA-shaped squares.
import '../src/bga.js';

export const C4BGA = globalThis.C4BGA;

/**
 * Squares as the content script reads them from BGA's page, after these
 * drops (columns from 1). colorOf(i) gives the BGA colour of the i-th disc
 * (from 0); by default red, yellow, red, ...
 */
export function squaresAfter(rows, cols, drops, colorOf) {
  const color = colorOf || ((i) => (i % 2 === 0 ? 'ff0000' : 'ffff00'));
  const heights = Array(cols).fill(0);
  const at = new Map();
  let last = null;
  drops.forEach((c, i) => {
    const h = heights[c - 1]++;
    const y = rows - h; // y = 1 is the top row
    at.set(`${c},${y}`, color(i));
    last = `${c},${y}`;
  });
  const squares = [];
  for (let x = 1; x <= cols; x++) {
    for (let y = 1; y <= rows; y++) {
      const key = `${x},${y}`;
      squares.push({ x, y, color: at.get(key) || null, last: key === last });
    }
  }
  return squares;
}
