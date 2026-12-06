import { useId } from 'react';
import OriginalCodeBlock from '@theme-original/CodeBlock';
import styles from './styles.module.css';

const SHELL = new Set(['sh', 'shell', 'bash', 'console', 'zsh']);

function languageOf(className = '') {
  const m = /language-(\w+)/.exec(className);
  return m ? m[1] : null;
}

/**
 * Which lines get a prompt: commands do, comments, blank lines and the
 * continuation lines of a command that ends in a backslash do not.
 */
export function promptLines(code) {
  const lines = code.replace(/\n$/, '').split('\n');
  const out = [];
  let continued = false;
  lines.forEach((line, i) => {
    const trimmed = line.trim();
    if (!continued && trimmed && !trimmed.startsWith('#')) out.push(i + 1);
    continued = trimmed.endsWith('\\');
  });
  return out;
}

/**
 * Shell blocks in a terminal frame: a title bar, and a prompt on each command
 * that is drawn by CSS, so the copy button copies the commands without it.
 * Every other language goes to the stock code block unchanged.
 *
 * A title comes from the fence's metastring: ```sh title="Rebuild the book"
 */
export default function CodeBlock(props) {
  const id = `term-${useId().replace(/[^a-zA-Z0-9_-]/g, '')}`;
  const language = props.language ?? languageOf(props.className);
  const code = typeof props.children === 'string' ? props.children : null;
  if (!SHELL.has(language) || code === null) {
    return <OriginalCodeBlock {...props} />;
  }

  const meta = props.metastring ?? '';
  const titleMatch = /title=(["'])(.*?)\1/.exec(meta);
  const title = props.title ?? (titleMatch ? titleMatch[2] : 'Terminal');
  const metastring = meta.replace(/title=(["'])(.*?)\1/, '').trim();
  const prompts = promptLines(code);
  const css = prompts
    .map((n) => `#${id} .token-line:nth-child(${n})::before`)
    .join(',\n');

  return (
    <div className={styles.terminal} id={id}>
      {prompts.length > 0 && (
        <style>{`${css} { content: '$ '; color: var(--c4-yellow); user-select: none; }`}</style>
      )}
      <div className={styles.bar}>
        <span className={styles.dots} aria-hidden="true">
          <i />
          <i />
          <i />
        </span>
        <span className={styles.title}>{title}</span>
      </div>
      <OriginalCodeBlock
        {...props}
        title={undefined}
        metastring={metastring || undefined}
      />
    </div>
  );
}
