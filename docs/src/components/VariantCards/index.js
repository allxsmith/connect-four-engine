import Link from '@docusaurus/Link';
import Board from '../Board';
import styles from './styles.module.css';

const SIZES = [
  {
    size: '6x7',
    moves: '4,4,4',
    title: '6x7 classic',
    note: 'Solved: the first player wins. The book holds proven results.',
  },
  {
    size: '8x9',
    moves: '5,5,4',
    title: '8x9',
    note: 'A past Arena board: 8 rows, 9 columns.',
  },
  {
    size: '9x8',
    moves: '4,5,4',
    title: '9x8',
    note: 'The same 72 cells the other way round; parity flips.',
  },
  {
    size: '9x9',
    moves: '2,4,5',
    title: '9x9 Arena',
    note: 'The current Arena board, played with the swap rule.',
  },
  {
    size: '10x10',
    moves: '5,6,6',
    title: '10x10',
    note: 'The biggest board: 110-bit bitboards in a u128.',
  },
];

const RULES = [
  {
    name: 'No rule',
    text: 'Red moves first and the game goes on from there.',
  },
  {
    name: 'Pie',
    text: 'After Red’s first disc, the second player may take Red instead.',
  },
  {
    name: 'Swap',
    text: 'The first player places red, yellow, red; then the second player picks a colour.',
  },
];

export default function VariantCards() {
  return (
    <section className={styles.section}>
      <div className="container">
        <h2 className={styles.heading}>Every board BGA offers</h2>
        <p className={styles.lead}>
          Five sizes and three opening rules, all from the same engine. Each
          board below shows its opening discs.
        </p>
        <div className={styles.grid}>
          {SIZES.map((s) => (
            <Link
              key={s.size}
              to="/docs/variants/board-sizes"
              className={styles.card}
            >
              <Board
                size={s.size}
                moves={s.moves}
                columns={false}
                last={false}
                compact
              />
              <h3 className={styles.cardTitle}>{s.title}</h3>
              <p className={styles.cardNote}>{s.note}</p>
            </Link>
          ))}
        </div>
        <div className={styles.rules}>
          {RULES.map((r) => (
            <Link
              key={r.name}
              to="/docs/variants/opening-rules"
              className={styles.rule}
            >
              <span className={styles.ruleName}>{r.name}</span>
              <span>{r.text}</span>
            </Link>
          ))}
        </div>
      </div>
    </section>
  );
}
