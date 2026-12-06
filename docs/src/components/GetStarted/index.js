import { useState } from 'react';
import clsx from 'clsx';
import styles from './styles.module.css';

export const GET_STARTED = [
  'git clone https://github.com/allxsmith/connect-four-engine',
  'cd connect-four-engine',
  'cargo build --release',
  './target/release/c4 play --size 9x9 --rule swap --time 1',
];

/** The build and first-game commands, with a copy button. */
export default function GetStarted({ className }) {
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(GET_STARTED.join('\n'));
      setCopied(true);
      setTimeout(() => setCopied(false), 1600);
    } catch {
      setCopied(false);
    }
  };
  return (
    <div className={clsx(styles.box, className)}>
      <div className={styles.bar}>
        <span className={styles.dots} aria-hidden="true">
          <i />
          <i />
          <i />
        </span>
        <span className={styles.title}>Build it and play</span>
        <button type="button" className={styles.copy} onClick={copy}>
          {copied ? 'Copied' : 'Copy'}
        </button>
      </div>
      <pre className={styles.pre}>
        {GET_STARTED.map((line) => (
          <code key={line} className={styles.line}>
            {line}
          </code>
        ))}
      </pre>
    </div>
  );
}
