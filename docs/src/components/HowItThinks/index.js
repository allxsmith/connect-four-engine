import Link from '@docusaurus/Link';
import Board from '../Board';
import styles from './styles.module.css';

const STEPS = [
  {
    n: '1',
    title: 'Search',
    text: 'Negamax alpha-beta with iterative deepening, a transposition table and Connect Four pruning: take a win, block a threat, never play under one.',
    to: '/docs/how-it-works/search',
  },
  {
    n: '2',
    title: 'Evaluate',
    text: 'Sixteen features, from open windows to threat cells split by zugzwang parity, each with an opening and an endgame weight.',
    to: '/docs/how-it-works/evaluation',
  },
  {
    n: '3',
    title: 'Book',
    text: 'Every position up to the swap decision on all five sizes, searched deeper offline than the clock allows. 6x7 is proven.',
    to: '/docs/opening-book/overview',
  },
  {
    n: '4',
    title: 'Tune',
    text: 'Weights fitted to self-play results, then tuned on match results with SPSA. Round one alone scored 61.5% on 9x9 against the hand-made weights.',
    to: '/docs/how-it-works/tuning',
  },
];

export default function HowItThinks() {
  return (
    <section className={styles.section}>
      <div className="container">
        <h2 className={styles.heading}>How it thinks</h2>
        <div className={styles.strip}>
          {STEPS.map((s) => (
            <Link key={s.n} to={s.to} className={styles.step}>
              <span className={styles.num}>{s.n}</span>
              <h3>{s.title}</h3>
              <p>{s.text}</p>
            </Link>
          ))}
        </div>
      </div>
    </section>
  );
}

export function WasmTeaser() {
  return (
    <section className={styles.teaser}>
      <div className={`container ${styles.teaserInner}`}>
        <div>
          <p className={styles.soon}>Coming later</p>
          <h2 className={styles.teaserHeading}>Play it in your browser</h2>
          <p>
            The engine is plain Rust with no dependencies, so it can compile to
            WebAssembly and run on this site: a board you can play against, with
            the engine’s evaluation beside it. It is tracked in{' '}
            <Link href="https://github.com/allxsmith/connect-four-engine/issues/3">
              issue #3
            </Link>
            .
          </p>
          <Link className="button button--primary" to="/docs/roadmap">
            See the roadmap
          </Link>
        </div>
        <Board
          size="6x7"
          moves="4,4,4,4,4,3,3,5"
          threats="both"
          toMove="auto"
          compact
        />
      </div>
    </section>
  );
}
