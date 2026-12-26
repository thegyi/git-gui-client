import { useEffect, useState } from 'react';
import { openUrl } from '@tauri-apps/plugin-opener';
import { api, GitlabJob, GitlabPipeline } from '../api';
import JobLog from './JobLog';

const ACTIVE_POLL_MS = 3000;
const IDLE_POLL_MS = 15000;
const PAGE_SIZE = 30;
const MAX_PIPELINES = 100;

const ACTIVE = [
  'running',
  'canceling',
  'pending',
  'preparing',
  'waiting_for_resource',
  'waiting_for_callback',
  'created',
];

const isActive = (item: { status: string }) => ACTIVE.includes(item.status);

/** Running pipeline first, then one about to run, then the newest. */
function currentPipeline(pipelines: GitlabPipeline[]): GitlabPipeline | undefined {
  return pipelines.find((p) => p.status === 'running') ?? pipelines.find(isActive) ?? pipelines[0];
}

/** Job worth watching: running, then waiting, then failed, then the last one that ran. */
function currentJob(all: GitlabJob[]): GitlabJob | undefined {
  const jobs = all.filter((job) => !job.isTrigger);
  return (
    jobs.find((job) => job.status === 'running') ??
    jobs.find((job) => isActive(job) && job.status !== 'created') ??
    jobs.find((job) => job.status === 'failed' && !job.allowFailure) ??
    jobs.filter((job) => job.duration !== null).pop() ??
    jobs[0]
  );
}

