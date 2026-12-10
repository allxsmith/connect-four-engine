---
title: Board Game Arena helper (Chrome extension)
description: A Chrome extension that shows the engine's move on Board Game Arena's Connect Four, for friendly games with people who know. Installing it, what it reads, rated games against approved opponents, suggest, confirm and auto-play, reviewing a finished game, and its limits.
---

The extension in [`extension/`](https://github.com/allxsmith/connect-four-engine/tree/main/extension)
puts the engine on [Board Game Arena](https://boardgamearena.com)'s Connect
Four table. It reads the board, runs the same engine as the
[play page](./play-in-browser.md) on your computer, and shows its move in a
badge on the page. By default it only suggests: you play the move yourself.

:::danger Friendly games only

BGA's terms of use forbid automated play and outside help in games, and an
account that uses a bot can be closed. Use this only **with people who know
you're using it**, such as a friendly match with family: in unrated (Training
mode) games, or in rated and Arena games against the opponents you list in
the options (see [Rated games](#rated-games-against-approved-opponents)).
Never use it in tournaments or against strangers. Any risk to your BGA account is
yours, and a rated game it helped in still counts on both players' ratings.

:::

## What it will and won't do

- **Off until you switch it on.** At every table the badge starts as OFF.
  You switch it on for that one game with **Turn on for this game**. A new
  table starts off again.
- **Only at tables you play at, and only friendly ones.** It switches on
  when the table's game mode reads as Training mode, or at a rated (Normal
  mode) or Arena table when your opponent is on your
  [approved list](#rated-games-against-approved-opponents). At any other rated
  or Arena table, while watching someone else's game, or when it can't tell,
  the badge says why it is off and offers no way to switch on.
- **Replays: analysis only.** In a BGA replay you can switch it on to see the
  engine's move for each position. It never clicks there.
- **Reviews only finished games.** **Review this game** shows up once a game
  is over, never while one is still being played (see
  [Game review](#game-review)).
- **Nothing hidden.** The badge is on the page the whole time it runs, and
  in auto-play it turns red and says AUTO-PLAY ON. There is no fake human
  timing: auto-play moves as soon as the engine has answered, except for a
  fixed pause (see [The fixed pause](#the-fixed-pause)).
- **It stops on a doubt.** If the board doesn't add up (a disc it can't
  place, a colour count that's off, a size that doesn't match the table's
  options), or BGA asks for a colour switch when the opening rule says it
  shouldn't, it shows the problem and stops auto-play.

## Suggest, confirm and auto-play

| Mode        | What happens on your turn                                                                                       |
| ----------- | --------------------------------------------------------------------------------------------------------------- |
| **Suggest** | The default. The badge names the move (a column, or swap or keep colours) and outlines the square. You play it. |
| **Confirm** | The same, with a **Play it** button that drops the disc (or presses BGA's swap button) for you.                 |
| **Auto**    | It plays its own moves, and presses BGA's confirm button when your table asks you to confirm moves.             |

**Play it** keeps its place on the badge in every mode, so the buttons beside
it never move. It is greyed out whenever there is nothing for it to play: in
Suggest and Auto, on your opponent's turn, and while the engine is still
thinking. Hover over it to see why.

Auto has two locks. First tick **Let me pick Auto at a table** in the
extension's options (it is off when you install). Then, at each table, pick
**Auto** on the badge after switching it on. **Stop** goes back to suggest,
and so does any doubt about the board or a click that didn't register.

Auto is for Training tables, and for Arena tables where every opponent is on
your [approved list](#rated-games-against-approved-opponents), so you can show
a friend the engine playing by itself. At other rated (Normal mode) tables the
**Auto** button stays greyed out, even against an approved opponent. At an
Arena table Auto is for the opponent you picked it against: if their name
can't be read or changes, even to another approved name, it goes back to
suggest, and a name that's no longer approved switches the helper off.

### The fixed pause

So the board doesn't jump the instant your opponent moves, every auto-played
move takes at least **1 second**, counted from when the engine starts on it.
Only quick moves (book moves, forced blocks) wait; a move the engine thinks
about for longer plays as soon as it's ready. The pause is the same every
move, never random, and while it waits the badge says "Fixed pause: every
move takes at least 1 s". There's no pause when your clock is under 30
seconds. Change it, or set 0 for none, under **Fixed pause** in the
extension's options (up to 10 seconds).

## Thinking on the opponent's time

While the helper is on at a table and it is your opponent's turn, the engine
keeps searching their position, so when your turn comes its suggestion goes
deeper on the same clock ([Pondering](../how-it-works/pondering.md)). It
thinks only while the helper is switched on for that game and only on their
turn, and stops when your turn starts, the game ends or you switch the helper
off. Untick **Think on the opponent's time** in the options to turn it off.

## Rated games against approved opponents

Out of the box the helper stays off in every rated game, Arena included. To
use it in rated or Arena games against someone who knows about it, such as a
family member who plays rated games with you, list their BGA usernames in the
extension's options:

1. Open the options (click the extension's icon, or **Details > Extension
   options** in `chrome://extensions`).
2. Under **Rated games**, paste each username into **Approved opponents for
   rated games**, one per line. Add every account they play from. Capital
   letters, spaces before or after a name and extra spaces inside it don't
   matter, but every other letter must match. It saves as you
   type, and shows how many names are on the list.

At a rated table the badge then reads, for example, "Rated game against
DadPlays, on your approved list", with **Turn on for this game**, and at an
Arena table "Arena game against DadPlays, on your approved list". It switches
on only when every opponent at the table is on the list, and stays off with
"Off: rated game" (or "Off: Arena game") against anyone else, or when it
can't read the opponent's name. At a rated table it suggests, or confirms with
**Play it**, and never auto-plays. At an Arena table against approved names
you can also pick **Auto**, once auto-play is allowed in the options.
Taking a name off the list during a game switches the helper off at once.

The list is kept in Chrome's synced storage, like the other settings. Empty
(the default) means the helper stays off in every rated and Arena game.

## What it reads

It runs on BGA's pages and on this site's [practice board](./practice-board.md)
(connect4.allxsmith.com and its pull request previews), and nowhere else.
From the page, and nothing else:

- the board: the squares and the disc colours in them, and the last move's
  mark;
- the table's options: board size, opening rule, game speed and game mode;
- the players' usernames, to check a rated game's opponent against your
  approved list;
- the game's state (whose turn, and whether it's the swap or pie decision)
  and your own clock.

It works out whose disc is whose from the board alone, so it doesn't matter
whether BGA recolours the players or the discs after a switch. For a
[game review](#game-review) it also needs the order the discs went in: it
takes that from BGA's game log on the page, or from the moves it saw while
the page was open, or from the log panel's text, and checks each against the
board before using it. Under
the [swap and pie rules](../variants/opening-rules.mdx) the engine makes the
decision too: keeping means playing a disc, swapping means BGA's swap button.

The engine gets your remaining time and the game speed's per-move increment
through the same [time manager](../how-it-works/time-manager.md) as `c4`. When
the page shows no clock (turn-based games, replays) it thinks for a fixed time
per move, 3 seconds unless you change it in the options. Nothing is sent
anywhere: the engine runs inside the extension, and its game logs stay on your
computer.

## Install

It isn't in the Chrome Web Store. Load it into Chrome (or Edge, Brave and
other Chromium browsers) from a folder, in one of two ways.

**From a release (recommended).** Each
[release](https://github.com/allxsmith/connect-four-engine/releases/latest)
has the extension as `connect-four-bga-extension-vX.Y.Z.zip`, with
`SHA256SUMS` beside it. Download both, check the zip, and unzip it into a
folder of its own:

```sh
sha256sum --check --ignore-missing SHA256SUMS        # Linux; prints "OK"
shasum -a 256 --check --ignore-missing SHA256SUMS    # macOS; prints "OK"
mkdir bga-extension && unzip connect-four-bga-extension-v*.zip -d bga-extension
```

On Windows, compare `Get-FileHash` in PowerShell with the zip's line in
`SHA256SUMS`, then Extract All. [Download a release](./download.md#check-a-download)
explains the checks.

**Between releases**, every run of the
[Extension workflow](https://github.com/allxsmith/connect-four-engine/actions/workflows/extension.yml)
on `main` keeps the extension it built as an artifact named
`connect-four-bga-extension` for 30 days. It has no checksum; use it only to
try a change that isn't released yet.

**From source.** You need Node 22, pnpm and Rust with the WebAssembly target:

```sh
rustup target add wasm32-unknown-unknown
pnpm install
pnpm --filter extension build   # builds the engine, writes extension/dist/
```

Then in Chrome:

1. Open `chrome://extensions` and switch on **Developer mode** (top right).
2. Click **Load unpacked** and pick the folder: the unzipped release (the
   folder with `manifest.json` in it), the unzipped artifact, or
   `extension/dist`.
3. The options page opens. Read it, set what you want, and keep auto-play off
   until you've watched it suggest for a game or two.

To update, unzip the new release over the same folder (or rebuild), then
click the reload arrow on the extension's card in `chrome://extensions`. Its
version is on that card.

## First game

1. Make a **Training mode** table for Connect Four on BGA and invite the
   people you're playing, who know about the helper. For a rated game, first
   put your opponent's username on the
   [approved list](#rated-games-against-approved-opponents).
2. Once the game starts, the badge appears at the top right. Click **Turn on
   for this game**.
3. On your turn the badge shows the move and the square is outlined in blue,
   with the engine's evaluation and depth underneath.

## Game review

When a game ends, rated or not, won, lost or drawn, the badge offers
**Review this game**. It also shows on a BGA replay of a finished game, even
with the helper switched off, and never while a game is still being played.

1. Press **Review this game**. The engine looks at every position, from the
   end back to the start, then at the better move wherever one was missed.
   The badge counts the positions as it goes; **Cancel** stops it.
2. The badge then shows how your side played: how many moves were best, good,
   inaccuracies, mistakes and blunders. Switch to the other player with the
   buttons at the top.
3. Step through with **Previous** and **Next**, or jump to the next slip with
   **Next mistake**. Each move shows a small board of the position before it,
   with the disc that was played coloured by its grade and the engine's move
   ringed, and a line on what it cost.

A move is graded by how much it lowers your chance of winning compared with
the engine's best move, with both moves searched the same way:

| Grade      | Chance lost                                                                             |
| ---------- | --------------------------------------------------------------------------------------- |
| Best       | It is the engine's move, or as good                                                     |
| Good       | Under 5%                                                                                |
| Inaccuracy | 5% to 10%                                                                               |
| Mistake    | 10% to 20%                                                                              |
| Blunder    | 20% or more, or a proven win thrown into a draw or a loss, or a proven draw into a loss |

A move in a position that was already lost whatever you played is not counted
against you. Under the swap and pie rules the discs the first player places
for the opening aren't graded, and the decision to switch or keep is graded
for whoever made it. If the extension couldn't tell whether the colours were
switched, it shows the decision without a grade.

The review thinks for half a second per position unless you change
**Seconds per position** under **Game review** in the options: a 6x7 game
takes about 20 seconds, a long 10x10 game a minute or two. If it can't find
the order the moves were played in, it reviews one order that reaches the
final board and says so, so take the grades of that game with a pinch of
salt.

## Practice without an opponent

When nobody is online, use the [practice board](./practice-board.md): a table
on this site laid out like BGA's, with a built-in opponent, every board size
and the pie and swap rules. The extension runs there as it does on BGA, and
the badge reads **Practice board (Training mode)**. It's also the place to
check your approved list (set the table to Normal or Arena mode and the
opponent's username to a listed name) before a rated game.

## Game logs

With logging on (the default), each game the helper was switched on in is
saved in the browser: the moves, each suggestion with its evaluation, and
what was played and in which mode. The options page downloads them as JSON
or deletes them. The last 100 games are kept.

## How it's built and tested

```text
BGA page ── page.js (reads BGA's game object) ──▶ content.js ── "clock 9x9 swap 81+7 5 5 4" ──▶ service worker
                                              badge ◀──── {"action":"keep", ...} ◀──── c4web.wasm
```

- `src/page.js` runs in the page's own JavaScript world and only reads BGA's
  game object (state, players, table options). `src/content.js` reads the
  board, draws the badge and does the clicking. `src/bga.js` has the logic
  that turns what the page shows into the engine's notation, and
  `src/review.js` finds the move order and grades a finished game. Neither
  touches the DOM, so both are unit tested on their own.
- The engine is the WebAssembly module from `web/`, the same one as the
  play page. Its `clock SIZE RULE SECONDS[+INCREMENT] ACTIONS...` command
  thinks within a game clock, and `analyse SIZE MS DROPS...` scores a
  position for the review.
- CI builds the extension, runs the unit tests (including a recorded BGA
  replay read back move for move and checked with the engine), then loads the
  extension into Chromium against a mock BGA table: suggest never plays,
  rated and Arena tables stay off unless the opponent is on the approved
  list (and then auto-play only at Arena tables, stopping when the opponent
  changes), auto-play needs both locks and wins whole games,
  swap and pie decisions under both ways BGA can recolour, a misread board
  stops auto-play, and a finished game can be reviewed (but not one in
  progress). Then it does the same on the
  [practice board](./practice-board.md#how-its-tested)'s own table code:
  a whole auto-played game on every board size and opening rule, which the
  helper must win. CI never touches the real BGA.

```sh
pnpm --filter extension test       # unit tests
pnpm --filter extension test:e2e   # browser tests (needs: playwright install chromium)
```

The details of BGA's page were read from a public replay. A few haven't been
checked at a live table yet: the labels BGA gives the pie and swap opening
rules and Training mode, and the ids of its swap and confirm buttons (the
extension matches them by name). If something doesn't line up, the badge says
so rather than guessing; set the opening rule in the options if it can't read
it.
