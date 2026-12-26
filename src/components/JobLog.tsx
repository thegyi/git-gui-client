import { memo, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { api, GitlabJob } from '../api';
import { appendLog, emptyLog, LogLine } from '../ciLog';

const POLL_MS = 2000;
const RETRY_MS = 5000;
/** GitLab resends the whole log on every request, so poll big ones less often. */
const BIG_LOG_BYTES = 5 * 1024 * 1024;
const BIG_LOG_POLL_MS = 6000;

const LIVE = ['running', 'canceling'];
const NOT_STARTED: Record<string, string> = {
  created: 'Waiting for earlier jobs to finish…',
  pending: 'Waiting for a runner…',
  preparing: 'Preparing…',
  waiting_for_resource: 'Waiting for a resource…',
  waiting_for_callback: 'Waiting for a callback…',
  scheduled: 'This job is scheduled to start later.',
  manual: 'This job has to be started manually in GitLab.',
  skipped: 'This job was skipped.',
};

const Line = memo(function Line({ line }: { line: LogLine }) {
  return (
    <div className="job-log-line">
      <span className="job-log-number">{line.number}</span>
      <span className="job-log-text">
        {line.spans.map((span, i) => (
          <span key={i} className={span.className || undefined}>{span.text}</span>
        ))}
      </span>
    </div>
  );
});

interface Props {
  repoPath: string;
  remote: string;
  job: GitlabJob;
}

/** Log of one job; mount with `key={job.id}`. */
export default function JobLog({ repoPath, remote, job }: Props) {
  const [log, setLog] = useState(emptyLog);
  const [loaded, setLoaded] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [follow, setFollow] = useState(true);
  const offset = useRef(0);
  const body = useRef<HTMLDivElement>(null);

  const waiting = NOT_STARTED[job.status];
  const started = waiting === undefined;
  const live = LIVE.includes(job.status);

  // Re-runs when the job finishes, which fetches the last lines.
  useEffect(() => {
    if (!started) return;
    let cancelled = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const poll = async () => {
      let delay: number | null = live ? POLL_MS : null;
      try {
        const chunk = await api.getGitlabJobLog(repoPath, remote, job.id, offset.current);
        if (cancelled) return;
        offset.current = chunk.nextOffset;
        if (chunk.reset) {
          setLog(emptyLog());
          delay = 0;
        } else {
          setLog((current) =>
            appendLog(chunk.skipped ? emptyLog(true) : current, chunk.content),
          );
          setLoaded(true);
          if (live && chunk.nextOffset > BIG_LOG_BYTES) delay = BIG_LOG_POLL_MS;
        }
        setError(null);
      } catch (cause) {
        if (cancelled) return;
        setError(String(cause));
        delay = RETRY_MS;
      }
      if (delay !== null) timer = setTimeout(() => void poll(), delay);
    };
    void poll();
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [repoPath, remote, job.id, started, live]);

  useLayoutEffect(() => {
    if (follow && body.current) body.current.scrollTop = body.current.scrollHeight;
  }, [log, follow]);

  const empty = log.lines.length === 0 && !log.current;

  return (
    <div className="job-log">
      {error && <div className="job-log-error error-text">{error}</div>}
      <div
        className="job-log-body"
        ref={body}
        tabIndex={0}
        aria-label={`Log of ${job.name}`}
        onScroll={(e) => {
          const el = e.currentTarget;
          setFollow(el.scrollHeight - el.scrollTop - el.clientHeight < 24);
        }}
      >
        {!started ? (
          <div className="panel-empty">{waiting}</div>
        ) : empty ? (
          !error && (
            <div className="panel-empty">
              {!loaded ? 'Loading log…' : live ? 'Waiting for output…' : 'This job has no log.'}
            </div>
          )
        ) : (
          <>
            {log.truncated && (
              <div className="job-log-notice">Earlier output is not shown. Open the job in GitLab for the full log.</div>
            )}
            {log.lines.map((line) => <Line key={line.number} line={line} />)}
            {log.current && <Line line={log.current} />}
          </>
        )}
      </div>
      {!follow && (
        <button className="btn job-log-follow" onClick={() => setFollow(true)}>
          ↓ Jump to end
        </button>
      )}
    </div>
  );
}
