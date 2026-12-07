import { useEffect, useId, useState } from 'react';
import clsx from 'clsx';
import {
  installState,
  promptInstall,
  subscribe,
  watchInstall,
} from '@site/src/pwa/install';
import styles from './styles.module.css';

function IosSteps() {
  return (
    <>
      <p>On iPhone and iPad, add it from Safari&apos;s Share menu:</p>
      <ol>
        <li>
          Tap <strong>Share</strong> (the square with an arrow). If you
          don&apos;t see it, tap <strong>•••</strong> first.
        </li>
        <li>
          Tap <strong>Add to Home Screen</strong>. Scroll down the list if it
          isn&apos;t in view.
        </li>
        <li>
          Leave <strong>Open as Web App</strong> on if it is shown, then tap{' '}
          <strong>Add</strong>.
        </li>
      </ol>
      <p className={styles.small}>
        Chrome and other browsers on iPhone have Add to Home Screen in their own
        Share menu.
      </p>
    </>
  );
}

function MenuSteps() {
  return (
    <>
      <p>
        Your browser hasn&apos;t offered to install it here, so use its menu:
      </p>
      <ul>
        <li>
          <strong>Chrome on Android:</strong> open the <strong>⋮</strong> menu,
          tap <strong>Add to Home screen</strong>, then <strong>Install</strong>
          .
        </li>
        <li>
          <strong>Samsung Internet, Edge or Firefox on Android:</strong> look
          for <strong>Install</strong> or <strong>Add to Home screen</strong> in
          the menu.
        </li>
        <li>
          <strong>Chrome or Edge on a computer:</strong> click the install icon
          at the right end of the address bar.
        </li>
        <li>
          <strong>Safari on a Mac:</strong> choose <strong>File</strong>, then{' '}
          <strong>Add to Dock</strong>.
        </li>
      </ul>
    </>
  );
}

/**
 * The Install button: puts the play page on the home screen as an app that
 * opens full screen and plays offline. Opens the browser's install dialog
 * where there is one (Chrome, Edge, Samsung Internet), and shows the steps
 * for Safari on iPhone and iPad and for other browsers.
 *
 * `hideInApp`: draw nothing when the page is already open as the app.
 */
export default function InstallApp({ hideInApp = false, className }) {
  const [state, setState] = useState(null);
  const [open, setOpen] = useState(false);
  const [note, setNote] = useState(null);
  const stepsId = useId();

  useEffect(() => {
    watchInstall();
    const update = () => setState(installState());
    update();
    return subscribe(update);
  }, []);

  if (state === 'app' && hideInApp) return null;

  async function onClick() {
    if (state === 'prompt') {
      setNote(null);
      const outcome = await promptInstall();
      if (outcome === 'dismissed') {
        setNote(
          'Not installed. You can install it any time from here or from your browser’s menu.'
        );
      }
      return;
    }
    setOpen((o) => !o);
  }

  let body;
  if (state === 'app') {
    body = (
      <p className={styles.text}>
        You&apos;re using the installed app. It plays offline, and it updates
        itself when you open it online.
      </p>
    );
  } else if (state === 'installed') {
    body = (
      <p className={styles.text}>
        Installed. Open <strong>Connect Four</strong> from your home screen or
        app list.
      </p>
    );
  } else {
    body = (
      <>
        <div className={styles.row}>
          <p className={styles.text}>
            Put the engine on your home screen: it opens full screen and plays
            offline, opening book included.
          </p>
          <button
            type="button"
            className={clsx('button button--primary', styles.button)}
            onClick={onClick}
            disabled={state === null}
            aria-expanded={state === 'prompt' ? undefined : open}
            aria-controls={state === 'prompt' ? undefined : stepsId}
          >
            Install the app
          </button>
        </div>
        {note && (
          <p className={styles.small} aria-live="polite">
            {note}
          </p>
        )}
        {open && state !== 'prompt' && (
          <div id={stepsId} className={styles.steps}>
            {state === 'ios' ? <IosSteps /> : <MenuSteps />}
          </div>
        )}
      </>
    );
  }

  return (
    <section
      className={clsx(styles.install, className)}
      aria-label="Install the app"
      data-install-state={state ?? 'loading'}
    >
      {body}
    </section>
  );
}
