import useDocusaurusContext from '@docusaurus/useDocusaurusContext';
import Layout from '@theme/Layout';
import BoardHero from '@site/src/components/BoardHero';
import VariantCards from '@site/src/components/VariantCards';
import HowItThinks, { WasmTeaser } from '@site/src/components/HowItThinks';
import styles from './index.module.css';

export default function Home() {
  const { siteConfig } = useDocusaurusContext();
  return (
    <Layout
      title="A Connect Four engine for Board Game Arena"
      description={siteConfig.tagline}
    >
      <BoardHero title="Connect Four Engine" tagline={siteConfig.tagline} />
      <main className={styles.main}>
        <VariantCards />
        <HowItThinks />
        <WasmTeaser />
      </main>
    </Layout>
  );
}