/** Call `task` repeatedly; it returns the delay before the next call. */
function usePolling(task: (isCurrent: () => boolean) => Promise<number>, deps: unknown[]) {
  useEffect(() => {
    let cancelled = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const run = async () => {
      const delay = await task(() => !cancelled);
      if (!cancelled) timer = setTimeout(() => void run(), delay);
    };
    void run();
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, deps);
}

function StatusBadge({ status, allowFailure }: { status: string; allowFailure?: boolean }) {
  const kind = status === 'failed' && allowFailure ? 'warning' : status;
  return <span className={`ci-status ci-${kind}`}>{status.replace(/_/g, ' ')}</span>;
}

function formatDuration(seconds: number): string {
  const total = Math.round(seconds);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  return h > 0 ? `${h}h ${m}m` : m > 0 ? `${m}m ${s}s` : `${s}s`;
}

interface Props {
  repoPath: string;
  remote: string;
}

export default function PipelinesPage({ repoPath, remote }: Props) {
  const [limit, setLimit] = useState(PAGE_SIZE);
  const [pipelines, setPipelines] = useState<GitlabPipeline[] | null>(null);
  const [pipelinesError, setPipelinesError] = useState<string | null>(null);
  const [loadedJobs, setLoadedJobs] = useState<{ pipelineId: number; jobs: GitlabJob[] } | null>(null);
  const [jobsError, setJobsError] = useState<string | null>(null);
  const [linkError, setLinkError] = useState<string | null>(null);
  // null = follow whatever is currently running.
  const [pinnedPipeline, setPinnedPipeline] = useState<number | null>(null);
  const [pinnedJob, setPinnedJob] = useState<number | null>(null);

  usePolling(async (isCurrent) => {
    try {
      const result = await api.getGitlabPipelines(repoPath, remote, limit);
      if (isCurrent()) {
        setPipelines(result);
        setPipelinesError(null);
      }
      return result.some(isActive) ? ACTIVE_POLL_MS : IDLE_POLL_MS;
    } catch (cause) {
      if (isCurrent()) setPipelinesError(String(cause));
      return IDLE_POLL_MS;
    }
  }, [repoPath, remote, limit]);

  const pipeline =
    pipelines?.find((p) => p.id === pinnedPipeline) ?? currentPipeline(pipelines ?? []);
  const pipelineId = pipeline?.id ?? null;

  // The status dependency refreshes jobs at once when the pipeline changes state.
  usePolling(async (isCurrent) => {
    if (pipelineId === null) return IDLE_POLL_MS;
    try {
      const jobs = await api.getGitlabPipelineJobs(repoPath, remote, pipelineId);
      if (isCurrent()) {
        setLoadedJobs({ pipelineId, jobs });
        setJobsError(null);
      }
      return jobs.some((job) => isActive(job) && job.status !== 'created')
        ? ACTIVE_POLL_MS
        : IDLE_POLL_MS;
    } catch (cause) {
      if (isCurrent()) setJobsError(String(cause));
      return IDLE_POLL_MS;
    }
  }, [repoPath, remote, pipelineId, pipeline?.status]);

  const jobs = loadedJobs && loadedJobs.pipelineId === pipelineId ? loadedJobs.jobs : null;
  const job = jobs?.find((j) => j.id === pinnedJob) ?? currentJob(jobs ?? []);
  const stages = [...new Set(jobs?.map((j) => j.stage))];
  const following = pinnedPipeline === null && pinnedJob === null;

  const open = (url: string) => {
    setLinkError(null);
    openUrl(url).catch((cause: unknown) => setLinkError(`Could not open GitLab: ${String(cause)}`));
  };

  return (
    <div className="pipelines-page">
      <section className="ci-column" aria-label="Pipelines">
        <div className="ci-heading">
          <span>Pipelines</span>
          <span className="spacer" />
          <button
            className="mini-btn"
            disabled={following}
            title="Always show the pipeline and job that are currently running"
            onClick={() => {
              setPinnedPipeline(null);
              setPinnedJob(null);
            }}
          >
            {following ? '● Following current' : 'Follow current'}
          </button>
        </div>
        <div className="ci-list">
          {pipelinesError && <div className="panel-empty error-text">{pipelinesError}</div>}
          {!pipelines && !pipelinesError && <div className="panel-empty">Loading pipelines…</div>}
          {pipelines?.length === 0 && <div className="panel-empty">This project has no pipelines.</div>}
          {pipelines?.map((p) => (
            <button
              key={p.id}
              className={`ci-row ${p.id === pipelineId ? 'selected' : ''}`}
              aria-current={p.id === pipelineId}
              onClick={() => {
                setPinnedPipeline(p.id);
                setPinnedJob(null);
              }}
            >
              <span className="ci-row-top">
                <StatusBadge status={p.status} />
                <span className="ci-row-name" title={p.ref ?? undefined}>{p.ref ?? '(no ref)'}</span>
              </span>
              <span className="ci-row-meta">
                #{p.id} · {p.sha.slice(0, 8)}
                {p.source && ` · ${p.source.replace(/_/g, ' ')}`}
                {p.createdAt && ` · ${new Date(p.createdAt).toLocaleString()}`}
              </span>
            </button>
          ))}
          {pipelines && pipelines.length >= limit && limit < MAX_PIPELINES && (
            <button
              className="btn ci-more"
              onClick={() => setLimit(Math.min(limit + PAGE_SIZE, MAX_PIPELINES))}
            >
              Load more
            </button>
          )}
        </div>
      </section>

      <section className="ci-column" aria-label="Jobs">
        <div className="ci-heading">
          <span>{pipeline ? `Jobs of #${pipeline.id}` : 'Jobs'}</span>
          <span className="spacer" />
          {pipeline && (
            <button className="mini-btn" onClick={() => open(pipeline.webUrl)}>Open in GitLab ↗</button>
          )}
        </div>
        <div className="ci-list">
          {jobsError && <div className="panel-empty error-text">{jobsError}</div>}
          {pipeline && !jobs && !jobsError && <div className="panel-empty">Loading jobs…</div>}
          {jobs?.length === 0 && <div className="panel-empty">This pipeline has no jobs.</div>}
          {stages.map((stage) => (
            <div key={stage}>
              <div className="ci-stage">{stage}</div>
              {jobs?.filter((j) => j.stage === stage).map((j) => {
                const downstream = j.downstreamPipeline?.webUrl;
                return (
                  <button
                    key={j.id}
                    className={`ci-row ${j.id === job?.id ? 'selected' : ''}`}
                    aria-current={j.id === job?.id}
                    disabled={j.isTrigger && !downstream}
                    title={j.isTrigger ? 'Trigger job: opens the downstream pipeline in GitLab' : j.name}
                    onClick={() => {
                      if (j.isTrigger) {
                        if (downstream) open(downstream);
                        return;
                      }
                      setPinnedPipeline(pipelineId);
                      setPinnedJob(j.id);
                    }}
                  >
                    <span className="ci-row-top">
                      <StatusBadge status={j.status} allowFailure={j.allowFailure} />
                      <span className="ci-row-name">{j.name}{j.isTrigger && ' ↗'}</span>
                      {j.duration !== null && (
                        <span className="ci-duration">{formatDuration(j.duration)}</span>
                      )}
                    </span>
                  </button>
                );
              })}
            </div>
          ))}
        </div>
      </section>

      <section className="ci-column" aria-label="Job log">
        <div className="ci-heading">
          {job ? (
            <>
              <StatusBadge status={job.status} allowFailure={job.allowFailure} />
              <span className="ci-row-name" title={job.name}>{job.name}</span>
              {job.status === 'failed' && job.failureReason && (
                <span className="muted">{job.failureReason.replace(/_/g, ' ')}</span>
              )}
              <span className="spacer" />
              {job.webUrl && (
                <button className="mini-btn" onClick={() => job.webUrl && open(job.webUrl)}>
                  Open in GitLab ↗
                </button>
              )}
            </>
          ) : (
            <span>Log</span>
          )}
        </div>
        {linkError && <div className="job-log-error error-text">{linkError}</div>}
        {job ? (
          <JobLog key={job.id} repoPath={repoPath} remote={remote} job={job} />
        ) : (
          <div className="panel-empty">Select a job to view its log.</div>
        )}
      </section>
    </div>
  );
}
