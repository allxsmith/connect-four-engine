// Overrides only the Content piece of @theme/NotFound; Docusaurus passes it
// nothing but an optional className.
import clsx from 'clsx';
import Link from '@docusaurus/Link';
import Heading from '@theme/Heading';
import styles from './styles.module.css';

const NEXT = [
  {
    to: '/docs/getting-started/intro',
    label: 'Getting started',
    detail: 'Build the engine and play a first game.',
  },
  {
    to: '/docs/variants/board-sizes',
    label: 'BGA variants',
    detail: 'The five board sizes and three opening rules.',
  },
  {
    to: '/docs/cli/usage',
    label: 'CLI reference',
    detail: 'Every c4 command and flag.',
  },
];

const CELL = 44;

/** Three red discs in a row, and a fourth that never lands. */
function AlmostFour() {
  const cols = 5;
  const rows = 3;
  const w = cols * CELL + 16;
  const h = rows * CELL + 16;
  const x = (c) => 8 + c * CELL + CELL / 2;
  const y = (r) => 8 + (rows - 1 - r) * CELL + CELL / 2;
  return (
    <svg
      className={styles.board}
      viewBox={`0 -60 ${w} ${h + 60}`}
      aria-hidden="true"
    >
      <defs>
        <mask id="nf-holes">
          <rect x="0" y="0" width={w} height={h} fill="#fff" />
          {Array.from({ length: rows }, (_, r) =>
            Array.from({ length: cols }, (__, c) => (
              <circle
                key={`${r}-${c}`}
                cx={x(c)}
                cy={y(r)}
                r={17}
                fill="#000"
              />
            ))
          )}
        </mask>
      </defs>
      {[0, 1, 2].map((c) => (
        <circle key={c} className={styles.red} cx={x(c)} cy={y(0)} r={18} />
      ))}
      <rect
        className={styles.frame}
        x="0"
        y="0"
        width={w}
        height={h}
        rx="12"
        mask="url(#nf-holes)"
      />
      <circle
        className={clsx(styles.red, styles.hover)}
        cx={x(3)}
        cy={-30}
        r={18}
      />
      <text className={styles.q} x={x(3)} y={-24} textAnchor="middle">
        ?
      </text>
    </svg>
  );
}

export default function NotFoundContent({ className }) {
  return (
    <main className={clsx('container margin-vert--xl', className)}>
      <div className={styles.wrap}>
        <AlmostFour />
        <Heading as="h1" className={styles.title}>
          Three in a row, and no fourth
        </Heading>
        <p className={styles.lead}>
          This page does not exist, or it moved when the docs were reorganised.
          One of these should get you back in the game:
        </p>
        <ul className={styles.next}>
          {NEXT.map((n) => (
            <li key={n.to}>
              <Link to={n.to} className={styles.card}>
                <span className={styles.cardLabel}>{n.label}</span>
                <span className={styles.cardDetail}>{n.detail}</span>
              </Link>
            </li>
          ))}
        </ul>
      </div>
    </main>
  );
}
