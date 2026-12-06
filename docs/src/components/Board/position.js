/**
 * Plain Connect Four position logic for the site's diagrams, in the same
 * notation as the engine's CLI: sizes are rows x columns ("9x9"), columns are
 * numbered from 1, and move lists are comma separated ("5,5,4") or, up to 9
 * columns, plain digits ("554"). Discs alternate red, yellow, red...,
 * which is also true under pie and swap: a switch changes who plays which
 * colour, not the colour of the next disc.
 */

export const SIZES = ['6x7', '8x9', '9x8', '9x9', '10x10'];

export function parseSize(size = '6x7') {
  const m = /^(\d+)x(\d+)$/.exec(String(size).trim());
  if (!m) throw new Error(`Board: bad size "${size}", expected rows x columns`);
  const rows = Number(m[1]);
  const cols = Number(m[2]);
  if (rows < 4 || cols < 4 || rows > 10 || cols > 10) {
    throw new Error(`Board: size ${size} is outside 4x4 to 10x10`);
  }
  return { rows, cols };
}

/** "5,5,4" or "554" or [5, 5, 4] -> [5, 5, 4] (columns from 1). */
export function parseMoves(moves, cols) {
  if (Array.isArray(moves)) return moves.map(Number);
  const text = String(moves ?? '').trim();
  if (!text) return [];
  const parts = /[,\s]/.test(text)
    ? text.split(/[,\s]+/).filter(Boolean)
    : text.split('');
  return parts.map((p) => {
    const c = Number(p);
    if (!Number.isInteger(c) || c < 1 || c > cols) {
      throw new Error(`Board: bad column "${p}" for a board ${cols} wide`);
    }
    return c;
  });
}

/** "5:1,6:2" -> [{col: 5, row: 1}, ...] (rows from 1 at the bottom). */
export function parseCells(cells) {
  if (!cells) return [];
  if (Array.isArray(cells)) return cells;
  return String(cells)
    .split(/[,\s]+/)
    .filter(Boolean)
    .map((p) => {
      const [col, row] = p.split(':').map(Number);
      return { col, row };
    });
}

/**
 * Plays the moves out. Returns the grid (grid[row][col], both from 0 at the
 * bottom left; 0 empty, 1 red, 2 yellow), each disc with its move number,
 * and the first four-in-a-row if there is one.
 */
export function playOut(size, moves) {
  const { rows, cols } = parseSize(size);
  const list = parseMoves(moves, cols);
  const grid = Array.from({ length: rows }, () => Array(cols).fill(0));
  const heights = Array(cols).fill(0);
  const discs = [];
  let win = null;
  list.forEach((col, i) => {
    const c = col - 1;
    const r = heights[c];
    if (r >= rows) throw new Error(`Board: column ${col} is full`);
    const colour = i % 2 === 0 ? 1 : 2;
    grid[r][c] = colour;
    heights[c] += 1;
    discs.push({ row: r, col: c, colour, ply: i + 1 });
    if (!win) {
      const line = fourThrough(grid, r, c);
      if (line) win = { colour, cells: line, ply: i + 1 };
    }
  });
  return { rows, cols, grid, heights, discs, win, moves: list };
}

const DIRECTIONS = [
  [0, 1],
  [1, 0],
  [1, 1],
  [1, -1],
];

function fourThrough(grid, r, c) {
  const rows = grid.length;
  const cols = grid[0].length;
  const colour = grid[r][c];
  for (const [dr, dc] of DIRECTIONS) {
    const line = [{ row: r, col: c }];
    for (const s of [1, -1]) {
      let rr = r + dr * s;
      let cc = c + dc * s;
      while (
        rr >= 0 &&
        rr < rows &&
        cc >= 0 &&
        cc < cols &&
        grid[rr][cc] === colour
      ) {
        line.push({ row: rr, col: cc });
        rr += dr * s;
        cc += dc * s;
      }
    }
    if (line.length >= 4) return line;
  }
  return null;
}

/**
 * Empty cells that would complete four for a colour: the engine's "threat
 * cells". Used to mark threats on a diagram.
 */
export function threatCells(grid, colour) {
  const rows = grid.length;
  const cols = grid[0].length;
  const out = [];
  for (let r = 0; r < rows; r += 1) {
    for (let c = 0; c < cols; c += 1) {
      if (grid[r][c] !== 0) continue;
      grid[r][c] = colour;
      if (fourThrough(grid, r, c)) out.push({ row: r, col: c });
      grid[r][c] = 0;
    }
  }
  return out;
}

export function colourName(colour) {
  return colour === 1 ? 'Red' : 'Yellow';
}

/** A sentence a screen reader can use in place of the picture. */
export function describe(size, position, sideToMove) {
  const { moves, win } = position;
  const parts = [`A ${size} Connect Four board`];
  if (moves.length === 0) {
    parts.push('with no discs yet');
  } else {
    parts.push(
      `after ${moves.length} ${moves.length === 1 ? 'move' : 'moves'} in columns ${moves.join(', ')}`
    );
  }
  let text = `${parts.join(' ')}.`;
  if (win) {
    text += ` ${colourName(win.colour)} has four in a row.`;
  } else if (sideToMove) {
    text += ` ${sideToMove} to move.`;
  }
  return text;
}
