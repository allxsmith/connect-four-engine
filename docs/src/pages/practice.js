import BrowserOnly from '@docusaurus/BrowserOnly';
import Link from '@docusaurus/Link';
import Layout from '@theme/Layout';
import styles from './play.module.css';

export default function Practice() {
  return (
    <Layout
      title="Practice board"
      description="A practice table for the Board Game Arena helper extension: a Connect Four table laid out the way BGA's is, with a built-in opponent, every board size and the pie and swap rules, for trying the extension when nobody is online."
    >
      <main className={`container ${styles.main}`}>
        <h1 className={styles.title}>Practice board</h1>
        <p className={styles.lead}>
          A Connect Four table laid out the way Board Game Arena lays out its
          own, so the{' '}
          <Link to="/docs/getting-started/bga-extension">
            BGA helper extension
          </Link>{' '}
          works here too, against a built-in opponent. Use it to try the helper
          when nobody is online to play. This is this project&apos;s own page:
          it is not Board Game Arena, nothing here reaches BGA, and no game here
          counts anywhere.
        </p>
        <BrowserOnly fallback={<p>Setting up the table…</p>}>
          {() => {
            const PracticeTable =
              require('@site/src/components/PracticeTable').default;
            return <PracticeTable />;
          }}
        </BrowserOnly>
      </main>
    </Layout>
  );
}
