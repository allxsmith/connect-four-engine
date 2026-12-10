---
title: Practice board
description: Try the Board Game Arena helper extension when nobody is online, on this site's practice table, with a built-in opponent, every board size and the pie and swap rules.
---

Connect Four on [Board Game Arena](https://boardgamearena.com) is quiet, so
there isn't always someone to play when you want to try the
[helper extension](./bga-extension.md). The [practice board](/practice) is a
table on this site laid out the way BGA lays out its own, with a built-in
opponent. The extension runs there exactly as it does on BGA: same badge,
same buttons, same checks.

It is this project's own page, not Board Game Arena. Nothing on it reaches
BGA, and no game there counts anywhere.

## Use it

1. [Install the extension](./bga-extension.md#install). If your copy is
   from a release older than this page, update it (unzip the new release over
   it, then reload it in `chrome://extensions`): older copies only run on BGA.
2. Open the [practice board](/practice). The page says whether it sees the
   helper's badge.
3. Pick the board, the opening rule, your seat and the opponent. Any change
   deals a new table, as does **New table**.
4. The badge reads **Practice board (Training mode)**. Click **Turn on for
   this game** and try Suggest, Confirm and Auto, as at a BGA table.

## The settings

| Setting                 | What it does                                                                                                                                               |
| ----------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Board**               | 6x7, 8x9, 9x8, 9x9 or 10x10 (rows x columns, as BGA writes them).                                                                                          |
| **Opening rule**        | None, pie or swap. Under swap you (or the opponent) place three discs, then the second player swaps colours or keeps them by dropping a disc.              |
| **You are**             | The first or the second player.                                                                                                                            |
| **Opponent**            | Random (any legal move), Casual (the engine at 0.2 s a move, with one random move in three) or Engine (full strength, on the table's clock).               |
| **Clock**               | A real-time clock with a per-move increment, which the helper plays to, or no clock, where it thinks for the fixed time in its options. Running out loses. |
| **Table type**          | Training mode (unrated, the default), Normal mode (rated) or Arena mode to check your approved opponents.                                                  |
| **Opponent's username** | The name the helper sees. Put it on your approved list to try a rated table.                                                                               |
| **Confirm each move**   | Asks you to confirm each disc, as BGA can. In Auto the helper presses Confirm.                                                                             |
| **More: after a swap**  | Recolour the players (the discs stay) or the discs (the players stay). BGA can show a colour switch either way, and the helper reads both.                 |

Under the board, **Moves so far** lists the game in the engine's notation
(columns from 1, plus `swap` or `keep`), the same words the
[`c4` command line](../cli/overview.md) takes. Paste them into
`c4 analyze` to look at a position again.

## How it matches BGA

The table copies only the parts of BGA's page that the extension reads, in
this site's own look:

- the squares `#square_X_Y` (column from 1, row from 1 at the top), each disc
  a `div.disc.disccolor_ff0000` or `disccolor_ffff00` inside its square, and
  the last move's square marked `lastMove`;
- BGA's game object: the game's name, your player id, the players with their
  colours and names, the game state (`playerTurn`, `playerTurnOrSwap`,
  `confirmMove`, `gameEnd`) and whose turn it is;
- the table's options: board size, opening rule, game speed with its
  increment, and game mode;
- each player's clock (`#timeToThink_<player id>`) and name, and the **Swap
  colours** and **Confirm** buttons.

The rules are the engine's, the same as the [opening rules](../variants/opening-rules.mdx)
page. The extension knows the practice board by its address (this site and
its pull request previews) and says so in the badge; everything else goes
through the same checks as on BGA.

## How it's tested

The table is plain JavaScript with no framework
(`docs/src/components/PracticeTable/table.js`), so the extension's browser
tests load the very same file. CI loads the built extension into Chromium
on that table and auto-plays a whole game on every board size and opening
rule, from both seats, with both ways of recolouring after a swap, with the
opponent keeping and swapping, with confirm on, and on a clock; the helper
must win every one without a misread. It also checks that the practice board
reads as a Training table, that a rated practice table switches on only
against an approved opponent and never auto-plays, and that Arena does the
same.
See [How it's built and tested](./bga-extension.md#how-its-built-and-tested).
