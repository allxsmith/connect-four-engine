import BrowserOnly from '@docusaurus/BrowserOnly';
import Link from '@docusaurus/Link';
import Layout from '@theme/Layout';
import InstallApp from '@site/src/components/InstallApp';
import styles from './play.module.css';

export default function Play() {
  return (
    <Layout
      title="Play the engine"
      description="Play Connect Four against the engine in your browser, on every Board Game Arena size (6x7 to 10x10) with no opening rule, pie or swap. The Rust engine runs as WebAssembly, opening book included."
    >
      <main className={`container ${styles.main}`}>
        <h1 className={styles.title}>Play the engine</h1>
        <p className={styles.lead}>
          The same Rust engine as the command line, compiled to WebAssembly and
          running in your browser: every BGA board size, the pie and swap rules,
          and its opening book. Pick a board and a rule, then drop a disc. Read
          about the <Link to="/docs/variants/opening-rules">opening rules</Link>{' '}
          if pie and swap are new to you.
        </p>
        <InstallApp hideInApp />
        <BrowserOnly fallback={<p>Loading the engine…</p>}>
          {() => {
            const PlayEngine =
              require('@site/src/components/PlayEngine').default;
            return <PlayEngine />;
          }}
        </BrowserOnly>
      </main>
    </Layout>
  );
}
